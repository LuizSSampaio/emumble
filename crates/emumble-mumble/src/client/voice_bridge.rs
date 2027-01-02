//! Bridges control-channel session events and `LiveVoicePipeline` transport & jitter cleanup.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use emumble_core::events::AppEvent;
use emumble_core::lock_unpoisoned;
use mumble_client_protocol::voice::VoiceEvent;
use mumble_client_protocol::{DisconnectReason, Event, Handle};
use tokio::sync::mpsc;
use tracing::warn;

use super::LiveClientCore;
use crate::session::EventTranslator;

pub(super) async fn start_voice_for_session(
    core: &LiveClientCore,
    gen_id: u64,
    handle: &Handle,
    server_addr: SocketAddr,
    max_bandwidth: Option<u32>,
) -> Option<mpsc::UnboundedReceiver<VoiceEvent>> {
    core.voice_pipeline
        .update_server_max_bandwidth(max_bandwidth);

    match core
        .voice_pipeline
        .start_transport(handle.clone(), server_addr)
        .await
    {
        Ok(rx) => {
            let transport = core.voice_pipeline.metrics().transport;
            core.emit_for_gen(gen_id, AppEvent::VoiceTransportChanged(transport));
            Some(rx)
        }
        Err(err) => {
            warn!(error = %err, %server_addr, "failed to start voice transport");
            None
        }
    }
}

pub(super) fn process_control_event(
    core: &LiveClientCore,
    gen_id: u64,
    handle: &Handle,
    translator: &Arc<Mutex<EventTranslator>>,
    ev: Event,
) -> Option<DisconnectReason> {
    match ev {
        Event::CryptSetup(crypt) => {
            core.voice_pipeline.on_crypt_setup(crypt);
            None
        }
        Event::UdpTunnel(packet) => {
            core.voice_pipeline.on_tunnel(packet);
            None
        }
        Event::Disconnected(reason) => Some(reason),
        other => {
            let (app_events, removed_sessions) = {
                let mut tr = lock_unpoisoned(translator);
                let app_events = tr.translate_event(other, Some(handle));
                let removed = tr.drain_removed_sessions();
                (app_events, removed)
            };

            for session in removed_sessions {
                if core.voice_pipeline.remove_speaker(session) {
                    core.emit_for_gen(
                        gen_id,
                        AppEvent::SpeakerVoiceState {
                            session,
                            speaking: false,
                        },
                    );
                }
            }

            for app_ev in app_events {
                if let AppEvent::ServerConfigUpdated(ref cfg) = app_ev {
                    core.voice_pipeline
                        .update_server_max_bandwidth(cfg.max_bandwidth);
                }
                core.emit_for_gen(gen_id, app_ev);
            }
            None
        }
    }
}

pub(super) fn process_voice_event(core: &LiveClientCore, gen_id: u64, ev: VoiceEvent) {
    match core.voice_pipeline.ingest_voice_event(ev, Instant::now()) {
        Ok(Some(kind)) => {
            core.emit_for_gen(gen_id, AppEvent::VoiceTransportChanged(kind));
        }
        Ok(None) => {}
        Err(err) => {
            warn!(error = %err, "failed to ingest inbound voice event");
        }
    }
}

pub(super) fn emit_voice_metrics(core: &LiveClientCore, gen_id: u64) {
    if core.current_generation() != gen_id {
        return;
    }
    let metrics = core.voice_pipeline.metrics();
    core.emit_for_gen(gen_id, AppEvent::VoiceLinkMetrics(metrics));
}
