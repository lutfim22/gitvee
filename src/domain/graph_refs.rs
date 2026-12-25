use std::collections::HashMap;

use super::{Reference, ReferenceKind, References};

#[derive(Default)]
pub(crate) struct CommitRefs {
    pub(crate) refs: Vec<Reference>,
    pub(crate) detached_head: bool,
    pub(crate) stash: Option<Reference>,
}

pub(crate) fn group(
    references: Option<&References>,
    detached_head: Option<&str>,
) -> HashMap<String, CommitRefs> {
    let mut groups = HashMap::<String, CommitRefs>::new();
    for reference in references.into_iter().flat_map(|data| &data.entries) {
        let Some(tip) = &reference.tip else {
            continue;
        };
        if reference.kind == ReferenceKind::Stash {
            groups
                .entry(tip.clone())
                .or_default()
                .stash
                .get_or_insert_with(|| reference.clone());
        } else if priority(reference).is_some() {
            groups
                .entry(tip.clone())
                .or_default()
                .refs
                .push(reference.clone());
        }
    }
    for group in groups.values_mut() {
        group.refs.sort_by(|left, right| {
            priority(left)
                .cmp(&priority(right))
                .then_with(|| left.name.cmp(&right.name))
        });
    }
    if let Some(head) = detached_head {
        groups.entry(head.to_owned()).or_default().detached_head = true;
    }
    groups
}

fn priority(reference: &Reference) -> Option<u8> {
    match reference.kind {
        ReferenceKind::Branch if reference.is_current => Some(0),
        ReferenceKind::Branch => Some(1),
        ReferenceKind::Remote => Some(2),
        ReferenceKind::Tag => Some(3),
        ReferenceKind::Stash | ReferenceKind::Worktree => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(kind: ReferenceKind, name: &str, tip: &str, is_current: bool) -> Reference {
        Reference {
            kind,
            name: name.into(),
            tip: Some(tip.into()),
            is_current,
        }
    }

    #[test]
    fn ranks_checked_out_branch_and_groups_by_commit() {
        use ReferenceKind::*;
        let mut data = References {
            entries: vec![
                reference(Tag, "v1", "one", false),
                reference(Remote, "origin/main", "two", false),
                reference(Remote, "upstream/main", "one", false),
                reference(Branch, "alpha", "one", false),
                reference(Branch, "zeta", "one", true),
                reference(Branch, "beta", "one", false),
                reference(Worktree, "active", "one", true),
            ],
            ..References::default()
        };
        let groups = group(Some(&data), None);
        let names = |entry: &CommitRefs| {
            entry
                .refs
                .iter()
                .map(|item| item.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&groups["one"]),
            ["zeta", "alpha", "beta", "upstream/main", "v1"]
        );
        assert_eq!(names(&groups["two"]), ["origin/main"]);

        data.entries[4].is_current = false;
        data.entries.reverse();
        let groups = group(Some(&data), Some("one"));
        assert!(groups["one"].detached_head);
        assert_eq!(
            names(&groups["one"]),
            ["alpha", "beta", "zeta", "upstream/main", "v1"]
        );
        let head_only = group(None, Some("three"));
        assert!(head_only["three"].detached_head && head_only["three"].refs.is_empty());
    }
}
