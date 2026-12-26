//! PipeWire audio format negotiation pod builder and stream buffer callbacks.

use pipewire as pw;
use pw::spa;
use pw::spa::param::format::{MediaSubtype, MediaType};
use pw::spa::param::format_utils;
use pw::spa::pod::Pod;
use tokio::sync::mpsc;

use crate::hal::{LoopbackSessionEvent, RawLoopbackChunk};
use crate::traits::MediaError;

pub(super) struct StreamUserData {
    pub(super) rate_hz: u32,
    pub(super) channels: u16,
    pub(super) raw_tx: mpsc::Sender<RawLoopbackChunk>,
    pub(super) event_tx: mpsc::Sender<LoopbackSessionEvent>,
}

pub(super) fn serialize_f32le_enum_format_pod() -> Result<Vec<u8>, MediaError> {
    let mut audio_info = spa::param::audio::AudioInfoRaw::new();
    audio_info.set_format(spa::param::audio::AudioFormat::F32LE);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: audio_info.into(),
    };
    let (cursor, _) = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .map_err(|_| {
        MediaError::BackendUnavailable("failed to serialize pipewire audio format pod".to_owned())
    })?;
    Ok(cursor.into_inner())
}

pub(super) fn handle_param_changed(data: &mut StreamUserData, id: u32, param: Option<&Pod>) {
    let Some(param) = param else {
        return;
    };
    if id != spa::param::ParamType::Format.as_raw() {
        return;
    }
    let Ok((media_type, media_subtype)) = format_utils::parse_format(param) else {
        return;
    };
    if media_type != MediaType::Audio || media_subtype != MediaSubtype::Raw {
        return;
    }
    let mut info = spa::param::audio::AudioInfoRaw::new();
    if info.parse(param).is_ok() {
        let rate = info.rate().max(8_000);
        let ch = (info.channels().max(1) as u16).min(8);
        if rate != data.rate_hz || ch != data.channels {
            data.rate_hz = rate;
            data.channels = ch;
            let _ = data.event_tx.try_send(LoopbackSessionEvent::FormatChanged {
                sample_rate_hz: rate,
                channels: ch,
            });
        }
    }
}

pub(super) fn handle_process(stream: &pw::stream::Stream, data: &mut StreamUserData) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let datas = buffer.datas_mut();
    if datas.is_empty() {
        return;
    }
    let buf_data = &mut datas[0];
    let chunk_size = buf_data.chunk().size() as usize;
    let chunk_offset = buf_data.chunk().offset() as usize;
    let Some(bytes) = buf_data.data() else {
        return;
    };
    let Some(end) = chunk_offset.checked_add(chunk_size) else {
        return;
    };
    if end > bytes.len() || chunk_size < 4 {
        return;
    }
    let slice = &bytes[chunk_offset..end];
    let samples: Vec<f32> = slice
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    if samples.is_empty() {
        return;
    }
    let _ = data.raw_tx.try_send(RawLoopbackChunk {
        samples_interleaved: samples,
        sample_rate_hz: data.rate_hz,
        channels: data.channels,
        is_silent: false,
    });
}
