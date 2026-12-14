use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::theme::ActiveTheme;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Hsla, Image, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    WindowControlArea, div, img, px, transparent_black,
};

use crate::theme::{ArcSpaceTheme, StudioPalette};

pub const ARC_TOP_CHROME_HEIGHT: f32 = 34.0;
pub const ARC_COLLAPSED_CHROME_HEIGHT: f32 = 38.0;

pub fn render_window_controls(
    id_prefix: &'static str,
    fg: Hsla,
    hover_bg: Hsla,
    active_bg: Hsla,
    hover_fg: Hsla,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let is_windows = cfg!(target_os = "windows");
    let is_macos = cfg!(target_os = "macos");
    let is_linux = cfg!(target_os = "linux");

    if is_macos {
        return div().into_any_element();
    }

    let supported = window.window_controls();
    let is_maximized = window.is_maximized();
    let danger_bg = cx.theme().danger;
    let danger_active_bg = cx.theme().danger_active;
    let danger_fg = cx.theme().danger_foreground;

    h_flex()
        .id(SharedString::from(format!("{id_prefix}-window-controls")))
        .h_full()
        .flex_shrink_0()
        .items_center()
        .when(supported.minimize, |controls| {
            controls.child(
                div()
                    .id(SharedString::from(format!("{id_prefix}-win-min")))
                    .w(px(40.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(fg)
                    .hover(|s| s.bg(hover_bg).text_color(hover_fg))
                    .active(|s| s.bg(active_bg).text_color(hover_fg))
                    .when(is_windows, |b| b.window_control_area(WindowControlArea::Min))
                    .when(is_linux, |b| {
                        b.on_click(|_, window, cx| {
                            cx.stop_propagation();
                            window.minimize_window();
                        })
                    })
                    .child(Icon::new(IconName::WindowMinimize).small()),
            )
        })
        .when(supported.maximize, |controls| {
            controls.child(
                div()
                    .id(SharedString::from(format!("{id_prefix}-win-max")))
                    .w(px(40.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(fg)
                    .hover(|s| s.bg(hover_bg).text_color(hover_fg))
                    .active(|s| s.bg(active_bg).text_color(hover_fg))
                    .when(is_windows, |b| b.window_control_area(WindowControlArea::Max))
                    .when(is_linux, |b| {
                        b.on_click(|_, window, cx| {
                            cx.stop_propagation();
                            window.zoom_window();
                        })
                    })
                    .child(
                        Icon::new(if is_maximized {
                            IconName::WindowRestore
                        } else {
                            IconName::WindowMaximize
                        })
                        .small(),
                    ),
            )
        })
        .child(
            div()
                .id(SharedString::from(format!("{id_prefix}-win-close")))
                .w(px(42.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(fg)
                .hover(|s| s.bg(danger_bg).text_color(danger_fg))
                .active(|s| s.bg(danger_active_bg).text_color(danger_fg))
                .when(is_windows, |b| {
                    b.window_control_area(WindowControlArea::Close)
                })
                .when(is_linux, |b| {
                    b.on_click(|_, window, cx| {
                        cx.stop_propagation();
                        window.remove_window();
                    })
                })
                .child(Icon::new(IconName::WindowClose).small()),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn render_app_title_bar(
    id_prefix: &'static str,
    leading_icon: IconName,
    app_icon: &Arc<Image>,
    title: impl Into<SharedString>,
    arc: ArcSpaceTheme,
    _palette: StudioPalette,
    window: &Window,
    cx: &App,
    on_leading_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let title: SharedString = title.into();
    let is_macos = cfg!(target_os = "macos");
    let is_linux = cfg!(target_os = "linux");

    h_flex()
        .id(SharedString::from(format!("{id_prefix}-titlebar")))
        .w_full()
        .h(px(38.0))
        .flex_shrink_0()
        .items_center()
        .bg(transparent_black())
        .when(is_macos, |el| el.pl(px(76.0)))
        .when(!is_macos, |el| el.pl(px(10.0)))
        .child(
            div()
                .id(SharedString::from(format!("{id_prefix}-leading-btn")))
                .size(px(28.0))
                .flex_shrink_0()
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(arc.tab_hover_bg))
                .active(|s| s.bg(arc.dock_active_bg))
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(on_leading_click)
                .child(
                    Icon::new(leading_icon)
                        .size(px(14.5))
                        .text_color(arc.chrome_text_secondary),
                ),
        )
        .child(
            h_flex()
                .id(SharedString::from(format!("{id_prefix}-drag-region")))
                .flex_1()
                .min_w_0()
                .h_full()
                .pl(px(10.0))
                .items_center()
                .gap_2()
                .window_control_area(WindowControlArea::Drag)
                .when(is_macos, |el| {
                    el.on_double_click(|_, window, _| window.titlebar_double_click())
                })
                .when(is_linux, |el| {
                    el.on_double_click(|_, window, _| window.zoom_window())
                })
                .child(img(app_icon.clone()).size(px(17.0)).rounded(px(5.0)))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(arc.chrome_text)
                        .truncate()
                        .child(title),
                ),
        )
        .child(render_window_controls(
            id_prefix,
            arc.chrome_text_secondary,
            arc.tab_hover_bg,
            arc.dock_active_bg,
            arc.chrome_text,
            window,
            cx,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn render_arc_studio_top_chrome(
    rail_open: bool,
    app_icon: &Arc<Image>,
    collapsed_context: Option<AnyElement>,
    arc: ArcSpaceTheme,
    window: &Window,
    cx: &App,
    on_toggle_rail: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_open_palette: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let is_macos = cfg!(target_os = "macos");
    let is_linux = cfg!(target_os = "linux");
    let bar_h = if rail_open {
        ARC_TOP_CHROME_HEIGHT
    } else {
        ARC_COLLAPSED_CHROME_HEIGHT
    };

    h_flex()
        .id("studio-arc-top-chrome")
        .w_full()
        .h(px(bar_h))
        .flex_shrink_0()
        .items_center()
        .bg(transparent_black())
        .when(!rail_open && is_macos, |el| el.pl(px(76.0)))
        .when(!rail_open && !is_macos, |el| el.pl(px(10.0)))
        .when(!rail_open, |el| {
            el.child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("arc-collapsed-rail-toggle")
                            .size(px(28.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(arc.tab_hover_bg))
                            .active(|s| s.bg(arc.dock_active_bg))
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(on_toggle_rail)
                            .child(
                                Icon::new(IconName::PanelLeftOpen)
                                    .size(px(15.0))
                                    .text_color(arc.chrome_text_secondary),
                            ),
                    )
                    .child(
                        div()
                            .id("arc-collapsed-palette-btn")
                            .size(px(28.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(arc.tab_hover_bg))
                            .active(|s| s.bg(arc.dock_active_bg))
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(on_open_palette)
                            .child(
                                Icon::new(IconName::Search)
                                    .size(px(14.0))
                                    .text_color(arc.chrome_text_secondary),
                            ),
                    )
                    .when_some(collapsed_context, |row, ctx| row.child(ctx)),
            )
        })
        .child(
            h_flex()
                .id("studio-arc-drag-region")
                .flex_1()
                .min_w_0()
                .h_full()
                .pl(if rail_open { px(6.0) } else { px(12.0) })
                .items_center()
                .gap(px(7.0))
                .window_control_area(WindowControlArea::Drag)
                .when(is_macos, |el| {
                    el.on_double_click(|_, window, _| window.titlebar_double_click())
                })
                .when(is_linux, |el| {
                    el.on_double_click(|_, window, _| window.zoom_window())
                })
                .child(img(app_icon.clone()).size(px(15.0)).rounded(px(4.0)))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(arc.chrome_text_secondary)
                        .truncate()
                        .child("Larik SQL Studio"),
                ),
        )
        .child(render_window_controls(
            "studio",
            arc.chrome_text_secondary,
            arc.tab_hover_bg,
            arc.dock_active_bg,
            arc.chrome_text,
            window,
            cx,
        ))
        .into_any_element()
}
