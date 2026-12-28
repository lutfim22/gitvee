use std::{cell::Cell, rc::Rc};

use gpui::{
    Bounds, Div, FocusHandle, Hitbox, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Role, ScrollEvent, Stateful, UniformListScrollHandle,
    Window, canvas, div, fill, point, prelude::*, px, rgb, size,
};

pub(super) const RAIL_WIDTH: f32 = 18.0;
const THUMB_PADDING: f32 = 4.0;
const MIN_THUMB: f64 = 28.0;

#[derive(Clone)]
pub(super) struct ViewportScroll {
    pub(super) list: UniformListScrollHandle,
    pub(super) focus: FocusHandle,
    grab: Rc<Cell<Option<f64>>>,
}

impl ViewportScroll {
    pub(super) fn new(focus: FocusHandle) -> Self {
        Self {
            list: UniformListScrollHandle::new(),
            focus,
            grab: Rc::default(),
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::new(self.focus.clone());
    }

    pub(super) fn back_to_top(&self, window: &mut Window) {
        self.move_to(0.0, window);
    }

    pub(super) fn viewport(
        &self,
        id: &'static str,
        label: &'static str,
        row_height: f32,
    ) -> Stateful<Div> {
        let focus = self.focus.clone();
        let scroll = self.clone();
        div()
            .id(id)
            .role(Role::Group)
            .aria_label(label)
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            })
            .on_key_down(move |event, window, cx| {
                if !event.keystroke.modifiers.modified()
                    && scroll.handle_key(event.keystroke.key.as_str(), row_height, window)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .border_1()
            .border_color(rgb(0x11161d))
            .focus_visible(|style| style.border_color(rgb(0x79b8ff)))
    }

    fn handle_key(&self, key: &str, row_height: f32, window: &mut Window) -> bool {
        let state = self.list.0.borrow();
        let handle = &state.base_handle;
        let viewport = handle.bounds().size.height.to_f64();
        let offset = -handle.offset().y.to_f64();
        let range = handle.max_offset().y.to_f64();
        drop(state);
        let Some(target) = key_target(key, offset, range, viewport, f64::from(row_height)) else {
            return false;
        };
        self.move_to(target, window);
        true
    }

    pub(super) fn rail(&self, row_height: f32) -> impl IntoElement {
        let scroll = self.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| scroll.paint_rail(bounds, hitbox, row_height, window),
        )
        .w(px(RAIL_WIDTH))
        .h_full()
        .flex_shrink_0()
    }

    fn move_to(&self, offset: f64, window: &mut Window) {
        let state = self.list.0.borrow();
        let handle = &state.base_handle;
        let position = handle.offset();
        let target = -Pixels::from(offset.clamp(0.0, handle.max_offset().y.to_f64().max(0.0)));
        if position.y != target {
            handle.set_offset(point(position.x, target));
            window.refresh();
        }
    }

    fn paint_rail(
        &self,
        bounds: Bounds<Pixels>,
        hitbox: Hitbox,
        row_height: f32,
        window: &mut Window,
    ) {
        let track = Bounds::new(
            bounds.origin + point(px(THUMB_PADDING), px(THUMB_PADDING)),
            size(
                bounds.size.width - px(THUMB_PADDING * 2.0),
                (bounds.size.height - px(THUMB_PADDING * 2.0)).max(px(0.0)),
            ),
        );
        let state = self.list.0.borrow();
        let handle = &state.base_handle;
        let viewport = handle.bounds().size.height.to_f64();
        let offset = -handle.offset().y.to_f64();
        let geometry = ScrollGeometry::new(
            track.size.height.to_f64(),
            viewport,
            handle.max_offset().y.to_f64(),
        );
        drop(state);

        window.paint_quad(fill(bounds, rgb(0x18202a)));
        window.paint_quad(fill(track, rgb(0x242f3c)).corner_radii(px(5.0)));
        if geometry.travel() <= 0.0 {
            return;
        }

        let thumb_top = geometry.thumb_top(offset);
        let thumb = Bounds::new(
            track.origin + point(px(0.0), Pixels::from(thumb_top)),
            size(track.size.width, Pixels::from(geometry.thumb_height)),
        );
        let thumb_color = if self.grab.get().is_some() {
            0xabc9e9
        } else {
            0x708ba8
        };
        window.paint_quad(fill(thumb, rgb(thumb_color)).corner_radii(px(5.0)));

        let hitbox_id = hitbox.id;
        let grab = Rc::clone(&self.grab);
        let track_top = track.top().to_f64();
        let scroll = self.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if !phase.bubble() || event.button != MouseButton::Left || !hitbox_id.is_hovered(window)
            {
                return;
            }
            scroll.focus.focus(window, cx);
            let pointer = event.position.y.to_f64() - track_top;
            if let Some(anchor) = geometry.grab_at(pointer, thumb_top) {
                grab.set(Some(anchor));
                window.capture_pointer(hitbox_id);
                window.refresh();
            } else {
                let page = page_span(viewport, f64::from(row_height));
                let current = -scroll.list.0.borrow().base_handle.offset().y.to_f64();
                scroll.move_to(
                    if pointer < thumb_top {
                        current - page
                    } else {
                        current + page
                    },
                    window,
                );
            }
            cx.stop_propagation();
        });

        let scroll = self.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            let Some(anchor) = scroll.grab.get() else {
                return;
            };
            if !event.dragging() {
                scroll.grab.set(None);
                window.release_pointer();
                window.refresh();
                return;
            }
            let pointer = event.position.y.to_f64() - track_top;
            scroll.move_to(geometry.offset_at(pointer, anchor), window);
            cx.stop_propagation();
        });

        let grab = Rc::clone(&self.grab);
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
            if phase.bubble() && event.button == MouseButton::Left && grab.take().is_some() {
                window.release_pointer();
                window.refresh();
            }
        });

        let scroll = self.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble() && hitbox_id.is_hovered(window) {
                let offset = -scroll.list.0.borrow().base_handle.offset().y.to_f64();
                let delta = event.delta.pixel_delta(px(row_height)).y.to_f64();
                scroll.move_to(offset - delta, window);
                cx.stop_propagation();
            }
        });
    }
}

