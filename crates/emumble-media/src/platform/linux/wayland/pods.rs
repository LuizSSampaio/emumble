//! PipeWire SPA pod construction and pixel format normalization helpers.

use std::io::Cursor;

use pipewire::spa;
use pipewire::spa::param::ParamType;
use pipewire::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
use pipewire::spa::param::video::VideoFormat;
use pipewire::spa::pod::serialize::PodSerializer;
use pipewire::spa::pod::{ChoiceValue, Object, Property, PropertyFlags, Value, object, property};
use pipewire::spa::utils::{Choice, ChoiceEnum, ChoiceFlags, Fraction, Rectangle, SpaTypes};

use crate::capture::convert::{
    normalize_bgra_stride, normalize_bgrx_to_bgra, nv12_to_bgra_tight, rgba_to_bgra_tight,
};
use crate::traits::{MediaError, PixelFormat};

/// Normalizes a PipeWire raw video buffer into the target [`PixelFormat`].
#[cfg(target_os = "linux")]
pub(super) fn convert_pw_pixels(
    src: &[u8],
    pw_fmt: VideoFormat,
    width: u32,
    height: u32,
    raw_stride: i32,
    preferred: PixelFormat,
) -> Result<(PixelFormat, u32, Vec<u8>), MediaError> {
    let default_bpp = if pw_fmt == VideoFormat::NV12 { 1 } else { 4 };
    let stride = if raw_stride > 0 {
        raw_stride as u32
    } else {
        width.saturating_mul(default_bpp)
    };
    let tight_bgra_stride = width.saturating_mul(4);

    match pw_fmt {
        VideoFormat::BGRA => {
            let buf = normalize_bgra_stride(src, width, height, stride)?;
            Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
        }
        VideoFormat::BGRx => {
            let buf = normalize_bgrx_to_bgra(src, width, height, stride)?;
            Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
        }
        VideoFormat::RGBA => {
            if preferred == PixelFormat::Rgba8 {
                let buf = normalize_bgra_stride(src, width, height, stride)?;
                Ok((PixelFormat::Rgba8, tight_bgra_stride, buf))
            } else {
                let buf = rgba_to_bgra_tight(src, width, height, stride)?;
                Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
            }
        }
        VideoFormat::NV12 => {
            if preferred == PixelFormat::Nv12 {
                let required = PixelFormat::Nv12.required_buffer_bytes(width, height, stride)?;
                if src.len() < required {
                    return Err(MediaError::InvalidFrame(
                        "truncated nv12 pipewire frame".to_owned(),
                    ));
                }
                Ok((PixelFormat::Nv12, stride, src[..required].to_vec()))
            } else {
                let buf = nv12_to_bgra_tight(src, width, height, stride)?;
                Ok((PixelFormat::Bgra8, tight_bgra_stride, buf))
            }
        }
        _ => Err(MediaError::InvalidFrame(format!(
            "unsupported pipewire format {pw_fmt:?}"
        ))),
    }
}

/// Builds a `SPA_PARAM_EnumFormat` pod offering `BGRx`, `BGRA`, `RGBA`, and `NV12`.
#[cfg(target_os = "linux")]
pub(super) fn build_enum_format_pod(target_fps: u32) -> Vec<u8> {
    let fps = target_fps.clamp(1, 240);
    let obj = object! {
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        property!(FormatProperties::MediaType, Id, MediaType::Video),
        property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBA,
            VideoFormat::NV12
        ),
        property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            Rectangle { width: 1920, height: 1080 },
            Rectangle { width: 1, height: 1 },
            Rectangle { width: 16_384, height: 16_384 }
        ),
        property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: fps, denom: 1 },
            Fraction { num: 0, denom: 1 },
            Fraction { num: 240, denom: 1 }
        ),
    };
    serialize_pod_object(&obj)
}

/// Builds a single `SPA_PARAM_Buffers` pod requesting shared-memory `MemFd`/`MemPtr` planes.
///
/// DMA-BUF is intentionally not advertised: portal buffers may carry driver-specific modifiers
/// that cannot be consumed through a plain CPU mapping.
#[cfg(target_os = "linux")]
pub(super) fn build_buffers_pod() -> Vec<u8> {
    let mask = (1i32 << spa::sys::SPA_DATA_MemFd) | (1i32 << spa::sys::SPA_DATA_MemPtr);
    let data_type = Value::Choice(ChoiceValue::Int(Choice(
        ChoiceFlags::empty(),
        ChoiceEnum::Flags {
            default: mask,
            flags: Vec::new(),
        },
    )));
    let obj = Object {
        type_: SpaTypes::ObjectParamBuffers.as_raw(),
        id: ParamType::Buffers.as_raw(),
        properties: vec![Property {
            key: spa::sys::SPA_PARAM_BUFFERS_dataType,
            flags: PropertyFlags::empty(),
            value: data_type,
        }],
    };
    serialize_pod_object(&obj)
}

#[cfg(target_os = "linux")]
fn serialize_pod_object(obj: &Object) -> Vec<u8> {
    let res = PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(obj.clone()))
        .expect("pipewire SPA pod serialization should never fail");
    res.0.into_inner()
}

#[cfg(test)]
mod tests;
