use std::sync::atomic::{AtomicU64, Ordering};

/// A subscription or waiting review. One process-local counter gives each a unique ID
/// so dropping an old handle cannot cancel its replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id(u64);

impl Id {
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}
