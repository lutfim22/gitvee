use std::borrow::Cow;

use super::{Author, Commit};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) const COMMIT_COUNT: usize = 100_000;

const BLOCK_SIZE: usize = 48;
const SIDE_BRANCH_ROW: usize = 40;
const SHARED_MERGE_ROW: usize = 4;

const AUTHORS: [Author; 5] = [
    Author {
        name: Cow::Borrowed("Maya Ellis"),
        initials: Cow::Borrowed("ME"),
    },
    Author {
        name: Cow::Borrowed("Noah Chen"),
        initials: Cow::Borrowed("NC"),
    },
    Author {
        name: Cow::Borrowed("Rani Shah"),
        initials: Cow::Borrowed("RS"),
    },
    Author {
        name: Cow::Borrowed("Leo Martins"),
        initials: Cow::Borrowed("LM"),
    },
    Author {
        name: Cow::Borrowed("Avery Jones"),
        initials: Cow::Borrowed("AJ"),
    },
];

const SUBJECTS: [&str; 8] = [
    "Add keyboard navigation for history",
    "Document the Windows smoke test",
    "Keep selection when refreshing history",
    "Simplify repository status parsing",
    "Record missing parents in the fixture",
    "Reduce allocations during layout",
    "Cover branch joins in graph tests",
    "Keep author initials readable at small sizes",
];

pub(crate) fn synthetic_commits(count: usize) -> Vec<Commit> {
    (0..count)
        .map(|row| {
            let id = count - row;
            let block_row = row % BLOCK_SIZE;
            let complete_block = count - (row - block_row) >= BLOCK_SIZE;
            let (parents, subject) = if complete_block && block_row < SHARED_MERGE_ROW {
                // The opening diamond rejoins at a commit that is itself a merge.
                match block_row {
                    0 => (vec![id - 1, id - 2], "Merge history navigation"),
                    1 => (vec![id - 3], "Document the Windows smoke test"),
                    _ => (vec![id - 1], SUBJECTS[row % SUBJECTS.len()]),
                }
            } else if complete_block && block_row == SHARED_MERGE_ROW {
                (
                    vec![id - 1, id - (SIDE_BRANCH_ROW - SHARED_MERGE_ROW)],
                    "Merge history layout improvements",
                )
            } else if complete_block && block_row == SIDE_BRANCH_ROW - 1 {
                // The main line skips the side commit. Both lines reach the next common ancestor.
                (vec![id - 2], "Refine history panel spacing")
            } else if complete_block && block_row == SIDE_BRANCH_ROW {
                (vec![id - 1], "Add jump-to-commit navigation")
            } else {
                (vec![id - 1], SUBJECTS[row % SUBJECTS.len()])
            };
            Commit {
                id,
                parents,
                author: AUTHORS[row % AUTHORS.len()].clone(),
                subject: Cow::Borrowed(subject),
                oid: None,
                is_stash: false,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_is_deterministic_and_handles_partial_blocks() {
        let commits = synthetic_commits(50);
        assert_eq!(commits, synthetic_commits(50));
        assert_eq!(commits.len(), 50);
        assert_eq!(commits[0].parents, [49, 48]);
        assert_eq!(commits[1].parents, [46]);
        assert_eq!(commits[4].parents, [45, 10]);
        assert_eq!(commits[39].parents, [9]);
        assert_eq!(commits[40].parents, [9]);
        assert_eq!(commits[49].parents, [0]);
        assert!(synthetic_commits(0).is_empty());
    }
}
