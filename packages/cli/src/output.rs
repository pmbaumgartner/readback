//! How commands print JSON on stdout.
pub(crate) fn emit(value: serde_json::Value) {
    println!("{value:#}");
}
