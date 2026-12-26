//! PipeWire `Audio/Sink` enumeration and default-sink metadata lookup.

use std::cell::RefCell;
use std::rc::Rc;

use emumble_core::error::EmumbleError;
use pipewire as pw;
use pw::metadata::{Metadata, MetadataListener};
use pw::types::ObjectType;

use crate::traits::{LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackSourceInfo, MediaError};

#[derive(Default)]
struct EnumState {
    sinks: Vec<RawSinkEntry>,
    default_sink_name: Option<String>,
    metadata_listeners: Vec<(Metadata, MetadataListener)>,
    done: bool,
}

struct RawSinkEntry {
    id: String,
    name: String,
    sample_rate_hz: u32,
    channels: u16,
}

/// Enumerates active PipeWire `Audio/Sink` nodes as monitorable loopback sources.
pub(super) fn enumerate_pipewire_sinks() -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
    pw::init();

    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|err| {
        MediaError::BackendUnavailable(format!("pipewire mainloop init failed: {err}"))
    })?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|err| {
        MediaError::BackendUnavailable(format!("pipewire context init failed: {err}"))
    })?;
    let core = context
        .connect_rc(None)
        .map_err(|err| MediaError::BackendUnavailable(format!("pipewire connect failed: {err}")))?;
    let registry = core.get_registry_rc().map_err(|err| {
        MediaError::BackendUnavailable(format!("pipewire registry failed: {err}"))
    })?;

    let state = Rc::new(RefCell::new(EnumState::default()));
    let pending = core.sync(0).map_err(|err| {
        MediaError::BackendUnavailable(format!("pipewire core sync failed: {err}"))
    })?;
    let pending_cell = Rc::new(RefCell::new(pending));

    let _core_listener = core
        .add_listener_local()
        .done({
            let state = Rc::clone(&state);
            let mainloop = mainloop.clone();
            let pending_cell = Rc::clone(&pending_cell);
            move |id, seq| {
                if id == pw::core::PW_ID_CORE && seq == *pending_cell.borrow() {
                    state.borrow_mut().done = true;
                    mainloop.quit();
                }
            }
        })
        .register();

    let _reg_listener = registry
        .add_listener_local()
        .global({
            let state = Rc::clone(&state);
            let registry = registry.clone();
            let core = core.clone();
            let pending_cell = Rc::clone(&pending_cell);
            move |global| {
                let Some(props) = global.props else {
                    return;
                };
                if global.type_ == ObjectType::Node
                    && props.get("media.class") == Some("Audio/Sink")
                {
                    let node_id_fallback = format!("pipewire-sink-{}", global.id);
                    let id = props
                        .get("node.name")
                        .unwrap_or(&node_id_fallback)
                        .to_owned();
                    let name = props
                        .get("node.description")
                        .or_else(|| props.get("node.nick"))
                        .or_else(|| props.get("node.name"))
                        .unwrap_or(&id)
                        .to_owned();
                    let sample_rate_hz = props
                        .get("audio.rate")
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|&r| r > 0)
                        .unwrap_or(LOOPBACK_SAMPLE_RATE_HZ);
                    let channels = props
                        .get("audio.channels")
                        .and_then(|v| v.parse::<u16>().ok())
                        .filter(|&c| c > 0)
                        .unwrap_or(LOOPBACK_CHANNELS);

                    state.borrow_mut().sinks.push(RawSinkEntry {
                        id,
                        name,
                        sample_rate_hz,
                        channels,
                    });
                } else if global.type_ == ObjectType::Metadata
                    && props.get("metadata.name") == Some("default")
                    && let Ok(meta) = registry.bind::<Metadata, _>(global)
                {
                    let state_for_meta = Rc::clone(&state);
                    let listener = meta
                        .add_listener_local()
                        .property(move |_subject, key, _type, value| {
                            if key == Some("default.audio.sink")
                                && let Some(val) = value
                                && let Some(parsed) = extract_json_name(val)
                            {
                                state_for_meta.borrow_mut().default_sink_name = Some(parsed);
                            }
                            0
                        })
                        .register();
                    state.borrow_mut().metadata_listeners.push((meta, listener));
                    if let Ok(seq) = core.sync(0) {
                        *pending_cell.borrow_mut() = seq;
                    }
                }
            }
        })
        .register();

    while !state.borrow().done {
        mainloop.run();
    }

    let mut state_ref = state.borrow_mut();
    state_ref.metadata_listeners.clear();
    let default_name = state_ref.default_sink_name.clone();
    let mut sources: Vec<LoopbackSourceInfo> = state_ref
        .sinks
        .drain(..)
        .map(|entry| {
            let is_default = default_name.as_deref().is_some_and(|def| def == entry.id);
            LoopbackSourceInfo {
                id: entry.id,
                name: entry.name,
                is_default,
                sample_rate_hz: entry.sample_rate_hz,
                channels: entry.channels,
                is_monitor: true,
            }
        })
        .collect();

    if !sources.is_empty() && !sources.iter().any(|s| s.is_default) {
        sources[0].is_default = true;
    }
    Ok(sources)
}

fn extract_json_name(raw: &str) -> Option<String> {
    let key_pos = raw.find("\"name\"")?;
    let after_key = &raw[key_pos + "\"name\"".len()..];
    let colon = after_key.find(':')?;
    let after_colon = after_key[colon + 1..].trim_start();
    let rest = after_colon.strip_prefix('"')?;
    let end = rest.find('"')?;
    let name = &rest[..end];
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}
