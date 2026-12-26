//! Color, dash, and number formatting helpers shared by the UI, renderer, and exporter.

use crate::models::DashStyle;

pub(crate) fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded = value.round();
    if (value - rounded).abs() < 1e-4 {
        return format!("{}", if rounded == 0.0 { 0 } else { rounded as i64 });
    }
    let formatted = format!("{:.2}", value);
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

pub(crate) fn parse_dash_custom(text: &str) -> Option<Vec<f64>> {
    let mut values = Vec::new();
    for part in text.split(|ch: char| ch == ',' || ch.is_whitespace()) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let value = part.parse::<f64>().ok()?;
        if !value.is_finite() || value <= 0.0 {
            return None;
        }
        values.push(value);
    }
    (!values.is_empty()).then_some(values)
}

pub(crate) fn normalize_hex_color(color: &str) -> String {
    let trimmed = color.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return format!("#{}", hex.to_ascii_lowercase());
        }
        if hex.len() == 3 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            let mut expanded = String::with_capacity(7);
            expanded.push('#');
            for ch in hex.chars() {
                expanded.push(ch);
                expanded.push(ch);
            }
            return expanded.to_ascii_lowercase();
        }
    }
    "#000000".to_string()
}

pub(crate) fn parse_hex_rgb(color: &str) -> (u8, u8, u8) {
    let hex = normalize_hex_color(color);
    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0);
    (r, g, b)
}

pub(crate) fn hex_to_rgba(color: &str, alpha: f64) -> String {
    let (r, g, b) = parse_hex_rgb(color);
    format!("rgba({}, {}, {}, {:.3})", r, g, b, alpha.clamp(0.0, 1.0))
}

pub(crate) fn dash_values(dash: &DashStyle) -> Vec<f64> {
    match dash {
        DashStyle::Solid => Vec::new(),
        DashStyle::Dashed => vec![8.0, 5.0],
        DashStyle::Dotted => vec![1.5, 4.0],
        DashStyle::DashDotted => vec![8.0, 4.0, 1.5, 4.0],
        DashStyle::Custom(values) => values
            .iter()
            .copied()
            .filter(|value| *value > 0.0)
            .collect(),
    }
}
