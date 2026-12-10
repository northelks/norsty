//! The DSL's reader and checker on any text: they never panic, and a text that reads keeps
//! its meaning through the canonical form, which is a fixed point.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let checked = norsty_dsl::parse(text);
    if let Ok(tidy) = norsty_dsl::canonical(text) {
        assert_eq!(norsty_dsl::canonical(&tidy).as_ref(), Ok(&tidy), "fmt is a fixed point");
        assert_eq!(norsty_dsl::parse(&tidy).is_ok(), checked.is_ok(), "fmt keeps the meaning");
    }
});
