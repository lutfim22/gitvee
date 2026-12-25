use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Context,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiffLine {
    pub(crate) old: Option<usize>,
    pub(crate) new: Option<usize>,
    pub(crate) change: Change,
    pub(crate) text: Cow<'static, str>,
}

const BLOCK: [(Change, &str); 10] = [
    (Change::Context, "    [[viewport]]"),
    (Change::Context, "    mode = \"history\""),
    (Change::Context, "    line_numbers = true"),
    (Change::Removed, "    buffer_rows = 256"),
    (Change::Added, "    buffer_rows = 32"),
    (Change::Context, "    max_rows = 100000"),
    (Change::Context, "    show_gutter = true"),
    (Change::Context, "    show_context = true"),
    (Change::Context, "    wrap = false"),
    (Change::Context, ""),
];

const ADDED_SLOT: usize = 4;
const BLOCK_COUNT: usize = 10_000;
const SOURCE_LINES_PER_BLOCK: usize = BLOCK.len() - 1;
pub(crate) const DIFF_LINE_COUNT: usize = BLOCK_COUNT * BLOCK.len();

pub(crate) fn synthetic_line(index: usize) -> DiffLine {
    debug_assert!(index < DIFF_LINE_COUNT);
    let slot = index % BLOCK.len();
    let line = index / BLOCK.len() * SOURCE_LINES_PER_BLOCK + slot + 1;
    let (change, text) = BLOCK[slot];
    let (old, new) = match change {
        Change::Context => {
            let number = line - usize::from(slot > ADDED_SLOT);
            (Some(number), Some(number))
        }
        Change::Removed => (Some(line), None),
        Change::Added => (None, Some(line - 1)),
    };

    DiffLine {
        old,
        new,
        change,
        text: text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_numbers_advance_only_on_the_sides_where_each_line_exists() {
        let removed = synthetic_line(3);
        assert_eq!(
            (removed.change, removed.old, removed.new),
            (Change::Removed, Some(4), None)
        );
        let added = synthetic_line(4);
        assert_eq!(
            (added.change, added.old, added.new),
            (Change::Added, None, Some(4))
        );
        assert_eq!(synthetic_line(5).new, Some(5));
        assert_eq!(synthetic_line(10).old, Some(10));
        let last = synthetic_line(DIFF_LINE_COUNT - 1);
        assert_eq!((last.old, last.new), (Some(90_000), Some(90_000)));
    }
}

pub(crate) mod conflict;
pub(crate) mod patch;
