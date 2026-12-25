use std::{collections::HashMap, ops::Range};

#[derive(Clone)]
pub(crate) struct Conflict {
    pub sides: [Option<String>; 3],
    pub labels: [String; 2],
    pub original: String,
    pub unsupported: Option<&'static str>,
}

#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) enum Choice {
    Left,
    Right,
    Both,
}

pub(crate) struct Block {
    pub range: Range<usize>,
    pub left: Range<usize>,
    pub right: Range<usize>,
    base: Option<Range<usize>>,
}

fn marker(line: &str) -> Option<(u8, usize)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let symbol = *line.as_bytes().first()?;
    if !matches!(symbol, b'<' | b'>' | b'|' | b'=') {
        return None;
    }
    let width = line.bytes().take_while(|&byte| byte == symbol).count();
    let tail = &line[width..];
    (tail.is_empty() || (symbol != b'=' && tail.starts_with(' '))).then_some((symbol, width))
}

pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let mut result = Vec::new();
    let mut offset = 0;
    let mut start = None;
    let mut left_end = None;
    let mut right = None;
    let mut base = None;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        if let Some((symbol, width)) = marker(line) {
            if symbol == b'<' {
                start = Some((offset, end, width));
                left_end = None;
                right = None;
                base = None;
            } else if let Some((begin, left, opening_width)) = start
                && width == opening_width
            {
                match symbol {
                    b'|' if right.is_none() => {
                        left_end = Some(offset);
                        base = Some(end..end);
                    }
                    b'=' if right.is_none() => {
                        left_end = left_end.or(Some(offset));
                        right = Some(end);
                        if let Some(base) = &mut base {
                            base.end = offset;
                        }
                    }
                    b'>' => {
                        if let (Some(left_end), Some(right_start)) = (left_end, right) {
                            result.push(Block {
                                range: begin..end,
                                left: left..left_end,
                                right: right_start..offset,
                                base: base.clone(),
                            });
                        }
                        start = None;
                    }
                    _ => {}
                }
            }
        }
        offset = end;
    }
    result
}

#[cfg(test)]
pub(crate) fn choose(text: &str, block: &Block, choice: Choice) -> String {
    let mut result = String::new();
    result.push_str(&text[..block.range.start]);
    if matches!(choice, Choice::Left | Choice::Both) {
        result.push_str(&text[block.left.clone()]);
    }
    if matches!(choice, Choice::Right | Choice::Both) {
        result.push_str(&text[block.right.clone()]);
    }
    result.push_str(&text[block.range.end..]);
    result
}

pub(crate) fn contains_markers(text: &str) -> bool {
    text.lines()
        .any(|line| marker(line).is_some_and(|(_, width)| width >= 7))
        || !blocks(text).is_empty()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub output: Range<usize>,
    pub source_rows: [Option<Range<usize>>; 2],
    alternatives: [String; 2],
    initial: String,
    pub choices: [bool; 2],
    pub manual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    pub text: String,
    pub regions: Vec<Region>,
}

