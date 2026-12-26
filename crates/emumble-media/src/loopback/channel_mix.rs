//! Sample sanitization and multi-channel (`1..=8` ch) downmix/upmix to stereo.

use std::f64::consts::FRAC_1_SQRT_2;

const LFE_WEIGHT: f64 = 0.25;

#[inline]
pub(super) fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Mixes one interleaved frame of `1..=8` channels into a stereo `(left, right)` pair.
#[inline]
pub(super) fn mix_to_stereo(frame: &[f32]) -> (f32, f32) {
    match frame.len() {
        0 => (0.0, 0.0),
        1 => {
            let m = sanitize_sample(frame[0]);
            (m, m)
        }
        2 => (sanitize_sample(frame[0]), sanitize_sample(frame[1])),
        3 => {
            let l = f64::from(sanitize_sample(frame[0]));
            let r = f64::from(sanitize_sample(frame[1]));
            let c = f64::from(sanitize_sample(frame[2])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + FRAC_1_SQRT_2);
            (((l + c) * norm) as f32, ((r + c) * norm) as f32)
        }
        4 => {
            let fl = f64::from(sanitize_sample(frame[0]));
            let fr = f64::from(sanitize_sample(frame[1]));
            let bl = f64::from(sanitize_sample(frame[2])) * FRAC_1_SQRT_2;
            let br = f64::from(sanitize_sample(frame[3])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + FRAC_1_SQRT_2);
            (((fl + bl) * norm) as f32, ((fr + br) * norm) as f32)
        }
        5 => {
            let fl = f64::from(sanitize_sample(frame[0]));
            let fr = f64::from(sanitize_sample(frame[1]));
            let fc = f64::from(sanitize_sample(frame[2])) * FRAC_1_SQRT_2;
            let bl = f64::from(sanitize_sample(frame[3])) * FRAC_1_SQRT_2;
            let br = f64::from(sanitize_sample(frame[4])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + 2.0 * FRAC_1_SQRT_2);
            (
                ((fl + fc + bl) * norm) as f32,
                ((fr + fc + br) * norm) as f32,
            )
        }
        6 => {
            // 5.1 layout: FL, FR, FC, LFE, BL/SL, BR/SR
            let fl = f64::from(sanitize_sample(frame[0]));
            let fr = f64::from(sanitize_sample(frame[1]));
            let fc = f64::from(sanitize_sample(frame[2])) * FRAC_1_SQRT_2;
            let lfe = f64::from(sanitize_sample(frame[3])) * LFE_WEIGHT;
            let sl = f64::from(sanitize_sample(frame[4])) * FRAC_1_SQRT_2;
            let sr = f64::from(sanitize_sample(frame[5])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + 2.0 * FRAC_1_SQRT_2 + LFE_WEIGHT);
            (
                ((fl + fc + lfe + sl) * norm) as f32,
                ((fr + fc + lfe + sr) * norm) as f32,
            )
        }
        8 => {
            // 7.1 layout: FL, FR, FC, LFE, BL, BR, SL, SR
            let fl = f64::from(sanitize_sample(frame[0]));
            let fr = f64::from(sanitize_sample(frame[1]));
            let fc = f64::from(sanitize_sample(frame[2])) * FRAC_1_SQRT_2;
            let lfe = f64::from(sanitize_sample(frame[3])) * LFE_WEIGHT;
            let bl = f64::from(sanitize_sample(frame[4])) * FRAC_1_SQRT_2;
            let br = f64::from(sanitize_sample(frame[5])) * FRAC_1_SQRT_2;
            let sl = f64::from(sanitize_sample(frame[6])) * FRAC_1_SQRT_2;
            let sr = f64::from(sanitize_sample(frame[7])) * FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + 3.0 * FRAC_1_SQRT_2 + LFE_WEIGHT);
            (
                ((fl + fc + lfe + bl + sl) * norm) as f32,
                ((fr + fc + lfe + br + sr) * norm) as f32,
            )
        }
        _ => {
            let fl = f64::from(sanitize_sample(frame[0]));
            let fr = f64::from(sanitize_sample(frame[1]));
            let fc = f64::from(sanitize_sample(frame[2])) * FRAC_1_SQRT_2;
            let lfe = f64::from(sanitize_sample(frame[3])) * LFE_WEIGHT;
            let mut l_sum = fl + fc + lfe;
            let mut r_sum = fr + fc + lfe;
            let mut l_w = 1.0 + FRAC_1_SQRT_2 + LFE_WEIGHT;
            let mut r_w = l_w;
            for (idx, &sample) in frame.iter().enumerate().skip(4) {
                let s = f64::from(sanitize_sample(sample)) * FRAC_1_SQRT_2;
                if idx % 2 == 0 {
                    l_sum += s;
                    l_w += FRAC_1_SQRT_2;
                } else {
                    r_sum += s;
                    r_w += FRAC_1_SQRT_2;
                }
            }
            ((l_sum / l_w) as f32, (r_sum / r_w) as f32)
        }
    }
}
