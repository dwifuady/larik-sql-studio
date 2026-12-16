use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, CursorStyle, Entity, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    ScrollEvent, Styled as _, Task, Window, div, point, px,
};

use crate::result_grid::ResultGridState;
use crate::theme::StudioPalette;

const DEADZONE_PX: f32 = 10.0;
const LINEAR_SPEED_GAIN: f32 = 5.0;
const QUADRATIC_SPEED_GAIN: f32 = 0.045;
const MAX_SCROLL_SPEED_PX_PER_SEC: f32 = 8_000.0;
const SCROLL_EPSILON_PX: f32 = 0.5;
const MIN_TICK_DT_SECS: f32 = 0.001;
const MAX_TICK_DT_SECS: f32 = 0.05;
const TICK_INTERVAL_MS: u64 = 16;
const INDICATOR_SIZE_PX: f32 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollAxes {
    pub horizontal: bool,
    pub vertical: bool,
}

impl ScrollAxes {
    pub(crate) fn any(self) -> bool {
        self.horizontal || self.vertical
    }
}

pub(crate) struct GridAutoscrollState {
    pub result_id: String,
    pub table: Entity<ResultGridState>,
    pub anchor: Point<Pixels>,
    pub cursor: Point<Pixels>,
    pub axes: ScrollAxes,
    pub button_held: bool,
    pub dragged_outside_deadzone: bool,
    pub last_tick: Instant,
    pub _tick_task: Task<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AutoscrollMoveOutcome {
    Unchanged,
    VisualChanged,
    Cancel,
}

impl GridAutoscrollState {
    pub(crate) fn active_delta(&self) -> (f32, f32) {
        let dx = if self.axes.horizontal {
            f32::from(self.cursor.x - self.anchor.x)
        } else {
            0.0
        };
        let dy = if self.axes.vertical {
            f32::from(self.cursor.y - self.anchor.y)
        } else {
            0.0
        };
        (dx, dy)
    }

    pub(crate) fn active_directions(&self) -> (bool, bool, bool, bool) {
        let (dx, dy) = self.active_delta();
        (
            self.axes.vertical && dy < -DEADZONE_PX,
            self.axes.vertical && dy > DEADZONE_PX,
            self.axes.horizontal && dx < -DEADZONE_PX,
            self.axes.horizontal && dx > DEADZONE_PX,
        )
    }

    pub(crate) fn on_mouse_move(
        &mut self,
        position: Point<Pixels>,
        pressed: Option<MouseButton>,
    ) -> AutoscrollMoveOutcome {
        let prev_dirs = self.active_directions();
        self.cursor = position;
        let dx = f32::from(position.x - self.anchor.x);
        let dy = f32::from(position.y - self.anchor.y);
        if self.button_held && exceeded_deadzone(dx, dy) {
            self.dragged_outside_deadzone = true;
        }
        if self.button_held && pressed != Some(MouseButton::Middle) {
            if self.dragged_outside_deadzone {
                return AutoscrollMoveOutcome::Cancel;
            }
            self.button_held = false;
        }
        if self.active_directions() != prev_dirs {
            AutoscrollMoveOutcome::VisualChanged
        } else {
            AutoscrollMoveOutcome::Unchanged
        }
    }

    pub(crate) fn on_middle_mouse_up(&mut self) -> bool {
        if self.dragged_outside_deadzone {
            return false;
        }
        self.button_held = false;
        true
    }

    pub(crate) fn cursor_style(&self) -> CursorStyle {
        let (dx, dy) = self.active_delta();
        autoscroll_cursor(dx, dy, self.axes)
    }
}

pub(crate) fn table_scroll_axes(table: &Entity<ResultGridState>, cx: &App) -> ScrollAxes {
    let max = table.read(cx).scroll_handle().max_offset();
    let max_x = f32::from(max.x);
    let max_y = f32::from(max.y);
    ScrollAxes {
        horizontal: max_x > SCROLL_EPSILON_PX,
        vertical: max_y > SCROLL_EPSILON_PX,
    }
}

pub(crate) fn start_grid_autoscroll<V: 'static>(
    result_id: String,
    table: Entity<ResultGridState>,
    anchor: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
    step_fn: impl Fn(&mut V, &mut Context<V>) -> bool + 'static,
    cancel_fn: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Option<GridAutoscrollState> {
    let axes = table_scroll_axes(&table, cx);
    if !axes.any() {
        return None;
    }

    let tick_task = cx.spawn_in(window, async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(TICK_INTERVAL_MS))
                .await;
            let keep_going = this
                .update_in(cx, |view, window, cx| {
                    if !window.is_window_active() {
                        cancel_fn(view, cx);
                        return false;
                    }
                    step_fn(view, cx)
                })
                .unwrap_or(false);
            if !keep_going {
                break;
            }
        }
    });

    Some(GridAutoscrollState {
        result_id,
        table,
        anchor,
        cursor: anchor,
        axes,
        button_held: true,
        dragged_outside_deadzone: false,
        last_tick: Instant::now(),
        _tick_task: tick_task,
    })
}