fn source_rows(
    source: &str,
    original: &str,
    blocks: &[Block],
    side: usize,
    line_counts: &HashMap<&str, usize>,
) -> Vec<Option<Range<usize>>> {
    let lines: Vec<_> = source.lines().collect();
    let mut positions = HashMap::<_, Vec<_>>::new();
    for (row, &line) in lines.iter().enumerate() {
        positions.entry(line).or_default().push(row);
    }

    // Only unmarked lines that occur once in both versions can anchor a block.
    // Discard anchors that moved relative to one another during the merge.
    let mut anchors = Vec::new();
    let mut byte = 0;
    let mut remaining = blocks.iter().peekable();
    for raw in original.split_inclusive('\n') {
        if remaining
            .peek()
            .is_some_and(|block| block.range.end <= byte)
        {
            remaining.next();
        }
        let line = raw.lines().next().unwrap_or_default();
        if remaining
            .peek()
            .is_none_or(|block| byte < block.range.start)
            && line_counts.get(line) == Some(&1)
            && let Some([row]) = positions.get(line).map(Vec::as_slice)
        {
            anchors.push((byte, *row));
        }
        byte += raw.len();
    }
    let mut next = lines.len();
    let mut ordered = vec![true; anchors.len()];
    for ((_, row), valid) in anchors.iter().zip(&mut ordered).rev() {
        *valid = *row < next;
        next = next.min(*row);
    }
    let mut previous = 0;
    let anchors: Vec<_> = anchors
        .into_iter()
        .zip(ordered)
        .filter_map(|((byte, row), valid)| {
            let in_order = row >= previous && valid;
            previous = previous.max(row + 1);
            in_order.then_some((byte, row))
        })
        .collect();

    let mut rows: Vec<_> = blocks
        .iter()
        .map(|block| {
            let next = anchors.partition_point(|(byte, _)| *byte < block.range.start);
            let start = if next == 0 {
                0
            } else {
                anchors[next - 1].1 + 1
            };
            let end = anchors.get(next).map_or(lines.len(), |(_, row)| *row);
            let alternative = [&block.left, &block.right][side];
            let alternative: Vec<_> = original[alternative.clone()].lines().collect();
            if alternative.is_empty() {
                return (start == end).then_some(start..start);
            }

            // Start with the rarest line so repeated indentation or braces
            // do not make us compare the entire block at every source line.
            let (pivot, candidates) = alternative
                .iter()
                .enumerate()
                .map(|(i, line)| (i, positions.get(line).map_or(&[][..], Vec::as_slice)))
                .min_by_key(|(_, matches)| matches.len())?;
            let last = end.checked_sub(alternative.len())?;
            if start > last {
                return None;
            }
            let from = candidates.partition_point(|&row| row < start + pivot);
            let to = candidates.partition_point(|&row| row <= last + pivot);
            let mut matches = candidates[from..to]
                .iter()
                .map(|row| row - pivot..row - pivot + alternative.len())
                .filter(|range| lines[range.clone()] == alternative);
            let unique = matches.next()?;
            matches.next().is_none().then_some(unique)
        })
        .collect();

    // Two blocks must not claim the same source lines or appear out of order.
    let mut previous_end = 0;
    let mut next_start = lines.len();
    let mut ordered = vec![true; rows.len()];
    for (range, valid) in rows.iter().zip(&mut ordered).rev() {
        if let Some(range) = range {
            *valid = range.end <= next_start;
            next_start = next_start.min(range.start);
        }
    }
    for (range, valid) in rows.iter_mut().zip(ordered) {
        if let Some(found) = range {
            let in_order = found.start >= previous_end && valid;
            previous_end = previous_end.max(found.end);
            if !in_order {
                *range = None;
            }
        }
    }
    rows
}

impl Draft {
    pub fn from_conflict(conflict: &Conflict) -> Self {
        let original = &conflict.original;
        let mut draft = Self {
            text: String::new(),
            regions: Vec::new(),
        };
        let blocks = blocks(original);
        if blocks.is_empty() {
            draft.text.clone_from(original);
            return draft;
        }
        let mut previous = 0;
        let mut line_counts = HashMap::new();
        for line in original.lines() {
            *line_counts.entry(line).or_default() += 1;
        }
        let [left_rows, right_rows] = [0, 1].map(|side| {
            conflict.sides[side + 1].as_deref().map_or_else(
                || vec![None; blocks.len()],
                |source| source_rows(source, original, &blocks, side, &line_counts),
            )
        });
        for ((block, left), right) in blocks.into_iter().zip(left_rows).zip(right_rows) {
            draft.text.push_str(&original[previous..block.range.start]);
            let start = draft.text.len();
            let alternatives = [
                original[block.left].to_owned(),
                original[block.right].to_owned(),
            ];
            let source_rows = [left, right];
            let verified = source_rows.iter().all(Option::is_some);
            let initial = if verified {
                block
                    .base
                    .map_or_else(|| alternatives[0].clone(), |base| original[base].to_owned())
            } else {
                original[block.range.clone()].to_owned()
            };
            draft.text.push_str(&initial);
            draft.regions.push(Region {
                output: start..draft.text.len(),
                source_rows,
                alternatives,
                initial,
                choices: [false; 2],
                manual: false,
            });
            previous = block.range.end;
        }
        draft.text.push_str(&original[previous..]);
        draft
    }

