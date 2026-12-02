use crate::error::{DuxError, Result};

/// Format a byte count into IEC (`KiB`) or SI (`KB`) human-readable units.
pub fn format_bytes(bytes: u64, si: bool) -> String {
    let base: f64 = if si { 1000.0 } else { 1024.0 };
    let units = if si {
        ["B", "KB", "MB", "GB", "TB", "PB"]
    } else {
        ["B", "KiB", "MiB", "GiB", "TiB", "PiB"]
    };

    if bytes < base as u64 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= base && idx + 1 < units.len() {
        value /= base;
        idx += 1;
    }
    format!("{value:.1} {}", units[idx])
}

/// Parse a size threshold such as `10M`, `1GiB`, or `512`.
pub fn parse_size(input: &str) -> Result<u64> {
    let s = input.trim();
    if s.is_empty() {
        return Err(DuxError::InvalidSize(input.to_string()));
    }

    let split_idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let (num_part, unit_part) = s.split_at(split_idx);
    let num: f64 = num_part
        .parse()
        .map_err(|_| DuxError::InvalidSize(input.to_string()))?;
    if num < 0.0 {
        return Err(DuxError::InvalidSize(input.to_string()));
    }

    let mult: f64 = match unit_part.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "k" | "kib" => 1024.0,
        "kb" => 1000.0,
        "m" | "mib" => 1024.0_f64.powi(2),
        "mb" => 1000.0_f64.powi(2),
        "g" | "gib" => 1024.0_f64.powi(3),
        "gb" => 1000.0_f64.powi(3),
        "t" | "tib" => 1024.0_f64.powi(4),
        "tb" => 1000.0_f64.powi(4),
        _ => return Err(DuxError::InvalidSize(input.to_string())),
    };

    Ok((num * mult) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_iec_and_si() {
        assert_eq!(format_bytes(512, false), "512 B");
        assert_eq!(format_bytes(1024, false), "1.0 KiB");
        assert_eq!(format_bytes(1000, true), "1.0 KB");
        assert_eq!(format_bytes(1024 * 1024 * 5, false), "5.0 MiB");
    }

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size("512").unwrap(), 512);
        assert_eq!(parse_size("10M").unwrap(), 10 * 1024 * 1024);
        assert_eq!(parse_size("2GB").unwrap(), 2_000_000_000);
        assert!(parse_size("abc").is_err());
    }
}
