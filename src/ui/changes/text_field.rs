use gpui::{
    Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, IntoElement, Pixels,
    Point, Render, StyledText, TextLayout, UTF16Selection, Window, canvas, div, fill, point,
    prelude::*, px, rgb, size,
};
use std::ops::Range;

pub(in crate::ui) struct TextField {
    pub value: String,
    label: &'static str,
    focus: FocusHandle,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
    multiline: bool,
    highlighted_lines: Option<Range<usize>>,
    layout: Option<TextLayout>,
}

impl TextField {
    pub fn new(label: &'static str, value: String, cx: &mut Context<Self>) -> Self {
        let end = value.encode_utf16().count();
        Self {
            value,
            label,
            focus: cx.focus_handle().tab_stop(true),
            selection: end..end,
            marked: None,
            multiline: false,
            highlighted_lines: None,
            layout: None,
        }
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    pub fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        self.value = value;
        let end = self.value.encode_utf16().count();
        self.selection = end..end;
        self.marked = None;
        self.layout = None;
        cx.notify();
    }

    pub fn highlight_lines(&mut self, lines: Option<Range<usize>>, cx: &mut Context<Self>) {
        self.highlighted_lines = lines;
        cx.notify();
    }

    fn byte(&self, offset: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.value.char_indices() {
            if units + c.len_utf16() > offset {
                return i;
            }
            units += c.len_utf16();
        }
        self.value.len()
    }

    fn offset_at_point(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let byte = layout
            .index_for_position(position)
            .unwrap_or_else(|byte| byte);
        Some(utf16_at_byte(&self.value, byte))
    }

    fn insert(&mut self, range: Option<Range<usize>>, text: &str) -> Option<Range<usize>> {
        let target = range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        let start = self.byte(target.start);
        let end = self.byte(target.end).max(start);
        if self.value.len() - (end - start) + text.len()
            > if self.multiline { 256 * 1024 } else { 8192 }
            || text.contains('\0')
        {
            return None;
        }
        let offset = self.value[..start].encode_utf16().count();
        self.value.replace_range(start..end, text);
        let finish = offset + text.encode_utf16().count();
        self.selection = finish..finish;
        self.marked = None;
        self.layout = None;
        Some(offset..finish)
    }
}

fn utf16_at_byte(text: &str, byte: usize) -> usize {
    let mut byte = text.floor_char_boundary(byte.min(text.len()));
    if byte > 0 && text.as_bytes().get(byte - 1..byte + 1) == Some(b"\r\n") {
        byte -= 1;
    }
    text[..byte].encode_utf16().count()
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let from = self.byte(r.start);
        let to = self.byte(r.end).max(from);
        *actual = Some(
            self.value[..from].encode_utf16().count()..self.value[..to].encode_utf16().count(),
        );
        Some(self.value[from..to].into())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.selection.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = r;
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert(r, text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(span) = self.insert(r, text) {
            if let Some(sel) = selected {
                self.selection =
                    (span.start + sel.start).min(span.end)..(span.start + sel.end).min(span.end);
            }
            self.marked = Some(span);
            cx.notify();
        }
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let Some(layout) = &self.layout else {
            return Some(bounds);
        };
        let start = layout.position_for_index(self.byte(range.start))?;
        let width = layout
            .position_for_index(self.byte(range.end))
            .filter(|end| end.y == start.y)
            .map_or(px(1.), |end| (end.x - start.x).max(px(1.)));
        Some(Bounds::new(start, size(width, layout.line_height())))
    }
    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.offset_at_point(position)
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        let input = cx.entity();
        let focused = focus.is_focused(window);
        let at = self.byte(self.selection.end);
        let text = if !focused && self.value.is_empty() {
            self.label.into()
        } else if self.value.is_empty() {
            " ".into()
        } else {
            self.value.clone()
        };
        let text = StyledText::new(text);
        let layout = text.layout().clone();
        self.layout = Some(layout.clone());
        div()
            .id("operation-value")
            .role(gpui::Role::TextInput)
            .aria_label(self.label)
            .relative()
            .track_focus(&focus)
            .w_full()
            .min_h(px(44.))
            .p_2()
            .bg(rgb(0x10161d))
            .border_1()
            .border_color(rgb(if focused { 0x79b8ff } else { 0x354555 }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|field, event: &gpui::MouseDownEvent, window, cx| {
                    if let Some(offset) = field.offset_at_point(event.position) {
                        field.selection = offset..offset;
                        field.marked = None;
                        window.notify_text_selection_changed(&field.focus);
                    }
                    field.focus.focus(window, cx);
                    cx.notify();
                }),
            )
            .on_key_down(
                cx.listener(|field, event: &gpui::KeyDownEvent, window, cx| {
                    let k = &event.keystroke;
                    let at = field.byte(field.selection.end);
                    match k.key.as_str() {
                        "a" if k.modifiers.control || k.modifiers.platform => {
                            field.selection = 0..field.value.encode_utf16().count()
                        }
                        "enter" if field.multiline => {
                            let newline = if field.value.contains("\r\n") {
                                "\r\n"
                            } else {
                                "\n"
                            };
                            field.insert(None, newline);
                        }
                        "backspace" | "delete" => {
                            let mut range = field.selection.clone();
                            if range.is_empty() && k.key == "backspace" {
                                range.start = range.start.saturating_sub(
                                    field.value[..at]
                                        .chars()
                                        .next_back()
                                        .map_or(0, char::len_utf16),
                                );
                            } else if range.is_empty() {
                                range.end +=
                                    field.value[at..].chars().next().map_or(0, char::len_utf16);
                            }
                            field.insert(Some(range), "");
                        }
                        "left" | "right" | "home" | "end" => {
                            let n = match k.key.as_str() {
                                "left" => field.selection.start.saturating_sub(
                                    field.value[..field.byte(field.selection.start)]
                                        .chars()
                                        .next_back()
                                        .map_or(0, char::len_utf16),
                                ),
                                "right" => {
                                    field.selection.end
                                        + field.value[at..]
                                            .chars()
                                            .next()
                                            .map_or(0, char::len_utf16)
                                }
                                "home" => 0,
                                _ => field.value.encode_utf16().count(),
                            };
                            field.selection = n..n;
                        }
                        _ => return,
                    }
                    window.notify_text_input_changed(&field.focus);
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .children(self.highlighted_lines.as_ref().map(|lines| {
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(8. + lines.start as f32 * 20.))
                    .h(px(lines.len().max(1) as f32 * 20.))
                    .bg(rgb(0x28394e))
            }))
            .when(self.multiline, |view| {
                view.font_family(super::super::MONOSPACE_FONT)
                    .text_sm()
                    .line_height(px(20.))
                    .whitespace_nowrap()
            })
            .child(text)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, input), cx);
                        if focused && let Some(caret) = layout.position_for_index(at) {
                            let origin = caret + point(px(0.), px(2.));
                            let size = size(px(1.5), (layout.line_height() - px(4.)).max(px(1.)));
                            window.paint_quad(fill(Bounds::new(origin, size), rgb(0xddebf7)));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::utf16_at_byte;

    #[test]
    fn pointer_offsets_use_utf16_and_do_not_split_crlf() {
        let text = "é😀\r\nline";
        assert_eq!(utf16_at_byte(text, 2), 1);
        assert_eq!(utf16_at_byte(text, 4), 1);
        assert_eq!(utf16_at_byte(text, 6), 3);
        assert_eq!(utf16_at_byte(text, 7), 3);
        assert_eq!(utf16_at_byte(text, 8), 5);
        assert_eq!(utf16_at_byte(text, usize::MAX), 9);
    }
}