    pub fn unresolved(&self) -> usize {
        self.regions
            .iter()
            .filter(|region| !region.manual && region.choices == [false; 2])
            .count()
    }

    pub fn toggle(&mut self, index: usize, side: usize) {
        let Some(region) = self.regions.get_mut(index) else {
            return;
        };
        if region.manual || region.source_rows.iter().any(Option::is_none) {
            return;
        }
        region.choices[side] = !region.choices[side];
        let replacement = match region.choices {
            [true, true] => region.alternatives.concat(),
            [true, false] => region.alternatives[0].clone(),
            [false, true] => region.alternatives[1].clone(),
            [false, false] => region.initial.clone(),
        };
        let prior = region.output.clone();
        let shift = replacement.len() as isize - prior.len() as isize;
        self.text.replace_range(prior.clone(), &replacement);
        region.output.end = prior.start + replacement.len();
        for later in &mut self.regions[index + 1..] {
            later.output.start = later.output.start.saturating_add_signed(shift);
            later.output.end = later.output.end.saturating_add_signed(shift);
        }
    }

    pub fn edit(&mut self, next: String, active: usize) {
        if self.text == next {
            return;
        }
        let mut prefix = self
            .text
            .bytes()
            .zip(next.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        while !self.text.is_char_boundary(prefix) || !next.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let mut suffix = self.text[prefix..]
            .bytes()
            .rev()
            .zip(next[prefix..].bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        while !self.text.is_char_boundary(self.text.len() - suffix)
            || !next.is_char_boundary(next.len() - suffix)
        {
            suffix -= 1;
        }
        let old_end = self.text.len() - suffix;
        let new_end = next.len() - suffix;
        let shift = new_end as isize - old_end as isize;
        for (index, region) in self.regions.iter_mut().enumerate() {
            let touches_insertion =
                prefix == old_end && index == active && region.output.contains(&prefix);
            if region.output.end <= prefix && !touches_insertion {
                continue;
            }
            if region.output.start >= old_end && !touches_insertion {
                region.output.start = region.output.start.saturating_add_signed(shift);
                region.output.end = region.output.end.saturating_add_signed(shift);
            } else {
                region.manual = true;
                region.output = region.output.start.min(prefix)..if region.output.end <= old_end {
                    new_end
                } else {
                    region.output.end.saturating_add_signed(shift)
                };
            }
        }
        self.text = next;
    }
}

pub(crate) fn line_at(text: &str, byte: usize) -> usize {
    text.as_bytes()[..byte.min(text.len())]
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_repeated_context_to_the_conflict_and_keeps_unequal_source_rows() {
        let conflict = Conflict {
            original: "fn first() {\n    value = 1;\n}\nfn second() {\n<<<<<<< HEAD\n    value = 1;\n=======\n    value = 2;\n    audit();\n>>>>>>> topic\n}\n".into(),
            sides: [
                None,
                Some("fn first() {\r\n    value = 1;\r\n}\r\nfn second() {\r\n    value = 1;\r\n}\r\n".into()),
                Some("fn first() {\n    value = 1;\n}\n// Right-only context before the conflict\nfn second() {\n    value = 2;\n    audit();\n}\n".into()),
            ],
            labels: Default::default(),
            unsupported: None,
        };
        let mut draft = Draft::from_conflict(&conflict);
        assert_eq!(draft.regions[0].source_rows, [Some(4..5), Some(5..7)]);
        draft.toggle(0, 1);
        assert_eq!(
            draft.text,
            "fn first() {\n    value = 1;\n}\nfn second() {\n    value = 2;\n    audit();\n}\n"
        );
    }

    #[test]
    fn preserves_the_marked_block_when_sources_cannot_be_aligned_uniquely() {
        let conflict = Conflict {
            original: "<<<<<<< HEAD\nsame\n=======\nother\n>>>>>>> topic\n".into(),
            sides: [None, Some("same\nsame\n".into()), Some("other\n".into())],
            labels: Default::default(),
            unsupported: None,
        };
        let mut draft = Draft::from_conflict(&conflict);
        assert_eq!(draft.regions[0].source_rows, [None, Some(0..1)]);
        draft.toggle(0, 1);
        assert_eq!(draft.text, conflict.original);
        assert_eq!(draft.unresolved(), 1);
    }

    #[test]
    fn aligns_an_empty_alternative_at_the_gap_between_context_lines() {
        let conflict = Conflict {
            original: "start\n<<<<<<< HEAD\n=======\ninserted\n>>>>>>> topic\nend\n".into(),
            sides: [
                None,
                Some("start\nend\n".into()),
                Some("start\ninserted\nend\n".into()),
            ],
            labels: Default::default(),
            unsupported: None,
        };
        let mut draft = Draft::from_conflict(&conflict);
        assert_eq!(draft.regions[0].source_rows, [Some(1..1), Some(1..2)]);
        draft.toggle(0, 0);
        assert_eq!(draft.text, "start\nend\n");
        assert_eq!(draft.unresolved(), 0);
    }

    #[test]
    fn reversible_choices_preserve_manual_context_and_other_regions() {
        let c=Conflict{original:"header\n<<<<<<< HEAD\nfirst\n=======\none\n>>>>>>> topic\ncontext\n<<<<<<< HEAD\nsecond\n=======\ntwo\n>>>>>>> topic\n".into(),
            sides:[None,Some("header\nfirst\ncontext\nsecond\n".into()),Some("header\none\ncontext\ntwo\n".into())],labels:[String::new(),String::new()],unsupported:None};
        let mut draft = Draft::from_conflict(&c);
        assert_eq!(draft.unresolved(), 2);
        assert!(!contains_markers(&draft.text));
        draft.toggle(0, 1);
        draft.toggle(0, 0);
        assert!(draft.text.contains("first\none\n"));
        let previous = draft.text.clone();
        draft.edit(previous.replace("header", "manual header"), 0);
        draft.toggle(0, 1);
        assert!(draft.text.starts_with("manual header\nfirst\ncontext"));
        draft.toggle(1, 1);
        assert_eq!(draft.unresolved(), 0);
        let previous = draft.text.clone();
        draft.edit(previous.replace("two", "my resolution"), 1);
        assert!(draft.regions[1].manual);
        draft.toggle(1, 0);
        assert!(draft.text.ends_with("my resolution\n"));
    }

    #[test]
    fn detects_custom_git_marker_width_in_saved_results() {
        let input = "<<<<<<<<<<< HEAD\nleft\n===========\nright\n>>>>>>>>>>> topic\n";
        assert!(contains_markers(input));
        assert_eq!(blocks(input).len(), 1);
        let short = "<<< HEAD\nleft\n===\nright\n>>> topic\n";
        assert!(contains_markers(short));
        assert_eq!(blocks(short).len(), 1);
    }

    #[test]
    fn chooses_a_diff3_block_without_touching_another_block_or_manual_edits() {
        let input = "manual\r\n<<<<<<< main\r\nleft\r\n||||||| base\r\nancestor\r\n=======\r\nright\r\n>>>>>>> topic\r\nbetween\r\n<<<<<<< main\r\nA\r\n=======\r\nB\r\n>>>>>>> topic\r\n";
        let parsed = blocks(input);
        assert_eq!(parsed.len(), 2);
        assert!(choose(input, &parsed[0], Choice::Left).contains("left\r\nbetween"));
        let merged = choose(input, &parsed[0], Choice::Both);
        assert!(merged.starts_with("manual\r\nleft\r\nright\r\nbetween"));
        assert_eq!(blocks(&merged).len(), 1);
        assert!(contains_markers(&merged));
    }
}
