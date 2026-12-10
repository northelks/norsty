// Nor can it be formatted into a string.
fn main() {
    let u = norsty_core::Untrusted::new("x".to_string());
    let _s = format!("{u}");
}
