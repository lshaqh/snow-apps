//! Session-wide manual camera state shared between the Qt recording controller
//! and the Rust input recorder. The controller owns the toggle (so it can paint
//! the recording border and rebind the shortcut), while the input recorder
//! consumes state changes and writes camera keyframes into the input timeline.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static REVISION: AtomicU64 = AtomicU64::new(0);

/// Request a manual camera state change. Safe to call from the FFI thread.
pub fn request(active: bool) {
    ACTIVE.store(active, Ordering::Release);
    REVISION.fetch_add(1, Ordering::AcqRel);
}

/// Returns the latest requested state when it differs from `seen_revision`,
/// and advances `seen_revision` to the consumed revision.
pub fn pending_request(seen_revision: &mut u64) -> Option<bool> {
    let revision = REVISION.load(Ordering::Acquire);
    if revision <= *seen_revision {
        return None;
    }
    *seen_revision = revision;
    Some(ACTIVE.load(Ordering::Acquire))
}

/// Reset the request channel before a new recording starts, returning the
/// revision the new recorder should start watching from.
pub fn reset() -> u64 {
    ACTIVE.store(false, Ordering::Release);
    REVISION.fetch_add(1, Ordering::AcqRel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_consumed_once_in_order() {
        reset();
        let mut seen = REVISION.load(Ordering::Acquire);
        assert_eq!(pending_request(&mut seen), None);
        request(true);
        assert_eq!(pending_request(&mut seen), Some(true));
        assert_eq!(pending_request(&mut seen), None);
        request(false);
        assert_eq!(pending_request(&mut seen), Some(false));
        assert_eq!(pending_request(&mut seen), None);
    }
}