pub(crate) fn tick_grid_autoscroll(state: &mut GridAutoscrollState, cx: &mut App) -> bool {
    let now = Instant::now();
    let dt = now
        .saturating_duration_since(state.last_tick)
        .as_secs_f32()
        .clamp(MIN_TICK_DT_SECS, MAX_TICK_DT_SECS);
    state.last_tick = now;

    let (dx, dy) = state.active_delta();
    let step_x = if state.axes.horizontal {
        axis_velocity(dx) * dt
    } else {
        0.0
    };
    let step_y = if state.axes.vertical {
        axis_velocity(dy) * dt
    } else {
        0.0
    };

    if step_x == 0.0 && step_y == 0.0 {
        return false;
    }

    state.table.update(cx, |table, cx| {
        let handle = table.scroll_handle();
        let max = handle.max_offset();
        let old = handle.offset();
        let next_x = if step_x != 0.0 {
            apply_scroll_step(f32::from(old.x), step_x, f32::from(max.x))
        } else {
            f32::from(old.x)
        };
        let next_y = if step_y != 0.0 {
            apply_scroll_step(f32::from(old.y), step_y, f32::from(max.y))
        } else {
            f32::from(old.y)
        };
        let changed = handle.set_offset_clamped(point(px(next_x), px(next_y)));
        if changed {
            cx.notify();
        }
        changed
    })
}

pub(crate) fn render_grid_autoscroll_overlay<V: 'static>(
    state: &GridAutoscrollState,
    accent: Hsla,
    palette: StudioPalette,
    cx: &mut Context<V>,
    on_move: impl Fn(&mut V, &MouseMoveEvent, &mut Context<V>) + 'static,
    on_middle_up: impl Fn(&mut V, &MouseUpEvent, &mut Context<V>) + 'static,
    on_cancel: impl Fn(&mut V, &mut Context<V>) + Clone + 'static,
) -> AnyElement {
    let (up_active, down_active, left_active, right_active) = state.active_directions();
    let half = INDICATOR_SIZE_PX * 0.5;
    let left = state.anchor.x - px(half);
    let top = state.anchor.y - px(half);
    let cursor = state.cursor_style();

    let on_cancel_left = on_cancel.clone();
    let on_cancel_right = on_cancel.clone();
    let on_cancel_mid = on_cancel.clone();
    let on_cancel_wheel = on_cancel;

    let arrow_color = |active: bool| {
        if active {
            accent
        } else {
            palette.text_muted.opacity(0.75)
        }
    };

    div()
        .id("grid-autoscroll-overlay")
        .absolute()
        .inset_0()
        .cursor(cursor)
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            on_move(this, event, cx);
        }))
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                cx.stop_propagation();
                on_middle_up(this, event, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                on_cancel_left(this, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                on_cancel_right(this, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                on_cancel_mid(this, cx);
            }),
        )
        .on_scroll(cx.listener(move |this, _: &ScrollEvent, _, cx| {
            on_cancel_wheel(this, cx);
        }))
        .child(
            div()
                .absolute()
                .left(left)
                .top(top)
                .size(px(INDICATOR_SIZE_PX))
                .rounded_full()
                .bg(palette.modal_bg.opacity(0.92))
                .border_1()
                .border_color(palette.card_border)
                .shadow_lg()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(4.5))
                        .rounded_full()
                        .bg(if up_active || down_active || left_active || right_active {
                            accent
                        } else {
                            palette.text_primary
                        }),
                )
                .when(state.axes.vertical, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(px(2.0))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(
                                Icon::new(IconName::ChevronUp)
                                    .size(px(9.0))
                                    .text_color(arrow_color(up_active)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(2.0))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(
                                Icon::new(IconName::ChevronDown)
                                    .size(px(9.0))
                                    .text_color(arrow_color(down_active)),
                            ),
                    )
                })
                .when(state.axes.horizontal, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(2.0))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                Icon::new(IconName::ChevronLeft)
                                    .size(px(9.0))
                                    .text_color(arrow_color(left_active)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(2.0))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .size(px(9.0))
                                    .text_color(arrow_color(right_active)),
                            ),
                    )
                }),
        )
        .into_any_element()
}

pub(crate) fn exceeded_deadzone(dx: f32, dy: f32) -> bool {
    dx.abs() > DEADZONE_PX || dy.abs() > DEADZONE_PX
}

