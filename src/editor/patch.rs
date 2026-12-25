use std::ops::Range;

use super::{Change, DiffLine};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Hunk(usize),
    Line(usize),
}

pub(crate) fn hunks(lines: &[DiffLine]) -> Vec<Range<usize>> {
    let mut groups = Vec::new();
    let mut start = 0;
    let mut old = None;
    let mut new = None;
    for (index, line) in lines.iter().enumerate() {
        if discontinuous(old, line.old) || discontinuous(new, line.new) {
            groups.push(start..index);
            start = index;
            old = None;
            new = None;
        }
        old = line.old.or(old);
        new = line.new.or(new);
    }
    if start < lines.len() {
        groups.push(start..lines.len());
    }
    groups
}

fn discontinuous(last: Option<usize>, next: Option<usize>) -> bool {
    last.zip(next)
        .is_some_and(|(last, next)| last.checked_add(1) != Some(next))
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Pair {
    pub old: Option<usize>,
    pub new: Option<usize>,
}

pub(crate) fn side_by_side(lines: &[DiffLine]) -> Vec<Pair> {
    let mut pairs = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if lines[index].change == Change::Context {
            pairs.push(Pair {
                old: Some(index),
                new: Some(index),
            });
            index += 1;
            continue;
        }
        let start = index;
        while lines
            .get(index)
            .is_some_and(|row| row.change != Change::Context)
        {
            index += 1;
        }
        let mut old = (start..index).filter(|&row| lines[row].change == Change::Removed);
        let mut new = (start..index).filter(|&row| lines[row].change == Change::Added);
        loop {
            let pair = Pair {
                old: old.next(),
                new: new.next(),
            };
            if pair.old.is_none() && pair.new.is_none() {
                break;
            }
            pairs.push(pair);
        }
    }
    pairs
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod native {
    use super::Selection;

    #[derive(Clone)]
    pub(crate) struct Patch {
        pub raw: Vec<u8>,
        header: Vec<u8>,
        hunks: Vec<Hunk>,
    }

    #[derive(Clone)]
    struct Hunk {
        old: usize,
        new: usize,
        first_row: usize,
        body: Vec<Vec<u8>>,
    }

    impl Patch {
        pub fn parse(raw: Vec<u8>) -> Option<Self> {
            let mut header = Vec::new();
            let mut hunks = Vec::<Hunk>::new();
            let mut rows = 0;
            let mut file_headers = 0;
            for line in raw.split_inclusive(|&byte| byte == b'\n') {
                if line.starts_with(b"@@ ") {
                    let text = std::str::from_utf8(line).ok()?;
                    let mut fields = text.split_ascii_whitespace().skip(1);
                    let start = |field: &str, prefix| {
                        field.strip_prefix(prefix)?.split(',').next()?.parse().ok()
                    };
                    hunks.push(Hunk {
                        old: start(fields.next()?, '-')?,
                        new: start(fields.next()?, '+')?,
                        first_row: rows,
                        body: Vec::new(),
                    });
                } else if let Some(hunk) = hunks.last_mut() {
                    if !matches!(line.first(), Some(b' ' | b'+' | b'-')) {
                        // EOF markers need a file-level edit to preserve the exact final newline.
                        return None;
                    }
                    hunk.body.push(line.to_vec());
                    rows += 1;
                } else if line.starts_with(b"--- ") || line.starts_with(b"+++ ") {
                    if line.ends_with(b"/dev/null\n") {
                        return None;
                    }
                    file_headers += 1;
                    header.extend_from_slice(line);
                } else if line.starts_with(b"diff --git ") {
                    header.extend_from_slice(line);
                } else if !line.starts_with(b"index ") {
                    return None;
                }
            }
            if file_headers != 2 || hunks.is_empty() {
                return None;
            }
            Some(Self { raw, header, hunks })
        }

        pub fn select(&self, selection: Selection, reverse: bool) -> Option<Vec<u8>> {
            let hunk = self.hunks.iter().find(|hunk| match selection {
                Selection::Hunk(row) => row == hunk.first_row,
                Selection::Line(row) => {
                    (hunk.first_row..hunk.first_row + hunk.body.len()).contains(&row)
                }
            })?;
            let mut body = Vec::new();
            let mut old_count = 0;
            let mut new_count = 0;
            let mut edits = 0;
            for (offset, row) in hunk.body.iter().enumerate() {
                let code = if reverse {
                    match row[0] {
                        b'-' => b'+',
                        b'+' => b'-',
                        other => other,
                    }
                } else {
                    row[0]
                };
                let chosen = match selection {
                    Selection::Hunk(_) => true,
                    Selection::Line(row) => row == hunk.first_row + offset,
                };
                let marker = match (code, chosen) {
                    (b'+', false) => continue,
                    (b'-', false) => b' ',
                    _ => code,
                };
                edits += usize::from(marker != b' ');
                old_count += usize::from(marker != b'+');
                new_count += usize::from(marker != b'-');
                body.push(marker);
                body.extend_from_slice(&row[1..]);
            }
            if edits == 0 {
                return None;
            }
            let start = if reverse { hunk.new } else { hunk.old };
            let new_start = match (old_count, new_count) {
                (0, _) => start.checked_add(1)?,
                (_, 0) => start.checked_sub(1)?,
                _ => start,
            };
            let mut output = self.header.clone();
            output.extend_from_slice(
                format!("@@ -{start},{old_count} +{new_start},{new_count} @@\n").as_bytes(),
            );
            output.extend(body);
            Some(output)
        }
    }
}
