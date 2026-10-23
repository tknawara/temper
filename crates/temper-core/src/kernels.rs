//! These executable bodies are compiled by Cargo and verified directly by Verus.
//! Parser identity, set-membership and diagnostic checks are trusted adapters:
//! their booleans are facts, not claims established by this module.
use vstd::prelude::*;

verus! {

pub fn valid_range(start: usize, end: usize, length: usize) -> (valid: bool)
    ensures valid == (start <= end && end <= length),
{
    start <= end && end <= length
}

pub fn accepts(expected: usize, observed: usize, unique: bool, identities: bool,
    diagnostics: bool, all_pass: bool) -> (accepted: bool)
    ensures accepted == (expected > 0 && expected == observed && unique
        && identities && diagnostics && all_pass),
{
    expected > 0 && expected == observed && unique && identities && diagnostics && all_pass
}

/// A repeated submitted ordinal cannot advance the successor ordinal again.
/// At the machine maximum, refuse rather than wrap into an earlier stage.
pub fn advance(current: usize, submitted: usize, referenced: bool, passed: bool) -> (next: usize)
    ensures
        next >= current,
        next as int == if current == submitted && referenced && passed && current < usize::MAX {
            current as int + 1
        } else { current as int },
{
    if current == submitted && referenced && passed && current < usize::MAX {
        current + 1
    } else {
        current
    }
}

proof fn acceptance_witness() {
    assert(1usize > 0 && 1usize == 1usize && true && true && true && true);
}

proof fn advance_at_most_once(current: usize, submitted: usize)
    requires current == submitted, current < usize::MAX,
    ensures current + 1 != submitted,
{
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acceptance_needs_every_fact_and_nonempty_exact_counts() {
        assert!(accepts(1, 1, true, true, true, true));
        assert!(!accepts(0, 0, true, true, true, true));
        assert!(!accepts(1, 2, true, true, true, true));
        for absent in 0..4 {
            let mut facts = [true; 4];
            facts[absent] = false;
            assert!(!accepts(2, 2, facts[0], facts[1], facts[2], facts[3]));
        }
    }

    #[test]
    fn range_boundaries_are_total() {
        assert!(valid_range(0, 0, 0));
        assert!(valid_range(usize::MAX, usize::MAX, usize::MAX));
        assert!(!valid_range(2, 1, 3));
        assert!(!valid_range(0, usize::MAX, usize::MAX - 1));
    }

    #[test]
    fn only_referenced_pass_advances_once() {
        assert_eq!(advance(0, 0, true, true), 1);
        assert_eq!(advance(1, 0, true, true), 1);
        assert_eq!(advance(0, 0, false, true), 0);
        assert_eq!(advance(0, 0, true, false), 0);
        assert_eq!(advance(usize::MAX, usize::MAX, true, true), usize::MAX);
    }
}
