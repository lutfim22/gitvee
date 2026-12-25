use std::ops::Range;

#[derive(Clone)]
pub(crate) struct Conflict {
    pub sides: [Option<String>; 3],
    pub labels: [String; 2],
    pub original: String,
    pub unsupported: Option<&'static str>,
}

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
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        if let Some((symbol, width)) = marker(line) {
            if symbol == b'<' {
                start = Some((offset, end, width));
                left_end = None;
                right = None;
            } else if let Some((begin, left, opening_width)) = start
                && width == opening_width
            {
                match symbol {
                    b'|' if right.is_none() => left_end = Some(offset),
                    b'=' if right.is_none() => {
                        left_end = left_end.or(Some(offset));
                        right = Some(end);
                    }
                    b'>' => {
                        if let (Some(left_end), Some(right_start)) = (left_end, right) {
                            result.push(Block {
                                range: begin..end,
                                left: left..left_end,
                                right: right_start..offset,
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let merged = choose(input, &parsed[0], Choice::Both);
        assert!(merged.starts_with("manual\r\nleft\r\nright\r\nbetween"));
        assert_eq!(blocks(&merged).len(), 1);
        assert!(contains_markers(&merged));
    }
}
