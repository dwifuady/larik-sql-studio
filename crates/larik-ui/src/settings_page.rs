use std::path::Path;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Image, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
    transparent_black,
};
use larik_core::ThemePreference;
use larik_core::snippets::SnippetRecord;
use larik_core::store::StudioStore;
use larik_data::ProviderCatalog;
use studio_shell::settings::{
    SettingsNavItem, render_about_card, render_settings_shell, render_updates_settings_section,
};

use crate::mcp_page::{McpSettingsState, render_ai_agents_section};
use crate::snippets_page::{SnippetsPageState, render_snippets_section};
use crate::studio::StudioView;
use crate::theme::{ArcSpaceTheme, StudioPalette};
use crate::update_banner::UpdateState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    AiAgents,
    Snippets,
    Updates,
    About,
}

pub struct SettingsPageState {
    pub active_section: SettingsSection,
    pub section_gen: u64,
    pub nav_collapsed: bool,
    pub agents: McpSettingsState,
    pub snippets: SnippetsPageState,
}

impl SettingsPageState {
    pub fn new(
        snippets: Vec<SnippetRecord>,
        store: &StudioStore,
        window: &mut Window,
        cx: &mut Context<StudioView>,
    ) -> Self {
        Self {
            active_section: SettingsSection::Snippets,
            section_gen: 0,
            nav_collapsed: false,
            agents: McpSettingsState::load(store),
            snippets: SnippetsPageState::new(snippets, window, cx),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_page(
    page: &SettingsPageState,
    theme_pref: ThemePreference,
    animations_enabled: bool,
    check_for_updates: bool,
    update: &UpdateState,
    db_path: &Path,
    catalog: &ProviderCatalog,
    _app_icon: &Arc<Image>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    window: &mut Window,
    cx: &mut Context<StudioView>,
) -> impl IntoElement {
    let active_section = page.active_section;
    let nav_items = vec![
        SettingsNavItem {
            id: "appearance",
            label: "Appearance",
            icon: IconName::Palette,
            selected: active_section == SettingsSection::Appearance,
        },
        SettingsNavItem {
            id: "agents",
            label: "AI agents",
            icon: IconName::Cpu,
            selected: active_section == SettingsSection::AiAgents,
        },
        SettingsNavItem {
            id: "snippets",
            label: "Snippets",
            icon: IconName::Braces,
            selected: active_section == SettingsSection::Snippets,
        },
        SettingsNavItem {
            id: "updates",
            label: "Updates",
            icon: IconName::RefreshCw,
            selected: active_section == SettingsSection::Updates,
        },
        SettingsNavItem {
            id: "about",
            label: "About",
            icon: IconName::Info,
            selected: active_section == SettingsSection::About,
        },
    ];
    let content = match active_section {
        SettingsSection::Appearance => {
            render_appearance_section(theme_pref, animations_enabled, palette, cx)
                .into_any_element()
        }
        SettingsSection::AiAgents => {
            render_ai_agents_section(&page.agents, catalog, palette, cx).into_any_element()
        }
        SettingsSection::Snippets => {
            render_snippets_section(&page.snippets, palette, cx).into_any_element()
        }
        SettingsSection::Updates => {
            render_updates_section(check_for_updates, update, palette, cx).into_any_element()
        }
        SettingsSection::About => render_about_section(db_path, palette, cx).into_any_element(),
    };
    let entity_toggle = cx.entity().downgrade();
    let entity_select = cx.entity().downgrade();

    render_settings_shell(
        page.nav_collapsed,
        page.section_gen,
        arc,
        palette,
        nav_items,
        content,
        window,
        cx,
        move |_, _, cx| {
            let _ = entity_toggle.update(cx, |this, cx| {
                if let Some(p) = this.settings_page.as_mut() {
                    p.nav_collapsed = !p.nav_collapsed;
                }
                cx.notify();
            });
        },
        move |id, _, cx| {
            let section = match id {
                "appearance" => SettingsSection::Appearance,
                "agents" => SettingsSection::AiAgents,
                "snippets" => SettingsSection::Snippets,
                "updates" => SettingsSection::Updates,
                _ => SettingsSection::About,
            };
            let _ = entity_select.update(cx, |this, cx| {
                this.select_settings_section(section, cx);
            });
        },
    )
}

fn render_appearance_section(
    theme_pref: ThemePreference,
    animations_enabled: bool,
    palette: StudioPalette,
    cx: &mut Context<StudioView>,
) -> impl IntoElement {
    div()
        .id("settings-appearance-scroll")
        .size_full()
        .overflow_y_scroll()
        .child(
            v_flex()
                .max_w(px(680.0))
                .gap_3p5()
                .pb_6()
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(20.0))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child("Appearance"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(palette.text_muted)
                                .child(
                                    "Customize the theme and motion for the studio. Your choices are remembered on this device.",
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p_5()
                        .gap_3p5()
                        .rounded(px(8.0))
                        .bg(palette.card_bg)
                        .border_1()
                        .border_color(palette.card_border)
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(palette.text_primary)
                                        .child("Theme"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(palette.text_muted)
                                        .child("System follows the Windows light and dark setting."),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_2()
                                .child(render_theme_radio(
                                    "system",
                                    "Use Windows setting",
                                    ThemePreference::System,
                                    theme_pref == ThemePreference::System,
                                    palette,
                                    cx,
                                ))
                                .child(render_theme_radio(
                                    "light",
                                    "Light",
                                    ThemePreference::Light,
                                    theme_pref == ThemePreference::Light,
                                    palette,
                                    cx,
                                ))
                                .child(render_theme_radio(
                                    "dark",
                                    "Dark",
                                    ThemePreference::Dark,
                                    theme_pref == ThemePreference::Dark,
                                    palette,
                                    cx,
                                )),
                        ),
                )
                .child(
                    v_flex()
                        .p_5()
                        .gap_3()
                        .rounded(px(8.0))
                        .bg(palette.card_bg)
                        .border_1()
                        .border_color(palette.card_border)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .text_color(palette.text_primary)
                                                .child("Animations"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(palette.text_muted)
                                                .child(
                                                    "Subtle transitions when opening pages, switching workspaces, and adding tabs. Turn off for instant updates.",
                                                ),
                                        ),
                                )
                                .child(render_animations_toggle(
                                    animations_enabled,
                                    palette,
                                    cx,
                                )),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(palette.text_muted)
                        .child(
                            "Larik applies appearance changes immediately; nothing needs a restart.",
                        ),
                ),
        )
}

fn render_animations_toggle(
    enabled: bool,
    palette: StudioPalette,
    cx: &mut Context<StudioView>,
) -> AnyElement {
    let coral = rgb(0xF27B5E);

    h_flex()
        .id("settings-animations-toggle")
        .items_center()
        .gap_2()
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_animations_enabled(!enabled, cx);
        }))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(if enabled {
                    palette.text_primary
                } else {
                    palette.text_muted
                })
                .child(if enabled { "On" } else { "Off" }),
        )
        .child(
            div()
                .w(px(40.0))
                .h(px(22.0))
                .flex_shrink_0()
                .rounded_full()
                .p(px(2.5))
                .flex()
                .items_center()
                .when(enabled, |d| d.justify_end().bg(coral))
                .when(!enabled, |d| {
                    d.justify_start()
                        .bg(palette.subtle_fill)
                        .border_1()
                        .border_color(palette.card_border)
                })
                .child(div().size(px(15.0)).rounded_full().bg(if enabled {
                    rgb(0x1C1412).into()
                } else {
                    palette.text_secondary
                })),
        )
        .into_any_element()
}

