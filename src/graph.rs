use std::{borrow::Cow, collections::HashMap, ops::Range};

mod fixture;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use fixture::COMMIT_COUNT;
pub(crate) use fixture::synthetic_commits;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Author {
    pub(crate) name: Cow<'static, str>,
    pub(crate) initials: Cow<'static, str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Commit {
    pub(crate) id: usize,
    pub(crate) parents: Vec<usize>,
    pub(crate) author: Author,
    pub(crate) subject: Cow<'static, str>,
    pub(crate) oid: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Segment {
    Through { lane: usize },
    Incoming { lane: usize },
    Parent { from: usize, to: usize },
    Join { junction: usize, branch: usize },
    Boundary { from: usize, to: usize },
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PendingLane {
    commit: usize,
    primary: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) commit: Commit,
    pub(crate) lane: usize,
    segments: Range<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LayoutError {
    SegmentLimit,
    DuplicateCommit(usize),
    DuplicateParent { commit: usize, parent: usize },
    ParentOutOfOrder { commit: usize, parent: usize },
}

#[derive(Debug)]
pub(crate) struct History {
    rows: Vec<Row>,
    segments: Vec<Segment>,
    lane_count: usize,
}

impl History {
    /// Accepts a page in child-before-parent order.
    /// A parent absent from the page ends at a visible boundary.
    pub(crate) fn layout(commits: Vec<Commit>) -> Result<Self, LayoutError> {
        let mut positions = HashMap::with_capacity(commits.len());
        for (row, commit) in commits.iter().enumerate() {
            if positions.insert(commit.id, row).is_some() {
                return Err(LayoutError::DuplicateCommit(commit.id));
            }
        }

        let mut rows = Vec::with_capacity(commits.len());
        let mut segments = Vec::with_capacity(commits.len());
        let mut lanes = Vec::new();
        let mut lane_count = 0;

        const MAX_SEGMENTS: usize = 2_000_000;
        for (row_index, commit) in commits.into_iter().enumerate() {
            if segments.len() + lanes.len() + commit.parents.len() + 1 > MAX_SEGMENTS {
                return Err(LayoutError::SegmentLimit);
            }
            let incoming = find_lane(&lanes, commit.id);
            let lane = incoming.unwrap_or_else(|| open_lane(&lanes));
            let start = segments.len();

            for (index, target) in lanes.iter_mut().enumerate() {
                let Some(pending) = *target else { continue };
                if pending.commit == commit.id {
                    segments.push(if pending.primary {
                        Segment::Incoming { lane: index }
                    } else {
                        Segment::Join {
                            junction: lane,
                            branch: index,
                        }
                    });
                    *target = None;
                } else {
                    segments.push(Segment::Through { lane: index });
                }
            }

            let mut missing = false;
            for (parent_index, &parent) in commit.parents.iter().enumerate() {
                if commit.parents[..parent_index].contains(&parent) {
                    return Err(LayoutError::DuplicateParent {
                        commit: commit.id,
                        parent,
                    });
                }
                let Some(&parent_row) = positions.get(&parent) else {
                    missing = true;
                    continue;
                };
                if parent_row <= row_index {
                    return Err(LayoutError::ParentOutOfOrder {
                        commit: commit.id,
                        parent,
                    });
                }

                let existing = find_lane(&lanes, parent);
                let to = if parent_index == 0 {
                    // Keep this line distinct until the shared ancestor. Its row draws the join.
                    reserve_lane(&mut lanes, lane, parent, existing.is_none());
                    lane
                } else {
                    existing.unwrap_or_else(|| {
                        let target = open_lane(&lanes);
                        reserve_lane(&mut lanes, target, parent, true);
                        target
                    })
                };
                segments.push(Segment::Parent { from: lane, to });
            }

            if missing {
                let to = open_lane(&lanes);
                segments.push(Segment::Boundary { from: lane, to });
                lane_count = lane_count.max(to + 1);
            }
            lane_count = lane_count.max(lanes.len()).max(lane + 1);
            rows.push(Row {
                commit,
                lane,
                segments: start..segments.len(),
            });
        }

        Ok(Self {
            rows,
            segments,
            lane_count,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn lane_count(&self) -> usize {
        self.lane_count
    }

    pub(crate) fn rows_in(&self, range: Range<usize>) -> &[Row] {
        let start = range.start.min(self.len());
        let end = range.end.max(start).min(self.len());
        &self.rows[start..end]
    }

    pub(crate) fn segments(&self, row: &Row) -> &[Segment] {
        &self.segments[row.segments.clone()]
    }
}

fn find_lane(lanes: &[Option<PendingLane>], commit: usize) -> Option<usize> {
    lanes.iter().position(|&target| {
        target
            == Some(PendingLane {
                commit,
                primary: true,
            })
    })
}

fn reserve_lane(lanes: &mut Vec<Option<PendingLane>>, lane: usize, commit: usize, primary: bool) {
    let pending = Some(PendingLane { commit, primary });
    if lane == lanes.len() {
        lanes.push(pending);
    } else {
        debug_assert!(lanes[lane].is_none());
        lanes[lane] = pending;
    }
}

fn open_lane(lanes: &[Option<PendingLane>]) -> usize {
    lanes
        .iter()
        .position(Option::is_none)
        .unwrap_or(lanes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: usize, parents: &[usize]) -> Commit {
        Commit {
            id,
            parents: parents.to_vec(),
            author: Author {
                name: "Test Author".into(),
                initials: "TA".into(),
            },
            subject: "Test commit".into(),
            oid: None,
        }
    }

    #[test]
    fn linear_history_stays_in_one_lane() {
        let history = History::layout(vec![commit(2, &[1]), commit(1, &[])]).unwrap();
        let rows = history.rows_in(0..2);
        assert_eq!(history.lane_count(), 1);
        assert_eq!(
            history.segments(&rows[0]),
            [Segment::Parent { from: 0, to: 0 }]
        );
        assert_eq!(history.segments(&rows[1]), [Segment::Incoming { lane: 0 }]);
    }

    #[test]
    fn diamond_forks_and_rejoins_the_same_ancestor() {
        let history = History::layout(vec![
            commit(4, &[3, 2]),
            commit(3, &[1]),
            commit(2, &[1]),
            commit(1, &[]),
        ])
        .unwrap();
        let rows = history.rows_in(0..4);
        assert_eq!(
            rows.iter().map(|row| row.lane).collect::<Vec<_>>(),
            [0, 0, 1, 0]
        );
        assert_eq!(
            history.segments(&rows[0]),
            [
                Segment::Parent { from: 0, to: 0 },
                Segment::Parent { from: 0, to: 1 }
            ]
        );
        assert_eq!(
            history.segments(&rows[1]),
            [
                Segment::Incoming { lane: 0 },
                Segment::Through { lane: 1 },
                Segment::Parent { from: 0, to: 0 }
            ]
        );
        assert_eq!(
            history.segments(&rows[2]),
            [
                Segment::Through { lane: 0 },
                Segment::Incoming { lane: 1 },
                Segment::Parent { from: 1, to: 1 }
            ]
        );
        assert_eq!(
            history.segments(&rows[3]),
            [
                Segment::Incoming { lane: 0 },
                Segment::Join {
                    junction: 0,
                    branch: 1
                }
            ]
        );
    }

    #[test]
    fn join_waits_for_a_shared_merge_and_keeps_the_through_lanes_visible() {
        let history = History::layout(vec![
            commit(9, &[8, 7, 6]),
            commit(8, &[4]),
            commit(7, &[4]),
            commit(6, &[4]),
            commit(5, &[]),
            commit(4, &[3, 2]),
            commit(3, &[1]),
            commit(2, &[1]),
            commit(1, &[]),
        ])
        .unwrap();
        let visible = history.rows_in(4..6);
        assert_eq!(
            history.segments(&visible[0]),
            [
                Segment::Through { lane: 0 },
                Segment::Through { lane: 1 },
                Segment::Through { lane: 2 }
            ]
        );
        assert_eq!(
            history.segments(&visible[1]),
            [
                Segment::Incoming { lane: 0 },
                Segment::Join {
                    junction: 0,
                    branch: 1
                },
                Segment::Join {
                    junction: 0,
                    branch: 2
                },
                Segment::Parent { from: 0, to: 0 },
                Segment::Parent { from: 0, to: 1 },
            ]
        );
    }

    #[test]
    fn a_join_in_a_lower_numbered_lane_does_not_move_the_ancestor() {
        let history = History::layout(vec![
            commit(6, &[5, 3]),
            commit(5, &[]),
            commit(4, &[3]),
            commit(3, &[]),
        ])
        .unwrap();
        let row = &history.rows_in(3..4)[0];
        assert_eq!(row.lane, 1);
        assert_eq!(
            history.segments(row),
            [
                Segment::Join {
                    junction: 1,
                    branch: 0
                },
                Segment::Incoming { lane: 1 }
            ]
        );
    }

    #[test]
    fn missing_parent_ends_inside_its_row_and_releases_the_lane() {
        let history = History::layout(vec![commit(2, &[1, 99]), commit(1, &[])]).unwrap();
        let rows = history.rows_in(0..2);
        assert_eq!(
            history.segments(&rows[0]),
            [
                Segment::Parent { from: 0, to: 0 },
                Segment::Boundary { from: 0, to: 1 }
            ]
        );
        assert_eq!(history.segments(&rows[1]), [Segment::Incoming { lane: 0 }]);
    }

    #[test]
    fn rejects_duplicate_ids_and_non_topological_input() {
        assert_eq!(
            History::layout(vec![commit(1, &[]), commit(1, &[])]).unwrap_err(),
            LayoutError::DuplicateCommit(1)
        );
        assert_eq!(
            History::layout(vec![commit(1, &[]), commit(2, &[1])]).unwrap_err(),
            LayoutError::ParentOutOfOrder {
                commit: 2,
                parent: 1
            }
        );
        assert_eq!(
            History::layout(vec![commit(2, &[1, 1]), commit(1, &[])]).unwrap_err(),
            LayoutError::DuplicateParent {
                commit: 2,
                parent: 1
            }
        );
    }

    #[test]
    fn viewport_preserves_a_lane_with_both_endpoints_offscreen() {
        let history = History::layout(synthetic_commits(COMMIT_COUNT)).unwrap();
        let visible = history.rows_in(5..12);
        assert_eq!(visible.len(), 7);
        assert!(visible.iter().all(|row| {
            history
                .segments(row)
                .contains(&Segment::Through { lane: 1 })
        }));
        assert_eq!(
            history.rows_in(COMMIT_COUNT - 2..COMMIT_COUNT + 10).len(),
            2
        );
        assert!(
            history
                .rows_in(COMMIT_COUNT + 1..COMMIT_COUNT + 10)
                .is_empty()
        );
        assert_eq!(history.len(), COMMIT_COUNT);
    }
}
