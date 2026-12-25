use std::rc::Rc;

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div,
    prelude::*, px, rgb, uniform_list,
};

use crate::editor::{
    Change, DiffLine,
    patch::{Pair, Selection, hunks, side_by_side},
    synthetic_line,
};

use super::{
    MONOSPACE_FONT, group_digits,
    viewport_scroll::{RAIL_WIDTH, ViewportScroll},
};

const ROW_HEIGHT: f32 = 24.0;
const NUMBER_WIDTH: f32 = 62.0;
const MARKER_WIDTH: f32 = 26.0;

enum DiffContent {
    Message(&'static str),
    Fixture(usize),
    Lines(Rc<Vec<DiffLine>>),
}

impl DiffContent {
    fn len(&self) -> usize {
        match self {
            Self::Message(_) => 0,
            Self::Fixture(count) => *count,
            Self::Lines(lines) => lines.len(),
        }
    }
}

pub(super) struct PatchSelected(pub Selection);
impl EventEmitter<PatchSelected> for DiffView {}

pub(super) struct DiffView {
    title: String,
    comparison: String,
    content: Rc<DiffContent>,
    scroll: ViewportScroll,
    split: bool,
    pairs: Rc<Vec<Pair>>,
    changes: Vec<std::ops::Range<usize>>,
    hunk: usize,
    line: Option<usize>,
    staging: Option<&'static str>,
}

impl DiffView {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            title: String::new(),
            split: false,
            pairs: Rc::default(),
            changes: Vec::new(),
            hunk: 0,
            line: None,
            staging: None,
            comparison: String::new(),
            content: Rc::new(DiffContent::Message("Select a changed file.")),
            scroll: ViewportScroll::new(cx.focus_handle().tab_stop(true)),
        }
    }

    pub(super) fn set_comparison(&mut self, comparison: String) {
        self.comparison = comparison;
    }

    pub(super) fn show_fixture(&mut self, title: String, rows: usize, cx: &mut Context<Self>) {
        self.show(title, DiffContent::Fixture(rows), cx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn is_loading(&self) -> bool {
        matches!(*self.content, DiffContent::Message("Reading diff…"))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_message(
        &mut self,
        title: String,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.show(title, DiffContent::Message(message), cx);
    }

    pub(super) fn show_lines(
        &mut self,
        title: String,
        lines: Vec<DiffLine>,
        cx: &mut Context<Self>,
    ) {
        let content = if lines.is_empty() {
            DiffContent::Message(
                "No text changes to display. This can be a binary file or a metadata-only change.",
            )
        } else {
            DiffContent::Lines(Rc::new(lines))
        };
        self.show(title, content, cx);
    }

    pub(super) fn enable_staging(&mut self, label: &'static str, cx: &mut Context<Self>) {
        self.staging = Some(label);
        cx.notify();
    }

    fn jump(&mut self, next: bool, cx: &mut Context<Self>) {
        self.hunk = if next {
            (self.hunk + 1).min(self.changes.len() - 1)
        } else {
            self.hunk.saturating_sub(1)
        };
        self.scroll_to_hunk(cx);
    }

    fn scroll_to_hunk(&mut self, cx: &mut Context<Self>) {
        let row = self.changes[self.hunk].start;
        let visible = if self.split {
            self.pairs
                .iter()
                .position(|pair| pair.old == Some(row) || pair.new == Some(row))
                .unwrap_or(0)
        } else {
            row
        };
        self.scroll
            .list
            .scroll_to_item(visible, gpui::ScrollStrategy::Top);
        self.line = None;
        cx.notify();
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if self.split {
            "Unified"
        } else {
            "Side by side"
        };
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .mt_1()
            .child(
                super::control("diff-layout", label).on_click(cx.listener(|view, _, _, cx| {
                    view.split = !view.split;
                    view.scroll_to_hunk(cx);
                })),
            )
            .when(self.changes.len() > 1, |bar| {
                bar.child(
                    super::control("previous-hunk", "Previous hunk")
                        .on_click(cx.listener(|view, _, _, cx| view.jump(false, cx))),
                )
                .child(
                    super::control("next-hunk", "Next hunk")
                        .on_click(cx.listener(|view, _, _, cx| view.jump(true, cx))),
                )
            })
            .children(self.staging.map(|label| {
                let row = self.changes[self.hunk].start;
                super::control("patch-hunk", format!("{label} hunk")).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(PatchSelected(Selection::Hunk(row)))),
                )
            }))
            .children(self.line.zip(self.staging).map(|(row, label)| {
                super::control("patch-line", format!("{label} line")).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(PatchSelected(Selection::Line(row)))),
                )
            }))
    }

    fn show(&mut self, title: String, content: DiffContent, cx: &mut Context<Self>) {
        self.title = title;
        self.staging = None;
        self.line = None;
        self.hunk = 0;
        let (pairs, changes) = match &content {
            DiffContent::Lines(lines) => (side_by_side(lines), hunks(lines)),
            _ => (Vec::new(), Vec::new()),
        };
        self.pairs = Rc::new(pairs);
        self.changes = changes;
        self.content = Rc::new(content);
        self.scroll.reset();
        cx.notify();
    }
}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.scroll.focus.clone()
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content.clone();
        let split = self.split && !self.pairs.is_empty();
        let pairs = self.pairs.clone();
        let count = if split { pairs.len() } else { content.len() };
        let line_selected = self.line;
        let can_stage = self.staging.is_some();
        let syntax = syntax_path(&self.title);
        let view = cx.weak_entity();
        let message = if let DiffContent::Message(message) = *content {
            Some(message)
        } else {
            None
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .bg(rgb(0x18202a))
                    .border_b_1()
                    .border_color(rgb(0x293443))
                    .child(div().truncate().text_sm().child(self.title.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(0x9baec3))
                            .child(self.comparison.clone()),
                    )
                    .child(div().mt_1().text_sm().text_color(rgb(0x9baec3)).children(
                        (count > 0).then(|| format!("{} · {} rows",if split {"Side-by-side diff"}else{"Unified diff"}, group_digits(count))),
                    ))
                    .when(!self.changes.is_empty(),|header|header.child(self.controls(cx))),
            )
            .children(message.map(|text| div().p_4().text_sm().child(text)))
            .when(count > 0, |panel| {
                panel.child(
                    self.scroll
                        .viewport("diff-viewport", "Unified diff", ROW_HEIGHT)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .h_8()
                                .flex_shrink_0()
                                .pr(px(RAIL_WIDTH))
                                .border_b_1()
                                .border_color(rgb(0x293443))
                                .text_xs()
                                .text_color(rgb(0x9baec3))
                                .when(split,|header|header.child(div().flex_1().pl_3().child("Before")).child(div().flex_1().pl_3().child("After")))
                                .when(!split,|header|header.child(gutter("Old")).child(gutter("New")).child(div().pl(px(MARKER_WIDTH)).child("Content"))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .child(
                                    uniform_list("diff-lines", count, move |range, _, _| {
                                        range
                                            .map(|index| {
                                                let cell = |row, line:DiffLine, side| {
                                                    let changed=line.change!=Change::Context;
                                                    render_line(line, side, syntax)
                                                        .id(("diff-cell",row))
                                                        .when(can_stage && changed,|cell| {
                                                            let view=view.clone();
                                                            cell.cursor_pointer().when(line_selected==Some(row),|cell|cell.bg(rgb(0x2c4965)))
                                                                .on_click(move|_,_,cx|{let _=view.update(cx,|view,cx|{
                                                                    view.line=Some(row);
                                                                    if let Some(index)=view.changes.iter().position(|range|range.contains(&row)){view.hunk=index;}
                                                                    cx.notify();
                                                                });})
                                                        })
                                                };
                                                match &*content {
                                                    DiffContent::Fixture(_) => render_line(synthetic_line(index),None,syntax),
                                                    DiffContent::Lines(lines) if split => {
                                                        let pair=pairs[index];
                                                        div().w_full().h(px(ROW_HEIGHT)).flex().children([(true,pair.old),(false,pair.new)].into_iter().map(|(old,row)|{
                                                            div().flex_1().min_w_0().overflow_hidden().border_r_1().border_color(rgb(0x293443))
                                                                .children(row.map(|row|cell(row,lines[row].clone(),Some(old))))
                                                        }))
                                                    }
                                                    DiffContent::Lines(lines) => div().child(cell(index,lines[index].clone(),None)),
                                                    DiffContent::Message(_) => unreachable!("message has no rows"),
                                                }
                                            })
                                            .collect()
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .track_scroll(&self.scroll.list),
                                )
                                .child(self.scroll.rail(ROW_HEIGHT)),
                        ),
                )
            })
    }
}

