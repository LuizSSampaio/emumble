//! H.264 Annex-B parameter-set extraction, AVCC conversion, and NAL inspection helpers.

const START_CODE_4: [u8; 4] = [0, 0, 0, 1];

/// Converts FFmpeg H.264 `extradata` (Annex-B or AVCC `AVCDecoderConfigurationRecord`) to Annex-B.
pub(crate) fn extract_annexb_sps_pps(extradata: Option<&[u8]>) -> Vec<u8> {
    let Some(data) = extradata else {
        return Vec::new();
    };
    if data.is_empty() {
        return Vec::new();
    }
    if has_annexb_start_code(data) {
        return data.to_vec();
    }
    // AVCDecoderConfigurationRecord: version == 1, at least 7 bytes header.
    if data.len() < 7 || data[0] != 1 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let num_sps = (data[5] & 0x1f) as usize;
    let mut pos = 6usize;

    for _ in 0..num_sps {
        if pos + 2 > data.len() {
            return Vec::new();
        }
        let len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if len == 0 || pos + len > data.len() {
            return Vec::new();
        }
        out.extend_from_slice(&START_CODE_4);
        out.extend_from_slice(&data[pos..pos + len]);
        pos += len;
    }

    if pos >= data.len() {
        return out;
    }
    let num_pps = data[pos] as usize;
    pos += 1;

    for _ in 0..num_pps {
        if pos + 2 > data.len() {
            return out;
        }
        let len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if len == 0 || pos + len > data.len() {
            return out;
        }
        out.extend_from_slice(&START_CODE_4);
        out.extend_from_slice(&data[pos..pos + len]);
        pos += len;
    }

    out
}

/// Converts a 4-byte length-prefixed AVCC H.264 packet into Annex-B when not already Annex-B.
pub(crate) fn ensure_h264_annexb_packet(data: &[u8]) -> Vec<u8> {
    if data.is_empty() || has_annexb_start_code(data) {
        return data.to_vec();
    }
    if let Some(converted) = avcc_packet_to_annexb(data) {
        return converted;
    }
    data.to_vec()
}

fn avcc_packet_to_annexb(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() + 8);
    let mut pos = 0usize;
    while pos + 4 <= data.len() {
        let nal_len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos += 4;
        if nal_len == 0 || pos + nal_len > data.len() {
            return None;
        }
        out.extend_from_slice(&START_CODE_4);
        out.extend_from_slice(&data[pos..pos + nal_len]);
        pos += nal_len;
    }
    (pos == data.len() && !out.is_empty()).then_some(out)
}

/// Returns `true` if `data` begins with an Annex-B 3-byte or 4-byte start code.
pub(crate) fn has_annexb_start_code(data: &[u8]) -> bool {
    data.starts_with(&START_CODE_4) || data.starts_with(&[0, 0, 1])
}

/// Returns `true` when an Annex-B H.264 bitstream contains an SPS NAL unit (type 7).
pub(crate) fn contains_h264_sps(data: &[u8]) -> bool {
    contains_nal_type(data, 7)
}

/// Returns `true` when an Annex-B H.264 bitstream contains a PPS NAL unit (type 8).
pub(crate) fn contains_h264_pps(data: &[u8]) -> bool {
    contains_nal_type(data, 8)
}

/// Returns `true` when an Annex-B H.264 bitstream contains an IDR slice NAL unit (type 5).
pub(crate) fn contains_h264_idr(data: &[u8]) -> bool {
    contains_nal_type(data, 5)
}

/// Extracts Annex-B SPS (type 7) and PPS (type 8) NAL units from an in-band H.264 bitstream.
pub(crate) fn extract_inband_h264_sps_pps(data: &[u8]) -> Vec<u8> {
    let mut offsets = Vec::new();
    let mut i = 0usize;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                offsets.push((i, i + 3));
                i += 3;
                continue;
            }
            if i + 4 < data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                offsets.push((i, i + 4));
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    let mut out = Vec::new();
    for (idx, &(_, nal_start)) in offsets.iter().enumerate() {
        if nal_start >= data.len() {
            continue;
        }
        let nal_type = data[nal_start] & 0x1f;
        if nal_type != 7 && nal_type != 8 {
            continue;
        }
        let nal_end = offsets.get(idx + 1).map_or(data.len(), |&(start, _)| start);
        if nal_end > nal_start {
            out.extend_from_slice(&START_CODE_4);
            out.extend_from_slice(&data[nal_start..nal_end]);
        }
    }
    out
}

fn contains_nal_type(data: &[u8], target_nal_type: u8) -> bool {
    let mut i = 0usize;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            let nal_offset = if data[i + 2] == 1 {
                Some(i + 3)
            } else if i + 4 < data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                Some(i + 4)
            } else {
                None
            };
            if let Some(off) = nal_offset {
                if off < data.len() && (data[off] & 0x1f) == target_nal_type {
                    return true;
                }
                i = off + 1;
                continue;
            }
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_inband_sps_and_pps_for_keyframe_prepending() {
        let sps_pps_idr = [
            0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1f, // SPS
            0x00, 0x00, 0x01, 0x68, 0xce, 0x3c, 0x80, // PPS (3-byte start code)
            0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, // IDR
        ];
        assert!(contains_h264_sps(&sps_pps_idr));
        assert!(contains_h264_pps(&sps_pps_idr));
        assert!(contains_h264_idr(&sps_pps_idr));
        let extracted = extract_inband_h264_sps_pps(&sps_pps_idr);
        assert!(contains_h264_sps(&extracted));
        assert!(contains_h264_pps(&extracted));
        assert!(!contains_h264_idr(&extracted));
        assert_eq!(
            extracted,
            vec![
                0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1f, 0x00, 0x00, 0x00, 0x01, 0x68, 0xce,
                0x3c, 0x80,
            ]
        );
    }
}
