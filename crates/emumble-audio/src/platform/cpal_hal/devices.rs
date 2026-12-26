//! CPAL device enumeration, default lookup, and device resolution helpers.

use std::str::FromStr;

use cpal::traits::{DeviceTrait, HostTrait};
use emumble_core::error::EmumbleError;

use crate::traits::{
    AudioDeviceInfo, AudioDirection, AudioError, INTERNAL_SAMPLE_RATE_HZ, validate_device_id,
};

pub(super) fn device_id_string(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}

pub(super) fn device_display_name(device: &cpal::Device, fallback: &str) -> String {
    device
        .description()
        .map(|desc| desc.name().to_owned())
        .unwrap_or_else(|_| fallback.to_owned())
}

pub(super) fn default_device_id(host: &cpal::Host, direction: AudioDirection) -> Option<String> {
    let device = match direction {
        AudioDirection::Input => host.default_input_device(),
        AudioDirection::Output => host.default_output_device(),
    }?;
    device_id_string(&device)
}

pub(super) fn enumerate_devices(
    host: &cpal::Host,
    direction: AudioDirection,
) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
    let default_id = default_device_id(host, direction);
    let mut out = Vec::new();

    let iter_res = match direction {
        AudioDirection::Input => host.input_devices(),
        AudioDirection::Output => host.output_devices(),
    };
    let devices = iter_res.map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to enumerate audio devices: {err}"))
    })?;

    for device in devices {
        let Some(id) = device_id_string(&device) else {
            continue;
        };
        let name = device_display_name(&device, &id);
        let (sample_rate_hz, channels) = match direction {
            AudioDirection::Input => device
                .default_input_config()
                .map(|cfg| (cfg.sample_rate(), cfg.channels()))
                .unwrap_or((INTERNAL_SAMPLE_RATE_HZ, 1)),
            AudioDirection::Output => device
                .default_output_config()
                .map(|cfg| (cfg.sample_rate(), cfg.channels()))
                .unwrap_or((INTERNAL_SAMPLE_RATE_HZ, 2)),
        };
        let is_default = default_id.as_deref() == Some(id.as_str());
        out.push(AudioDeviceInfo {
            id,
            name,
            direction,
            is_default,
            sample_rate_hz,
            channels,
        });
    }

    out.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(out)
}

pub(super) fn find_device(
    host: &cpal::Host,
    direction: AudioDirection,
    device_id: Option<&str>,
) -> Result<cpal::Device, EmumbleError> {
    let Some(requested_id) = device_id else {
        let default = match direction {
            AudioDirection::Input => host.default_input_device(),
            AudioDirection::Output => host.default_output_device(),
        };
        return default.ok_or_else(|| {
            AudioError::DeviceNotFound(format!("no default {direction:?} audio device available"))
                .into()
        });
    };

    validate_device_id(requested_id)?;

    if let Ok(parsed) = cpal::DeviceId::from_str(requested_id)
        && let Some(dev) = host.device_by_id(&parsed)
    {
        let supports_dir = match direction {
            AudioDirection::Input => dev.supports_input(),
            AudioDirection::Output => dev.supports_output(),
        };
        if supports_dir {
            return Ok(dev);
        }
    }

    let iter_res = match direction {
        AudioDirection::Input => host.input_devices(),
        AudioDirection::Output => host.output_devices(),
    };
    let devices = iter_res.map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to scan audio devices: {err}"))
    })?;

    for dev in devices {
        if device_id_string(&dev).as_deref() == Some(requested_id) {
            return Ok(dev);
        }
    }

    Err(AudioError::DeviceNotFound(format!(
        "{direction:?} audio device '{requested_id}' not found"
    ))
    .into())
}
