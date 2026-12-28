use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::domain::graph_refs::{BRANCH_COLOR_COUNT, STASH_COLOR};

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
    pub(crate) is_stash: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Segment {
    Through { lane: usize },
    Incoming { lane: usize },
    Parent { from: usize, to: usize },
    Join { junction: usize, branch: usize },
    Boundary { from: usize, to: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Trace {
    pub(crate) accent: u8,
    pub(crate) dashed: bool,
}

impl Trace {
    fn branch(accent: u8) -> Self {
        Self {
            accent,
            dashed: false,
        }
    }
}

#[derive(Clone, Copy)]
struct PendingLane {
    commit: usize,
    primary: bool,
    trace: Trace,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) commit: Commit,
    pub(crate) lane: usize,
    pub(crate) accent: u8,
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
    traces: Vec<Trace>,
    lane_count: usize,
    commit_count: usize,
    checkout_row: Option<usize>,
}

impl History {
    /// Accepts a page in child-before-parent order.
    /// A parent absent from the page ends at a visible boundary.
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub(crate) fn layout(commits: Vec<Commit>) -> Result<Self, LayoutError> {
        Self::layout_with_refs(commits, None, &HashMap::new())
    }

    pub(crate) fn layout_with_refs(
        commits: Vec<Commit>,
        checkout: Option<usize>,
        colors: &HashMap<usize, u8>,
    ) -> Result<Self, LayoutError> {
        let commits = place_stashes(commits);
        let commit_count = commits.iter().filter(|commit| !commit.is_stash).count();
        let mut positions = HashMap::with_capacity(commits.len());
        for (row, commit) in commits.iter().enumerate() {
            if positions.insert(commit.id, row).is_some() {
                return Err(LayoutError::DuplicateCommit(commit.id));
            }
        }

        let mut rows = Vec::with_capacity(commits.len());
        let checkout_row = checkout.and_then(|id| positions.get(&id).copied());
        let mut segments = Vec::with_capacity(commits.len());
        let mut traces = Vec::with_capacity(commits.len());
        let mut lanes = Vec::new();
        let mut lane_count = 0;

        const MAX_SEGMENTS: usize = 2_000_000;
        for (row_index, commit) in commits.into_iter().enumerate() {
            if segments.len() + lanes.len() + commit.parents.len() + 1 > MAX_SEGMENTS {
                return Err(LayoutError::SegmentLimit);
            }
            let incoming = find_lane(&lanes, commit.id);
            let lane = incoming.unwrap_or_else(|| open_lane(&lanes));
            let accent = if commit.is_stash {
                STASH_COLOR
            } else {
                colors
                    .get(&commit.id)
                    .copied()
                    .or_else(|| {
                        incoming
                            .and_then(|index| {
                                lanes[index].map(|pending: PendingLane| pending.trace.accent)
                            })
                            .filter(|&accent| accent != STASH_COLOR)
                    })
                    .unwrap_or_else(|| fallback_color(lane))
            };
            let trace = Trace {
                accent,
                dashed: commit.is_stash,
            };
            let start = segments.len();
            let mut add = |segment, trace| {
                segments.push(segment);
                traces.push(trace);
            };

            for (index, target) in lanes.iter_mut().enumerate() {
                let Some(pending) = *target else { continue };
                if pending.commit == commit.id {
                    add(
                        if pending.primary {
                            Segment::Incoming { lane: index }
                        } else {
                            Segment::Join {
                                junction: lane,
                                branch: index,
                            }
                        },
                        pending.trace,
                    );
                    *target = None;
                } else {
                    add(Segment::Through { lane: index }, pending.trace);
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
                let (to, parent_trace) = if parent_index == 0 {
                    // Keep each line distinct until the junction. The main
                    // first-parent path owns shared history even when another
                    // branch reached the pending ancestor first.
                    let primary = if let Some(previous) = existing.filter(|_| trace.accent == 0) {
                        let pending = lanes[previous].as_mut().expect("a pending lane");
                        let promote = pending.trace.accent != 0;
                        if promote {
                            pending.primary = false;
                        }
                        promote
                    } else {
                        existing.is_none()
                    };
                    reserve_lane(&mut lanes, lane, parent, primary, trace);
                    (lane, trace)
                } else if let Some(to) = existing {
                    (to, lanes[to].expect("a pending lane").trace)
                } else {
                    let to = open_lane(&lanes);
                    let parent_trace = Trace::branch(
                        colors
                            .get(&parent)
                            .copied()
                            .unwrap_or_else(|| fallback_color(to)),
                    );
                    reserve_lane(&mut lanes, to, parent, true, parent_trace);
                    (to, parent_trace)
                };
                add(Segment::Parent { from: lane, to }, parent_trace);
            }

            if missing {
                let to = open_lane(&lanes);
                add(
                    Segment::Boundary { from: lane, to },
                    Trace {
                        dashed: true,
                        ..trace
                    },
                );
                lane_count = lane_count.max(to + 1);
            }
            lane_count = lane_count.max(lanes.len()).max(lane + 1);
            rows.push(Row {
                commit,
                lane,
                accent,
                segments: start..segments.len(),
            });
        }

        Ok(Self {
            rows,
            segments,
            traces,
            lane_count,
            commit_count,
            checkout_row,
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

    pub(crate) fn commit_count(&self) -> usize {
        self.commit_count
    }

    pub(crate) fn checkout_row(&self) -> Option<usize> {
        self.checkout_row
    }

    pub(crate) fn styled_segments(&self, row: &Row) -> impl Iterator<Item = (Segment, Trace)> + '_ {
        self.segments[row.segments.clone()]
            .iter()
            .copied()
            .zip(self.traces[row.segments.clone()].iter().copied())
    }

    #[cfg(test)]
    pub(crate) fn segments(&self, row: &Row) -> &[Segment] {
        &self.segments[row.segments.clone()]
    }
}

fn place_stashes(commits: Vec<Commit>) -> Vec<Commit> {
    if !commits.iter().any(|commit| commit.is_stash) {
        return commits;
    }
    let (stashes, history): (Vec<_>, Vec<_>) =
        commits.into_iter().partition(|commit| commit.is_stash);
    let mut displayed: HashSet<_> = history.iter().map(|commit| commit.id).collect();
    let mut by_base = HashMap::<_, Vec<_>>::new();
    for stash in stashes {
        if let Some(&base) = stash.parents.first()
            && displayed.insert(stash.id)
        {
            by_base.entry(base).or_default().push(stash);
        }
    }
    let mut rows = Vec::with_capacity(displayed.len());
    for commit in history {
        if let Some(stashes) = by_base.remove(&commit.id) {
            rows.extend(stashes);
        }
        rows.push(commit);
    }
    rows
}

fn fallback_color(lane: usize) -> u8 {
    1 + (lane % usize::from(BRANCH_COLOR_COUNT - 1)) as u8
}

fn find_lane(lanes: &[Option<PendingLane>], commit: usize) -> Option<usize> {
    lanes
        .iter()
        .position(|target| target.is_some_and(|lane| lane.commit == commit && lane.primary))
}

fn reserve_lane(
    lanes: &mut Vec<Option<PendingLane>>,
    lane: usize,
    commit: usize,
    primary: bool,
    trace: Trace,
) {
    let pending = Some(PendingLane {
        commit,
        primary,
        trace,
    });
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
            is_stash: false,
        }
    }

    #[test]
    fn reused_lanes_keep_the_named_trace_and_stash_join_distinct() {
        let mut stash = commit(5, &[2]);
        stash.is_stash = true;
        let graph = History::layout_with_refs(
            vec![
                commit(4, &[2]),
                commit(3, &[]),
                commit(2, &[1]),
                commit(1, &[]),
                stash,
            ],
            Some(3),
            &HashMap::from([(4, 4), (3, 0)]),
        )
        .unwrap();
        let rows = graph.rows_in(0..graph.len());
        assert_eq!(
            rows.iter().map(|row| row.commit.id).collect::<Vec<_>>(),
            [4, 3, 5, 2, 1]
        );
        assert_eq!(graph.checkout_row(), Some(1));
        assert_eq!(rows[1].accent, 0);
        assert_eq!(rows[3].accent, 4);
        assert!(
            graph
                .styled_segments(&rows[2])
                .any(|(_, trace)| trace.dashed)
        );
        assert!(graph.styled_segments(&rows[3]).any(|(segment, trace)| {
            matches!(segment, Segment::Join { .. }) && trace.accent == STASH_COLOR && trace.dashed
        }));
    }

    #[test]
    fn main_keeps_its_first_parent_trace_when_a_side_branch_arrives_first() {
        let graph = History::layout_with_refs(
            vec![
                commit(4, &[2]),
                commit(3, &[2]),
                commit(2, &[1]),
                commit(1, &[]),
            ],
            Some(3),
            &HashMap::from([(4, 4), (3, 0)]),
        )
        .unwrap();
        let rows = graph.rows_in(0..graph.len());
        assert_eq!(rows[2].lane, rows[1].lane);
        assert_eq!([rows[2].accent, rows[3].accent], [0, 0]);
        assert!(graph.styled_segments(&rows[2]).any(|(segment, trace)| {
            matches!(segment, Segment::Join { .. }) && trace.accent == 4
        }));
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
