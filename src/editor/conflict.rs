use std::ops::Range;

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

impl Draft {
    pub fn from_conflict(conflict: &Conflict) -> Self {
        let original = &conflict.original;
        let mut draft = Self {
            text: String::new(),
            regions: Vec::new(),
        };
        let mut previous = 0;
        let source = [1, 2].map(|index| {
            conflict.sides[index]
                .as_deref()
                .unwrap_or_default()
                .replace("\r\n", "\n")
        });
        let mut search = [0; 2];
        for block in blocks(original) {
            draft.text.push_str(&original[previous..block.range.start]);
            let start = draft.text.len();
            let alternatives = [
                original[block.left].to_owned(),
                original[block.right].to_owned(),
            ];
            let mut source_rows = [None, None];
            for (index, alternative) in alternatives.iter().enumerate() {
                let normalized = alternative.replace("\r\n", "\n");
                if normalized.is_empty() {
                    let position = line_at(&source[index], search[index]);
                    source_rows[index] = Some(position..position);
                } else if let Some(offset) = source[index][search[index]..]
                    .match_indices(&normalized)
                    .map(|(offset, _)| search[index] + offset)
                    .find(|&offset| offset == 0 || source[index].as_bytes()[offset - 1] == b'\n')
                {
                    let row = line_at(&source[index], offset);
                    let end = offset + normalized.len();
                    search[index] = end;
                    source_rows[index] = Some(row..row + normalized.lines().count());
                }
            }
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
