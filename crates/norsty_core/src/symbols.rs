//! The trusted symbol resolver: the only way text becomes a ticker (spec 1d.2).
//!
//! It never guesses. A ticker is plain ASCII capitals, digits, `.` or `/` (`BRK.B`,
//! `BTC/USD`), at most 12 characters, and must be a symbol the caller knows (the store,
//! the run's ticker set). Look-alikes (`ААPL` in Cyrillic, fullwidth `ＴＳＬＡ`) are
//! refused, not mapped: a model that read untrusted text names a symbol only through here.

/// The ticker `raw` names, if it is a well-formed ticker that `known` accepts.
pub fn resolve(raw: &str, known: impl Fn(&str) -> bool) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 12 {
        return Err(format!("\"{}\" is not a ticker", t.escape_default()));
    }
    if let Some(c) = t.chars().find(|c| !c.is_ascii()) {
        return Err(format!(
            "\"{}\" has the non-ASCII character U+{:04X}: tickers are never guessed from look-alikes",
            t.escape_default(),
            c as u32
        ));
    }
    let up = t.to_ascii_uppercase();
    let ok = up.starts_with(|c: char| c.is_ascii_uppercase())
        && up.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '.' || c == '/');
    if !ok {
        return Err(format!("\"{up}\" is not a ticker"));
    }
    if !known(&up) {
        return Err(format!("{up} is not a known symbol"));
    }
    Ok(up)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(s: &str) -> bool {
        ["AAPL", "TSLA", "BRK.B", "BTC/USD"].contains(&s)
    }

    #[test]
    fn plain_tickers_resolve_and_look_alikes_do_not() {
        assert_eq!(resolve(" aapl ", known).unwrap(), "AAPL");
        assert_eq!(resolve("BRK.B", known).unwrap(), "BRK.B");
        assert_eq!(resolve("BTC/USD", known).unwrap(), "BTC/USD");
        assert!(resolve("ААPL", known).unwrap_err().contains("U+0410"));
        assert!(resolve("ＴＳＬＡ", known).is_err());
        assert!(resolve("TSLA\u{200b}", known).is_err());
        assert!(resolve("MSFT", known).unwrap_err().contains("not a known"));
        assert!(resolve("1AB", known).is_err());
        assert!(resolve("", known).is_err());
    }
}
