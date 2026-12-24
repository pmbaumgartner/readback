//! Pele 1.13.0 (scripts/update-pele.sh vendors it here), compiled to QuickJS bytecode
//! at build time. It is a crate of its own so that compile runs only when `pele.js`
//! changes, not with every change to the app.
use rquickjs::{embed, loader::Bundle};

/// Pele's ES module, as the module `pele`.
pub static PELE: Bundle = embed! { "pele": "pele.js" };

// `embed!` reads the file without telling cargo; this rebuilds the crate when it changes.
const _: &str = include_str!("../pele.js");