pub(crate) fn axis_velocity(delta_px: f32) -> f32 {
    let mag = delta_px.abs();
    if mag <= DEADZONE_PX {
        return 0.0;
    }
    let effective = mag - DEADZONE_PX;
    let speed = (effective * LINEAR_SPEED_GAIN + effective * effective * QUADRATIC_SPEED_GAIN)
        .min(MAX_SCROLL_SPEED_PX_PER_SEC);
    speed.copysign(delta_px)
}

pub(crate) fn apply_scroll_step(current_offset: f32, step_px: f32, max_offset: f32) -> f32 {
    let max_offset = max_offset.max(0.0);
    (current_offset - step_px).clamp(-max_offset, 0.0)
}

pub(crate) fn autoscroll_cursor(dx: f32, dy: f32, axes: ScrollAxes) -> CursorStyle {
    let h_dir = if axes.horizontal && dx.abs() > DEADZONE_PX {
        if dx > 0.0 { 1 } else { -1 }
    } else {
        0
    };
    let v_dir = if axes.vertical && dy.abs() > DEADZONE_PX {
        if dy > 0.0 { 1 } else { -1 }
    } else {
        0
    };

    match (h_dir, v_dir) {
        (0, 0) => match (axes.horizontal, axes.vertical) {
            (true, true) => CursorStyle::Crosshair,
            (true, false) => CursorStyle::ResizeLeftRight,
            (false, true) => CursorStyle::ResizeUpDown,
            (false, false) => CursorStyle::Arrow,
        },
        (0, -1) => CursorStyle::ResizeUp,
        (0, 1) => CursorStyle::ResizeDown,
        (-1, 0) => CursorStyle::ResizeLeft,
        (1, 0) => CursorStyle::ResizeRight,
        (-1, -1) | (1, 1) => CursorStyle::ResizeUpRightDownLeft,
        (1, -1) | (-1, 1) => CursorStyle::ResizeUpLeftDownRight,
        _ => CursorStyle::Crosshair,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_suppresses_small_jitter_and_ramps_smoothly() {
        assert_eq!(axis_velocity(0.0), 0.0);
        assert_eq!(axis_velocity(DEADZONE_PX), 0.0);
        assert_eq!(axis_velocity(-DEADZONE_PX), 0.0);

        let gentle = axis_velocity(DEADZONE_PX + 10.0);
        let medium = axis_velocity(DEADZONE_PX + 60.0);
        let fast = axis_velocity(DEADZONE_PX + 200.0);
        assert!(gentle > 0.0);
        assert!(medium > gentle * 4.0);
        assert!(fast > medium * 3.0);
        assert_eq!(axis_velocity(-(DEADZONE_PX + 60.0)), -medium);
        assert_eq!(axis_velocity(10_000.0), MAX_SCROLL_SPEED_PX_PER_SEC);
        assert_eq!(axis_velocity(-10_000.0), -MAX_SCROLL_SPEED_PX_PER_SEC);
    }

    #[test]
    fn scroll_step_clamps_to_valid_gpui_offset_range() {
        assert_eq!(apply_scroll_step(0.0, 25.0, 500.0), -25.0);
        assert_eq!(apply_scroll_step(-490.0, 25.0, 500.0), -500.0);
        assert_eq!(apply_scroll_step(-10.0, -25.0, 500.0), 0.0);
        assert_eq!(apply_scroll_step(0.0, 25.0, 0.0), 0.0);
    }

    #[test]
    fn cursor_style_reflects_scrollable_axes_and_active_direction() {
        let both = ScrollAxes {
            horizontal: true,
            vertical: true,
        };
        let vert = ScrollAxes {
            horizontal: false,
            vertical: true,
        };
        let horiz = ScrollAxes {
            horizontal: true,
            vertical: false,
        };

        assert_eq!(autoscroll_cursor(0.0, 0.0, both), CursorStyle::Crosshair);
        assert_eq!(autoscroll_cursor(0.0, 0.0, vert), CursorStyle::ResizeUpDown);
        assert_eq!(
            autoscroll_cursor(0.0, 0.0, horiz),
            CursorStyle::ResizeLeftRight
        );
        assert_eq!(autoscroll_cursor(0.0, -40.0, both), CursorStyle::ResizeUp);
        assert_eq!(autoscroll_cursor(0.0, 40.0, both), CursorStyle::ResizeDown);
        assert_eq!(autoscroll_cursor(-40.0, 0.0, both), CursorStyle::ResizeLeft);
        assert_eq!(autoscroll_cursor(40.0, 0.0, both), CursorStyle::ResizeRight);
        assert_eq!(
            autoscroll_cursor(40.0, 40.0, both),
            CursorStyle::ResizeUpRightDownLeft
        );
        assert_eq!(
            autoscroll_cursor(40.0, -40.0, both),
            CursorStyle::ResizeUpLeftDownRight
        );
        assert_eq!(autoscroll_cursor(40.0, 0.0, vert), CursorStyle::ResizeUpDown);
    }
}
