use std::cell::Cell;

use gpui::{
    Context, Div, DragMoveEvent, KeyDownEvent, Pixels, Point, Stateful, div, prelude::*, px, rgb,
};

use super::BORDER_COLOR;

#[derive(Clone, Copy)]
pub(super) enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    pub(super) fn position(self, point: Point<Pixels>) -> Pixels {
        match self {
            Self::Horizontal => point.x,
            Self::Vertical => point.y,
        }
    }

    pub(super) fn step(self, key: &str) -> Option<Pixels> {
        match (self, key) {
            (Self::Horizontal, "left") | (Self::Vertical, "up") => Some(px(-16.)),
            (Self::Horizontal, "right") | (Self::Vertical, "down") => Some(px(16.)),
            _ => None,
        }
    }
}

pub(super) fn handle(id: &'static str, label: &'static str, axis: Axis) -> Stateful<Div> {
    let handle = div()
        .id(id)
        .aria_label(label)
        .tab_stop(true)
        .flex_shrink_0()
        .bg(rgb(BORDER_COLOR))
        .hover(|style| style.bg(rgb(0x79b8ff)))
        .focus_visible(|style| style.bg(rgb(0x79b8ff)));
    match axis {
        Axis::Horizontal => handle.w(px(6.)).h_full().cursor_col_resize(),
        Axis::Vertical => handle.h(px(6.)).w_full().cursor_row_resize(),
    }
}

struct Drag {
    id: &'static str,
    start: Cell<Pixels>,
    size: Cell<Pixels>,
}

pub(super) fn resize_handle<V: 'static>(
    id: &'static str,
    label: &'static str,
    axis: Axis,
    size: impl Fn() -> Pixels + Clone + 'static,
    cx: &Context<V>,
    resize: impl Fn(&mut V, Pixels, &mut Context<V>) + Clone + 'static,
) -> Stateful<Div> {
    handle(id, label, axis)
        .on_drag(
            Drag {
                id,
                start: Cell::new(px(0.)),
                size: Cell::new(px(0.)),
            },
            {
                let size = size.clone();
                move |drag, offset, window, cx| {
                    drag.start
                        .set(axis.position(window.mouse_position() - offset));
                    drag.size.set(size());
                    cx.new(|_| gpui::Empty)
                }
            },
        )
        .on_drag_move(cx.listener({
            let resize = resize.clone();
            move |view, event: &DragMoveEvent<Drag>, _, cx| {
                let drag = event.drag(cx);
                if drag.id == id {
                    let size =
                        drag.size.get() + axis.position(event.event.position) - drag.start.get();
                    resize(view, size, cx);
                }
            }
        }))
        .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
            if let Some(step) = axis.step(&event.keystroke.key) {
                resize(view, size() + step, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
        }))
}
