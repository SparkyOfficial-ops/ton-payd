use ulid::Ulid;

/// Generates a unique, human-safe memo string such as `tp_01JXYZ...`.
pub fn generate_text_memo(prefix: &str) -> String {
    format!("{prefix}{}", Ulid::new())
}

/// Formats a compact 64-bit binary invoice tag as a canonical memo lookup string.
pub fn format_binary_memo(tag: u64) -> String {
    format!("tp_bin_{tag:016x}")
}

/// Normalizes an incoming payment comment by trimming surrounding whitespace & null bytes.
pub fn normalize_memo(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