fn gutter(text: impl IntoElement) -> Div {
    div()
        .w(px(NUMBER_WIDTH))
        .flex_shrink_0()
        .pr_3()
        .text_right()
        .text_color(rgb(0x9baec3))
        .child(text)
}

fn render_line(line: DiffLine, side: Option<bool>, syntax: bool) -> Div {
    let (marker, foreground, background) = match line.change {
        Change::Context => ("", 0xd4dfed, 0x11161d),
        Change::Removed => ("−", 0xffb6ba, 0x38232b),
        Change::Added => ("+", 0xb2edc9, 0x193128),
    };

    div()
        .h(px(ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .bg(rgb(background))
        .text_color(rgb(foreground))
        .font_family(MONOSPACE_FONT)
        .text_sm()
        .when(side != Some(false), |row| {
            row.child(gutter(
                line.old
                    .map(|number| number.to_string())
                    .unwrap_or_default(),
            ))
        })
        .when(side != Some(true), |row| {
            row.child(gutter(
                line.new
                    .map(|number| number.to_string())
                    .unwrap_or_default(),
            ))
        })
        .child(
            div()
                .w(px(MARKER_WIDTH))
                .flex_shrink_0()
                .border_l_1()
                .border_color(rgb(0x293443))
                .pl_2()
                .child(marker),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pr_3()
                .truncate()
                .when(syntax && line.text.len() < 250, |row| {
                    row.child(highlight(&line.text))
                })
                .when(!syntax || line.text.len() >= 250, |row| {
                    row.child(gpui::SharedString::from(line.text.into_owned()))
                }),
        )
}

pub(super) fn syntax_path(path: &str) -> bool {
    matches!(
        path.rsplit_once('.').map(|(_, ext)| ext),
        Some("rs" | "js" | "ts" | "py" | "toml" | "json" | "c" | "cpp")
    )
}

pub(super) fn highlight(text: &str) -> Div {
    let mut out = div()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .overflow_hidden();
    let mut rest = text;
    while !rest.is_empty() {
        let first = rest.chars().next().unwrap();
        let end;
        let color;
        if rest.starts_with("//") || rest.starts_with('#') {
            end = rest.len();
            color = Some(0x91ab9c);
        } else if first == '"' || first == '\'' {
            let mut escaped = false;
            end = rest
                .char_indices()
                .skip(1)
                .find_map(|(index, ch)| {
                    if escaped {
                        escaped = false;
                        return None;
                    }
                    if ch == '\\' {
                        escaped = true;
                        return None;
                    }
                    (ch == first).then_some(index + ch.len_utf8())
                })
                .unwrap_or(rest.len());
            color = Some(0xe8c48b);
        } else if first.is_alphanumeric() || first == '_' {
            end = rest
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .unwrap_or(rest.len());
            color = if matches!(
                &rest[..end],
                "fn" | "let"
                    | "const"
                    | "return"
                    | "pub"
                    | "struct"
                    | "enum"
                    | "impl"
                    | "use"
                    | "import"
                    | "def"
                    | "class"
                    | "if"
                    | "else"
                    | "true"
                    | "false"
                    | "null"
                    | "match"
                    | "async"
                    | "await"
            ) {
                Some(0xc9a7fa)
            } else if first.is_ascii_digit() {
                Some(0x91c8ff)
            } else {
                None
            };
        } else {
            end = first.len_utf8();
            color = None;
        }
        out = out.child(
            div()
                .flex_shrink_0()
                .when_some(color, |part, color| part.text_color(rgb(color)))
                .child(rest[..end].to_owned()),
        );
        rest = &rest[end..];
    }
    out
}
