//! The one check of a ticker: the only way text becomes one.

/// The ticker `raw` names, in capitals: a letter, then letters, digits, `.` or `-`
/// (`BRK.B`), at most 12 characters.
///
/// Plain ASCII only, and nothing is guessed: a look-alike (`ААPL` in Cyrillic) is refused,
/// not mapped, and no accepted name can leave a folder.
#[must_use]
pub fn ticker(raw: &str) -> Option<String> {
    let name = raw.trim().to_ascii_uppercase();
    let mut chars = name.chars();
    let ok = name.len() <= 12
        && chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '.' | '-'));
    ok.then_some(name)
}
