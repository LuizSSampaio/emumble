//! Hex color parsing and WCAG contrast helpers for the scheme editor.

/// Minimum contrast ratio for WCAG AAA body text.
pub const CONTRAST_AAA: f32 = 7.0;
/// Minimum contrast ratio for WCAG AA body text.
pub const CONTRAST_AA: f32 = 4.5;
/// Minimum contrast ratio for WCAG AA large text.
pub const CONTRAST_AA_LARGE: f32 = 3.0;

/// Parses `#rgb`, `#rrggbb`, or `#rrggbbaa` into its RGB channels.
pub fn parse_hex_rgb(raw: &str) -> Option<[u8; 3]> {
    let hex = raw.trim().strip_prefix('#')?;
    let byte = |text: &str| u8::from_str_radix(text, 16).ok();
    match hex.len() {
        3 => {
            let mut out = [0u8; 3];
            for (idx, ch) in hex.chars().enumerate() {
                let digit = ch.to_digit(16)? as u8;
                out[idx] = digit * 17;
            }
            Some(out)
        }
        6 | 8 => Some([byte(&hex[0..2])?, byte(&hex[2..4])?, byte(&hex[4..6])?]),
        _ => None,
    }
}

/// Computes the WCAG 2.x relative luminance of an sRGB color.
pub fn relative_luminance(rgb: [u8; 3]) -> f32 {
    let channel = |value: u8| {
        let srgb = f32::from(value) / 255.0;
        if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])
}

/// Computes the WCAG contrast ratio between two hex colors.
pub fn contrast_ratio(foreground: &str, background: &str) -> Option<f32> {
    let fg = relative_luminance(parse_hex_rgb(foreground)?);
    let bg = relative_luminance(parse_hex_rgb(background)?);
    let (lighter, darker) = if fg >= bg { (fg, bg) } else { (bg, fg) };
    Some((lighter + 0.05) / (darker + 0.05))
}

/// WCAG conformance bucket for a contrast ratio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContrastGrade {
    BelowAa,
    AaLarge,
    Aa,
    Aaa,
}

impl ContrastGrade {
    pub fn for_ratio(ratio: f32) -> Self {
        if ratio >= CONTRAST_AAA {
            Self::Aaa
        } else if ratio >= CONTRAST_AA {
            Self::Aa
        } else if ratio >= CONTRAST_AA_LARGE {
            Self::AaLarge
        } else {
            Self::BelowAa
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BelowAa => "Below AA",
            Self::AaLarge => "AA Large",
            Self::Aa => "AA",
            Self::Aaa => "AAA",
        }
    }

    pub fn meets_aa(self) -> bool {
        matches!(self, Self::Aa | Self::Aaa)
    }
}

/// Contrast ratio and WCAG grade for a foreground/background color pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastReport {
    pub ratio: f32,
    pub grade: ContrastGrade,
}

pub fn contrast_report(foreground: &str, background: &str) -> Option<ContrastReport> {
    let ratio = contrast_ratio(foreground, background)?;
    Some(ContrastReport {
        ratio,
        grade: ContrastGrade::for_ratio(ratio),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_short_long_and_alpha_hex_colors() {
        assert_eq!(parse_hex_rgb("#abc"), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(parse_hex_rgb("#010203"), Some([1, 2, 3]));
        assert_eq!(parse_hex_rgb("#a1b2c3ff"), Some([0xa1, 0xb2, 0xc3]));
        assert_eq!(parse_hex_rgb("010203"), None);
        assert_eq!(parse_hex_rgb("#12"), None);
        assert_eq!(parse_hex_rgb("#zzzzzz"), None);
    }

    #[test]
    fn contrast_reports_ratios_and_grades() {
        let black_white = contrast_report("#000000", "#ffffff").expect("valid");
        assert!((black_white.ratio - 21.0).abs() < 0.01);
        assert_eq!(black_white.grade, ContrastGrade::Aaa);
        assert!(black_white.grade.meets_aa());

        let same = contrast_report("#123456", "#123456").expect("valid");
        assert!((same.ratio - 1.0).abs() < 0.001);
        assert_eq!(same.grade, ContrastGrade::BelowAa);

        assert_eq!(ContrastGrade::for_ratio(3.2), ContrastGrade::AaLarge);
        assert_eq!(ContrastGrade::for_ratio(5.0), ContrastGrade::Aa);
        assert_eq!(ContrastGrade::for_ratio(1.5), ContrastGrade::BelowAa);
        assert_eq!(ContrastGrade::for_ratio(8.0), ContrastGrade::Aaa);
        assert_eq!(contrast_ratio("#fff", "bad"), None);
    }
}