fn render_theme_radio(
    id: &'static str,
    label: &'static str,
    value: ThemePreference,
    selected: bool,
    palette: StudioPalette,
    cx: &mut Context<StudioView>,
) -> AnyElement {
    let coral_accent = rgb(0xF27B5E);

    h_flex()
        .id(SharedString::from(format!("settings-theme-{id}")))
        .px_2()
        .py_1p5()
        .rounded(px(6.0))
        .items_center()
        .gap_2p5()
        .cursor_pointer()
        .hover(|s| s.bg(palette.subtle_hover))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.set_theme(value, window, cx);
        }))
        .child(
            div()
                .size(px(18.0))
                .rounded_full()
                .border_2()
                .border_color(if selected {
                    coral_accent.into()
                } else {
                    palette.text_muted
                })
                .bg(if selected {
                    coral_accent.into()
                } else {
                    transparent_black()
                })
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| {
                    d.child(div().size(px(7.0)).rounded_full().bg(rgb(0x1C1412)))
                }),
        )
        .child(
            div()
                .text_size(px(13.0))
                .text_color(palette.text_primary)
                .child(label),
        )
        .into_any_element()
}

fn render_updates_section(
    check_for_updates: bool,
    update: &UpdateState,
    palette: StudioPalette,
    cx: &mut Context<StudioView>,
) -> impl IntoElement {
    let entity_toggle = cx.entity().downgrade();
    let entity_check = cx.entity().downgrade();
    render_updates_settings_section(
        "Larik",
        "Larik checks GitHub Releases once at launch. No workspace data or connection details are sent.",
        check_for_updates,
        update,
        palette,
        move |enabled, _, cx| {
            let _ = entity_toggle.update(cx, |this, cx| {
                this.set_check_for_updates(enabled, cx);
            });
        },
        move |_, _, cx| {
            let _ = entity_check.update(cx, |this, cx| {
                this.check_for_updates_now(cx);
            });
        },
    )
}

fn render_about_section(
    db_path: &Path,
    palette: StudioPalette,
    cx: &mut Context<StudioView>,
) -> impl IntoElement {
    render_about_card(
        "Larik SQL Studio",
        "A native Windows SQL studio for exploring databases and writing queries.",
        env!("CARGO_PKG_VERSION"),
        "MIT licensed",
        "Workspaces, tabs and snippets are stored in this SQLite database:",
        db_path,
        Some(
            "Snippets are scoped per database dialect. Built-in snippets can be edited or disabled but not deleted; custom snippets can be deleted."
                .into(),
        ),
        palette,
        cx,
    )
}
