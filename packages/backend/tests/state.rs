// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
use readback_backend::state::{OpenTabs, Store};
use std::fs;
#[test]
fn app_state_survives_restart() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("review.md");
    fs::write(&path, "original").unwrap();
    let tabs = OpenTabs {
        order: vec![path.to_str().unwrap().into()],
        active: Some(path.to_str().unwrap().into()),
    };
    let first = Store::new(root.path());
    first.update(|s| s.open_tabs = tabs.clone()).unwrap();
    first.update(|s| s.preferences.key_hints = true).unwrap();
    drop(first);
    let second = Store::new(root.path()).read().unwrap();
    assert_eq!(second.open_tabs, tabs);
    assert!(second.preferences.key_hints);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(root.path().join("state.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}
