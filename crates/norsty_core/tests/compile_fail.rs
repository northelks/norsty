//! Untrusted text cannot reach a tool argument or a format string.
#[test]
fn untrusted_stays_untrusted() {
    trybuild::TestCases::new().compile_fail("tests/ui/*.rs");
}
