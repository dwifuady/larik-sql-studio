use std::time::Duration;

use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::base::motion::{
    Easing, Keyframe, Keyframes, MotionStatus, MotionValue, Timing, Transition, TransitionId,
    animate_keyframes, transition,
};
use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_kit::{
    Animation, AnimationElement, AnimationExt as _, App, ElementId, IntoElement, Pixels, Styled,
    Window, px,
};

pub const PAGE_ENTER_MS: u64 = 160;
pub const SECTION_ENTER_MS: u64 = 130;
pub const SPACE_SWITCH_MS: u64 = 160;
pub const TAB_ENTER_MS: u64 = 170;
pub const TAB_SWITCH_MS: u64 = 110;
pub const TAB_HOVER_DB_MS: u64 = 115;
pub const DRAWER_ENTER_MS: u64 = 150;
pub const OVERLAY_ENTER_MS: u64 = 135;

pub fn apply_animation_preference(enabled: bool, cx: &mut App) {
    let preference = if enabled {
        ReduceMotionPreference::Allow
    } else {
        ReduceMotionPreference::Reduce
    };
    set_reduce_motion_preference(preference, cx);
}

pub fn enter_animation(duration_ms: u64) -> Animation {
    Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic)
}

pub fn animate_page_enter<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, enter_animation(PAGE_ENTER_MS), |el, delta| {
        el.top(px(8.0 * (1.0 - delta))).opacity(0.2 + 0.8 * delta)
    })
}

pub fn animate_section_enter<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, enter_animation(SECTION_ENTER_MS), |el, delta| {
        el.top(px(5.0 * (1.0 - delta))).opacity(0.25 + 0.75 * delta)
    })
}

pub fn animate_drawer_enter<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    from_x: f32,
) -> AnimationElement<E> {
    element.with_animation(id, enter_animation(DRAWER_ENTER_MS), move |el, delta| {
        el.left(px(from_x * (1.0 - delta)))
            .opacity(0.2 + 0.8 * delta)
    })
}

pub fn animate_card_enter<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    from_y: f32,
) -> AnimationElement<E> {
    element.with_animation(id, enter_animation(OVERLAY_ENTER_MS), move |el, delta| {
        el.top(px(from_y * (1.0 - delta))).opacity(delta)
    })
}

pub fn animate_positioned_card_enter<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    target_top: f32,
    travel_y: f32,
) -> AnimationElement<E> {
    element.with_animation(id, enter_animation(OVERLAY_ENTER_MS), move |el, delta| {
        el.top(px(target_top + travel_y * (1.0 - delta)))
            .opacity(delta)
    })
}

pub fn animate_bottom_card_enter<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    target_bottom: f32,
    travel_y: f32,
) -> AnimationElement<E> {
    element.with_animation(id, enter_animation(PAGE_ENTER_MS), move |el, delta| {
        el.bottom(px(target_bottom - travel_y * (1.0 - delta)))
            .opacity(delta)
    })
}

pub fn sample_oneshot(
    name: &'static str,
    epoch: u64,
    duration_ms: u64,
    window: &mut Window,
    cx: &mut App,
) -> MotionValue<f32> {
    thread_local! {
        static EASE_OUT_PROGRESS: Keyframes<f32> = Keyframes::try_new([
            Keyframe::new(0.0, 0.0_f32).ease(Easing::CubicBezier {
                x1: 0.16,
                y1: 1.0,
                x2: 0.3,
                y2: 1.0,
            }),
            Keyframe::new(1.0, 1.0_f32),
        ])
        .expect("valid ease-out keyframes");
    }
    let id = ElementId::NamedInteger(name.into(), epoch);
    EASE_OUT_PROGRESS.with(|keyframes| {
        animate_keyframes(id, keyframes, Timing::new(Duration::from_millis(duration_ms)), window, cx)
    })
}

pub fn sample_oneshot_ease_in(
    name: &'static str,
    epoch: u64,
    duration_ms: u64,
    window: &mut Window,
    cx: &mut App,
) -> MotionValue<f32> {
    thread_local! {
        static EASE_IN_PROGRESS: Keyframes<f32> = Keyframes::try_new([
            Keyframe::new(0.0, 0.0_f32).ease(Easing::CubicBezier {
                x1: 0.55,
                y1: 0.055,
                x2: 0.675,
                y2: 0.19,
            }),
            Keyframe::new(1.0, 1.0_f32),
        ])
        .expect("valid ease-in keyframes");
    }
    let id = ElementId::NamedInteger(name.into(), epoch);
    EASE_IN_PROGRESS.with(|keyframes| {
        animate_keyframes(id, keyframes, Timing::new(Duration::from_millis(duration_ms)), window, cx)
    })
}

pub fn is_animating(status: MotionStatus) -> bool {
    matches!(status, MotionStatus::Delayed | MotionStatus::Running)
}

pub fn transition_px(
    id: impl Into<TransitionId>,
    target: Pixels,
    duration_ms: u64,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    transition(
        id,
        target,
        Transition::new(Duration::from_millis(duration_ms)).ease(ease_out_cubic),
        window,
        cx,
    )
}
