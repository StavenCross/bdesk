//! Read-only lookup. Never pass dispatch or a pre-dispatch authorization check.
use super::{EXPIRED, Result};
pub(super) fn discover<T>(mut query: impl FnMut() -> Result<T>) -> Result<T> {
    // Qt may remove a child between GetChildren and GetRole. Begin at
    // the same application again, never accept a partial walk as unique.
    match query() {
        Err("role" | "children" | "interfaces" | EXPIRED) => query(),
        result => result,
    }
}

#[test]
fn transient_role_loss_restarts_the_read_once() {
    let mut reads = 0;
    let result = discover(|| {
        reads += 1;
        if reads == 1 {
            Err("role")
        } else {
            Ok("new object")
        }
    });
    assert_eq!(result, Ok("new object"));
    assert_eq!(reads, 2);
}

#[test]
fn ambiguous_or_unrelated_objects_are_final() {
    for reason in [
        "ambiguous_action",
        "ambiguous_editor",
        "different_app",
        "missing_button",
        "target_changed",
        "unknown",
        "traversal_limit",
    ] {
        let mut reads = 0;
        let result: Result<()> = discover(|| {
            reads += 1;
            Err(reason)
        });
        assert_eq!(result, Err(reason));
        assert_eq!(reads, 1);
    }
}

#[test]
fn persistent_object_loss_is_bounded() {
    for reason in ["role", "children", "interfaces", EXPIRED] {
        let mut reads = 0;
        let result: Result<()> = discover(|| {
            reads += 1;
            Err(reason)
        });
        assert_eq!(result, Err(reason));
        assert_eq!(reads, 2);
    }
}
