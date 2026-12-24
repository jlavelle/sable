//! Trim surrounding space. Signs, separators and partial numbers stay invalid.
pub(super) fn valid_minutes(text: &str) -> Option<u8> {
    let text = text.trim();
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u8>().ok().filter(|m| (1..=60).contains(m))
}
