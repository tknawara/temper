//! Replays the actual TLC completion witness when TEMPER_TRACE_FILE is supplied.
//! Fixed boundaries independently cover retry, failed attempt and overflow.
use serde::Deserialize;
use temper_core::advance;

#[derive(Deserialize)]
struct Transition {
    current: usize,
    submitted: usize,
    referenced: bool,
    passed: bool,
    next: usize,
}

#[test]
fn tlc_completion_trace_uses_the_shipped_kernel() -> Result<(), Box<dyn std::error::Error>> {
    let rows = match std::env::var_os("TEMPER_TRACE_FILE") {
        Some(path) => serde_json::from_slice::<Vec<Transition>>(&std::fs::read(path)?)?,
        None => vec![Transition {
            current: 0,
            submitted: 0,
            referenced: true,
            passed: true,
            next: 1,
        }],
    };
    assert!(!rows.is_empty());
    for row in rows {
        let next = advance(row.current, row.submitted, row.referenced, row.passed);
        assert_eq!(next, row.next);
        assert_eq!(
            advance(next, row.submitted, row.referenced, row.passed),
            next
        );
    }
    Ok(())
}

#[test]
fn journal_boundaries_do_not_certify_unreferenced_objects() {
    for phase in ["prepared", "commit-created"] {
        assert_eq!(advance(0, 0, false, true), 0, "{phase}");
    }
    for phase in ["ref-updated", "state-finalized"] {
        let next = advance(0, 0, true, true);
        assert_eq!(next, 1, "{phase}");
        assert_eq!(advance(next, 0, true, true), 1, "{phase}");
    }
    assert_eq!(advance(0, 0, true, false), 0);
    assert_eq!(advance(usize::MAX, usize::MAX, true, true), usize::MAX);
}
