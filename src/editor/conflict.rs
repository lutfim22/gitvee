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

pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let mut result = Vec::new();
    let mut offset = 0;
    let mut start = None;
    let mut left_end = None;
    let mut right = None;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        if line.starts_with("<<<<<<< ") {
            start = Some((offset, end));
            left_end = None;
            right = None;
        } else if start.is_some() && line.starts_with("||||||| ") {
            left_end = Some(offset);
        } else if start.is_some() && line.trim_end_matches(['\r', '\n']) == "=======" {
            left_end = left_end.or(Some(offset));
            right = Some(end);
        } else if line.starts_with(">>>>>>> ")
            && let (Some((begin, left)), Some(left_end), Some(right_start)) =
                (start.take(), left_end.take(), right.take())
        {
            result.push(Block {
                range: begin..end,
                left: left..left_end,
                right: right_start..offset,
            });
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
    text.lines().any(|line| {
        line.starts_with("<<<<<<< ")
            || line.starts_with(">>>>>>> ")
            || line.starts_with("||||||| ")
            || line == "======="
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