#[derive(Clone, Copy)]
struct ScrollGeometry {
    track_height: f64,
    thumb_height: f64,
    range: f64,
}

impl ScrollGeometry {
    fn new(track_height: f64, viewport: f64, range: f64) -> Self {
        let track_height = track_height.max(0.0);
        let range = range.max(0.0);
        let thumb_height = if range == 0.0 {
            track_height
        } else {
            (track_height * viewport / (viewport + range))
                .clamp(MIN_THUMB.min(track_height), track_height)
        };
        Self {
            track_height,
            thumb_height,
            range,
        }
    }

    fn travel(&self) -> f64 {
        self.track_height - self.thumb_height
    }

    fn thumb_top(&self, offset: f64) -> f64 {
        if self.range > 0.0 {
            (offset / self.range).clamp(0.0, 1.0) * self.travel()
        } else {
            0.0
        }
    }

    fn grab_at(&self, pointer: f64, thumb_top: f64) -> Option<f64> {
        let inside = pointer - thumb_top;
        (self.travel() > 0.0 && (0.0..=self.thumb_height).contains(&inside))
            .then(|| inside / self.thumb_height)
    }

    fn offset_at(&self, pointer: f64, anchor: f64) -> f64 {
        let travel = self.travel();
        if travel > 0.0 {
            ((pointer - anchor * self.thumb_height) / travel).clamp(0.0, 1.0) * self.range
        } else {
            0.0
        }
    }
}

fn page_span(viewport: f64, row_height: f64) -> f64 {
    (viewport - row_height).max(row_height)
}

fn key_target(key: &str, offset: f64, range: f64, viewport: f64, row_height: f64) -> Option<f64> {
    let target = match key {
        "home" => 0.0,
        "end" => range,
        "up" => offset - row_height,
        "down" => offset + row_height,
        "pageup" => offset - page_span(viewport, row_height),
        "pagedown" => offset + page_span(viewport, row_height),
        _ => return None,
    };
    Some(target.clamp(0.0, range.max(0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_thumb_spans_the_full_100k_row_range() {
        let range = 100_000.0 * 40.0 - 500.0;
        let geometry = ScrollGeometry::new(492.0, 500.0, range);
        assert_eq!(geometry.thumb_height, MIN_THUMB);
        assert_eq!(geometry.thumb_top(0.0), 0.0);
        assert_eq!(geometry.thumb_top(range), 464.0);
        assert_eq!(geometry.offset_at(-10.0, 0.5), 0.0);
        assert_eq!(geometry.offset_at(600.0, 0.5), range);
        for fraction in [0.1, 0.5, 0.9] {
            let top = geometry.thumb_top(range * fraction);
            let pointer = top + geometry.thumb_height * 0.25;
            let anchor = geometry.grab_at(pointer, top).unwrap();
            assert!((geometry.offset_at(pointer, anchor) - range * fraction).abs() < 1e-7);
        }
    }

    #[test]
    fn drag_anchor_stays_at_the_same_fraction_after_resize() {
        let before = ScrollGeometry::new(390.0, 400.0, 600.0);
        let after = ScrollGeometry::new(590.0, 600.0, 400.0);
        let top = before.thumb_top(300.0);
        let anchor = before
            .grab_at(top + before.thumb_height * 0.75, top)
            .unwrap();
        let pointer = after.thumb_top(200.0) + anchor * after.thumb_height;
        assert!((after.offset_at(pointer, anchor) - 200.0).abs() < 1e-7);
    }

    #[test]
    fn content_that_fits_has_no_drag_range() {
        let geometry = ScrollGeometry::new(392.0, 400.0, 0.0);
        assert_eq!(geometry.travel(), 0.0);
        assert_eq!(geometry.thumb_top(100.0), 0.0);
        assert_eq!(geometry.grab_at(120.0, 0.0), None);
        assert_eq!(geometry.offset_at(500.0, 0.5), 0.0);
    }

    #[test]
    fn keyboard_uses_viewport_pages_and_clamps_to_both_ends() {
        let target = |key, offset| key_target(key, offset, 2_000.0, 480.0, 40.0);
        assert_eq!(target("home", 900.0), Some(0.0));
        assert_eq!(target("end", 0.0), Some(2_000.0));
        assert_eq!(target("pagedown", 0.0), Some(440.0));
        assert_eq!(target("pageup", 400.0), Some(0.0));
        assert_eq!(target("down", 1_980.0), Some(2_000.0));
        assert_eq!(target("up", 100.0), Some(60.0));
        assert_eq!(target("tab", 100.0), None);
    }
}
