use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Entity, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    div, hsla, px,
};
use larik_core::ThemePreference;
use larik_data::{ConnectionState, DatabaseInfo};

use crate::history_page::HistorySegment;
use crate::motion::animate_card_enter;
use crate::settings_page::SettingsSection;
use crate::studio::StudioView;
use crate::theme::{ArcSpaceTheme, StudioPalette, parse_hex_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommandPaletteMode {
    #[default]
    NewTab,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteScope {
    #[default]
    All,
    Databases,
    Commands,
    Snippets,
    Tabs,
}

impl PaletteScope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Databases,
        Self::Commands,
        Self::Snippets,
        Self::Tabs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Databases => "Databases",
            Self::Commands => "Commands",
            Self::Snippets => "Snippets",
            Self::Tabs => "Tabs & Spaces",
        }
    }

    pub fn prefix_hint(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Databases => Some("@"),
            Self::Commands => Some(">"),
            Self::Snippets => Some("/"),
            Self::Tabs => Some("#"),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Databases,
            Self::Databases => Self::Commands,
            Self::Commands => Self::Snippets,
            Self::Snippets => Self::Tabs,
            Self::Tabs => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaletteSection {
    NewTabDatabases,
    QuickActions,
    Commands,
    SwitchDatabase,
    OpenTabs,
    Workspaces,
    Snippets,
    Settings,
}

impl PaletteSection {
    pub fn heading(self) -> &'static str {
        match self {
            Self::NewTabDatabases => "NEW TAB · DATABASES",
            Self::QuickActions => "QUICK ACTIONS",
            Self::Commands => "COMMANDS",
            Self::SwitchDatabase => "SWITCH ACTIVE DATABASE",
            Self::OpenTabs => "OPEN TABS",
            Self::Workspaces => "WORKSPACES",
            Self::Snippets => "SNIPPETS",
            Self::Settings => "SETTINGS & PAGES",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteAction {
    NewTabForDatabase(Option<String>),
    SwitchTabDatabase(String),
    ToggleRail,
    ToggleResultsPane,
    ToggleSchemaPane,
    RefreshSchema,
    ToggleNotesPane,
    RunStatement,
    RunStatementNewResult,
    RunAll,
    CancelQuery,
    CloseCurrentTab,
    RenameCurrentTab,
    TogglePinCurrentTab,
    PopOutOrDockCurrentTab,
    NextTab,
    PrevTab,
    GroupTabsByDatabase,
    UndoGrouping,
    NewNoteAtCaret,
    CopyResultsTsv,
    ConnectActiveSpace,
    DisconnectActiveSpace,
    OpenConnectionSettings,
    CreateWorkspace,
    OpenManageWorkspaces,
    SwitchSpace(String),
    SwitchTab(String),
    OpenSettingsSection(SettingsSection),
    OpenHistory(HistorySegment),
    ToggleTheme,
    SetTheme(ThemePreference),
    ToggleAnimations,
    CheckForUpdates,
    InsertSnippet { trigger: String, body: String },
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub id: String,
    pub section: PaletteSection,
    pub title: String,
    pub subtitle: Option<String>,
    pub badge: Option<String>,
    pub shortcut: Option<&'static str>,
    pub icon: IconName,
    pub icon_tint: Option<Hsla>,
    pub enabled: bool,
    pub is_current: bool,
    pub keywords: String,
    pub action: PaletteAction,
}

#[derive(Debug, Clone)]
pub struct PaletteTabSummary {
    pub id: String,
    pub title: String,
    pub database: Option<String>,
    pub is_active: bool,
    pub is_pinned: bool,
}

#[derive(Debug, Clone)]
pub struct PaletteSpaceSummary {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: Option<IconName>,
    pub provider_label: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct PaletteSnippetSummary {
    pub id: String,
    pub trigger: String,
    pub name: String,
    pub category: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct PaletteSnapshot {
    pub space_color: Hsla,
    pub connection_state: ConnectionState,
    pub databases: Vec<DatabaseInfo>,
    pub current_db: Option<String>,
    pub rail_open: bool,
    pub schema_pane_open: bool,
    pub notes_pane_open: bool,
    pub has_results: bool,
    pub results_visible: bool,
    pub is_running: bool,
    pub is_dark: bool,
    pub animations_enabled: bool,
    pub active_tab_pinned: bool,
    pub active_tab_popped_out: bool,
    pub has_active_tab: bool,
    pub can_group_by_db: bool,
    pub can_undo_grouping: bool,
    pub has_archived_tabs: bool,
    pub tabs: Vec<PaletteTabSummary>,
    pub spaces: Vec<PaletteSpaceSummary>,
    pub snippets: Vec<PaletteSnippetSummary>,
}

pub fn parse_query_scope(scope: PaletteScope, raw_query: &str) -> (PaletteScope, &str) {
    let trimmed = raw_query.trim();
    if let Some(rest) = trimmed.strip_prefix('>') {
        (PaletteScope::Commands, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('@') {
        (PaletteScope::Databases, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('/') {
        (PaletteScope::Snippets, rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('#') {
        (PaletteScope::Tabs, rest.trim())
    } else {
        (scope, trimmed)
    }
}

pub fn expand_snippet_body(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            if body[i..].starts_with("${cursor}") {
                i += "${cursor}".len();
                continue;
            }
            if i + 1 < bytes.len()
                && bytes[i + 1] == b'{'
                && let Some(close_rel) = body[i + 2..].find('}')
            {
                let inner = &body[i + 2..i + 2 + close_rel];
                if let Some((_, default_val)) = inner.split_once(':') {
                    out.push_str(default_val);
                }
                i = i + 2 + close_rel + 1;
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
        }
        let ch = body[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn fuzzy_subsequence_score(query: &str, haystack: &str) -> Option<i32> {
    let mut q_chars = query.chars().peekable();
    let mut matched = 0i32;
    let mut streak = 0i32;
    let mut bonus = 0i32;
    let mut prev_sep = true;
    for ch in haystack.chars() {
        if let Some(&q) = q_chars.peek() {
            if ch == q {
                q_chars.next();
                matched += 1;
                streak += 1;
                bonus += streak * 4;
                if prev_sep {
                    bonus += 12;
                }
            } else {
                streak = 0;
            }
        }
        prev_sep = !ch.is_alphanumeric();
    }
    if q_chars.peek().is_none() && matched > 0 {
        Some(140 + bonus.min(120))
    } else {
        None
    }
}

fn score_item(query_lower: &str, item: &PaletteItem) -> Option<i32> {
    if query_lower.is_empty() {
        return Some(100);
    }
    let title_lower = item.title.to_ascii_lowercase();
    let sub_lower = item
        .subtitle
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let kw_lower = item.keywords.to_ascii_lowercase();

    if title_lower == query_lower {
        return Some(1000);
    }
    if title_lower.starts_with(query_lower) {
        return Some(780);
    }
    if title_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(query_lower))
    {
        return Some(620);
    }
    if title_lower.contains(query_lower) {
        return Some(480);
    }

    let tokens: Vec<&str> = query_lower.split_whitespace().collect();
    if tokens.len() > 1 {
        let combined = format!("{title_lower} {sub_lower} {kw_lower}");
        if tokens.iter().all(|tok| combined.contains(tok)) {
            return Some(380);
        }
    }

    if sub_lower.contains(query_lower) {
        return Some(280);
    }
    if kw_lower.contains(query_lower) {
        return Some(240);
    }
    fuzzy_subsequence_score(query_lower, &title_lower)
}

fn build_new_tab_db_items(snapshot: &PaletteSnapshot) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    let is_connected = snapshot.connection_state == ConnectionState::Connected;

    if is_connected && !snapshot.databases.is_empty() {
        for db in &snapshot.databases {
            let is_current = snapshot
                .current_db
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&db.name));
            items.push(PaletteItem {
                id: format!("new-tab-db-{}", db.name),
                section: PaletteSection::NewTabDatabases,
                title: db.name.clone(),
                subtitle: Some(if db.is_accessible {
                    "Open new query tab".to_string()
                } else {
                    "No access".to_string()
                }),
                badge: if !db.is_accessible {
                    Some("No access".to_string())
                } else if is_current {
                    Some("Current".to_string())
                } else {
                    None
                },
                shortcut: None,
                icon: IconName::Database,
                icon_tint: db.is_accessible.then_some(snapshot.space_color),
                enabled: db.is_accessible,
                is_current,
                keywords: format!("database db new tab open {}", db.name),
                action: PaletteAction::NewTabForDatabase(Some(db.name.clone())),
            });
        }
    } else {
        items.push(PaletteItem {
            id: "new-tab-default".to_string(),
            section: PaletteSection::NewTabDatabases,
            title: "New Query Tab".to_string(),
            subtitle: snapshot
                .current_db
                .as_ref()
                .map(|db| format!("Using {db}"))
                .or_else(|| Some("Open an empty SQL tab".to_string())),
            badge: None,
            shortcut: Some("Ctrl+T"),
            icon: IconName::Plus,
            icon_tint: Some(snapshot.space_color),
            enabled: true,
            is_current: true,
            keywords: "new tab query sql blank create".to_string(),
            action: PaletteAction::NewTabForDatabase(snapshot.current_db.clone()),
        });
    }

    items
}

fn build_switch_db_items(snapshot: &PaletteSnapshot) -> Vec<PaletteItem> {
    if snapshot.connection_state != ConnectionState::Connected || snapshot.databases.len() <= 1 {
        return Vec::new();
    }
    snapshot
        .databases
        .iter()
        .filter(|db| db.is_accessible)
        .map(|db| {
            let is_current = snapshot
                .current_db
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&db.name));
            PaletteItem {
                id: format!("switch-db-{}", db.name),
                section: PaletteSection::SwitchDatabase,
                title: format!("Use database {}", db.name),
                subtitle: Some("Switch active tab's database".to_string()),
                badge: is_current.then(|| "Current".to_string()),
                shortcut: None,
                icon: IconName::Database,
                icon_tint: Some(snapshot.space_color),
                enabled: true,
                is_current: false,
                keywords: format!("switch database use change db {}", db.name),
                action: PaletteAction::SwitchTabDatabase(db.name.clone()),
            }
        })
        .collect()
}

fn build_command_items(snapshot: &PaletteSnapshot, section: PaletteSection) -> Vec<PaletteItem> {
    let mut items = Vec::new();

    items.push(PaletteItem {
        id: "cmd-toggle-rail".to_string(),
        section,
        title: if snapshot.rail_open {
            "Hide Sidebar".to_string()
        } else {
            "Show Sidebar".to_string()
        },
        subtitle: Some("Toggle left navigation sidebar".to_string()),
        badge: None,
        shortcut: Some("Ctrl+B"),
        icon: if snapshot.rail_open {
            IconName::PanelLeftClose
        } else {
            IconName::PanelLeftOpen
        },
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "sidebar nav bar rail panel hide show toggle left".to_string(),
        action: PaletteAction::ToggleRail,
    });

    items.push(PaletteItem {
        id: "cmd-toggle-results".to_string(),
        section,
        title: if snapshot.results_visible {
            "Hide Results Pane".to_string()
        } else {
            "Show Results Pane".to_string()
        },
        subtitle: Some(if snapshot.has_results {
            "Toggle bottom query results panel".to_string()
        } else {
            "Run a query first to inspect results".to_string()
        }),
        badge: None,
        shortcut: Some("Ctrl+J"),
        icon: if snapshot.results_visible {
            IconName::PanelBottomClose
        } else {
            IconName::PanelBottomOpen
        },
        icon_tint: None,
        enabled: snapshot.has_results,
        is_current: false,
        keywords: "results pane grid table output bottom hide show toggle".to_string(),
        action: PaletteAction::ToggleResultsPane,
    });

    items.push(PaletteItem {
        id: "cmd-toggle-schema".to_string(),
        section,
        title: if snapshot.schema_pane_open {
            "Hide Schema Explorer".to_string()
        } else {
            "Show Schema Explorer".to_string()
        },
        subtitle: Some("Browse tables, views, procedures, and functions".to_string()),
        badge: None,
        shortcut: Some("Ctrl+Shift+E"),
        icon: IconName::Table2,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "schema explorer tables views procedures functions routines columns drawer peek hide show toggle".to_string(),
        action: PaletteAction::ToggleSchemaPane,
    });

    items.push(PaletteItem {
        id: "cmd-refresh-schema".to_string(),
        section,
        title: "Refresh Schema".to_string(),
        subtitle: Some("Reload tables, views, procedures, and functions".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::RefreshCw,
        icon_tint: None,
        enabled: snapshot.connection_state == ConnectionState::Connected,
        is_current: false,
        keywords: "refresh reload schema tables views procedures functions sync".to_string(),
        action: PaletteAction::RefreshSchema,
    });

    items.push(PaletteItem {
        id: "cmd-toggle-notes".to_string(),
        section,
        title: if snapshot.notes_pane_open {
            "Hide Notes Pane".to_string()
        } else {
            "Show Notes Pane".to_string()
        },
        subtitle: Some("Toggle statement-anchored query notes".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::MessageSquare,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "notes annotations comments pane drawer hide show toggle".to_string(),
        action: PaletteAction::ToggleNotesPane,
    });

    if snapshot.is_running {
        items.push(PaletteItem {
            id: "cmd-cancel-query".to_string(),
            section,
            title: "Cancel Running Query".to_string(),
            subtitle: Some("Stop active execution".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Square,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "stop cancel abort query execute".to_string(),
            action: PaletteAction::CancelQuery,
        });
    } else {
        items.push(PaletteItem {
            id: "cmd-run-stmt".to_string(),
            section,
            title: "Run Statement at Caret".to_string(),
            subtitle: Some("Execute current SQL statement".to_string()),
            badge: None,
            shortcut: Some("Ctrl+Enter"),
            icon: IconName::Play,
            icon_tint: None,
            enabled: snapshot.has_active_tab,
            is_current: false,
            keywords: "run execute query statement sql".to_string(),
            action: PaletteAction::RunStatement,
        });

        items.push(PaletteItem {
            id: "cmd-run-new-result".to_string(),
            section,
            title: "Run Statement in New Result Tab".to_string(),
            subtitle: Some("Keep existing result tabs side by side".to_string()),
            badge: None,
            shortcut: Some("Ctrl+\\"),
            icon: IconName::Play,
            icon_tint: None,
            enabled: snapshot.has_active_tab,
            is_current: false,
            keywords: "run execute query new result tab compare".to_string(),
            action: PaletteAction::RunStatementNewResult,
        });

        items.push(PaletteItem {
            id: "cmd-run-all".to_string(),
            section,
            title: "Run Entire Script".to_string(),
            subtitle: Some("Execute every statement in the tab".to_string()),
            badge: None,
            shortcut: Some("F5"),
            icon: IconName::FastForward,
            icon_tint: None,
            enabled: snapshot.has_active_tab,
            is_current: false,
            keywords: "run all execute script f5".to_string(),
            action: PaletteAction::RunAll,
        });
    }

    items.push(PaletteItem {
        id: "cmd-new-note".to_string(),
        section,
        title: "New Note at Caret".to_string(),
        subtitle: Some("Attach a note to the selected statement".to_string()),
        badge: None,
        shortcut: Some("Ctrl+Alt+N"),
        icon: IconName::MessageSquare,
        icon_tint: None,
        enabled: snapshot.has_active_tab,
        is_current: false,
        keywords: "note add create annotation caret".to_string(),
        action: PaletteAction::NewNoteAtCaret,
    });

    if snapshot.has_results {
        items.push(PaletteItem {
            id: "cmd-copy-tsv".to_string(),
            section,
            title: "Copy Active Results as TSV".to_string(),
            subtitle: Some("Copy current result grid to clipboard".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Copy,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "copy export tsv clipboard results grid".to_string(),
            action: PaletteAction::CopyResultsTsv,
        });
    }

    items.push(PaletteItem {
        id: "cmd-new-query-tab".to_string(),
        section,
        title: "New Query Tab".to_string(),
        subtitle: Some("Create an empty tab in the current database".to_string()),
        badge: None,
        shortcut: Some("Ctrl+T"),
        icon: IconName::Plus,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "new tab query create blank".to_string(),
        action: PaletteAction::NewTabForDatabase(snapshot.current_db.clone()),
    });

    if snapshot.has_active_tab {
        items.push(PaletteItem {
            id: "cmd-rename-tab".to_string(),
            section,
            title: "Rename Current Tab".to_string(),
            subtitle: Some("Edit the active tab title inline".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Pencil,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "rename tab title edit".to_string(),
            action: PaletteAction::RenameCurrentTab,
        });

        items.push(PaletteItem {
            id: "cmd-pin-tab".to_string(),
            section,
            title: if snapshot.active_tab_pinned {
                "Unpin Current Tab".to_string()
            } else {
                "Pin Current Tab".to_string()
            },
            subtitle: Some("Keep tab in the top pinned section".to_string()),
            badge: None,
            shortcut: None,
            icon: if snapshot.active_tab_pinned {
                IconName::PinOff
            } else {
                IconName::Pin
            },
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "pin unpin favorite tab".to_string(),
            action: PaletteAction::TogglePinCurrentTab,
        });

        items.push(PaletteItem {
            id: "cmd-popout-tab".to_string(),
            section,
            title: if snapshot.active_tab_popped_out {
                "Dock Current Tab Back".to_string()
            } else {
                "Pop Out Current Tab".to_string()
            },
            subtitle: Some(if snapshot.active_tab_popped_out {
                "Bring the popped-out window back into the main workspace".to_string()
            } else {
                "Open the active query tab in its own window".to_string()
            }),
            badge: None,
            shortcut: None,
            icon: if snapshot.active_tab_popped_out {
                IconName::SquareArrowDownLeft
            } else {
                IconName::SquareArrowOutUpRight
            },
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "pop out popout detach separate window dock back tab".to_string(),
            action: PaletteAction::PopOutOrDockCurrentTab,
        });

        items.push(PaletteItem {
            id: "cmd-close-tab".to_string(),
            section,
            title: "Close / Archive Current Tab".to_string(),
            subtitle: Some("Move active tab to archive".to_string()),
            badge: None,
            shortcut: Some("Ctrl+W"),
            icon: IconName::X,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "close archive tab remove".to_string(),
            action: PaletteAction::CloseCurrentTab,
        });

        items.push(PaletteItem {
            id: "cmd-next-tab".to_string(),
            section,
            title: "Next Tab".to_string(),
            subtitle: None,
            badge: None,
            shortcut: Some("Ctrl+Tab"),
            icon: IconName::ChevronRight,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "next tab switch cycle".to_string(),
            action: PaletteAction::NextTab,
        });

        items.push(PaletteItem {
            id: "cmd-prev-tab".to_string(),
            section,
            title: "Previous Tab".to_string(),
            subtitle: None,
            badge: None,
            shortcut: Some("Ctrl+Shift+Tab"),
            icon: IconName::ChevronLeft,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "previous prev tab switch cycle".to_string(),
            action: PaletteAction::PrevTab,
        });
    }

    if snapshot.can_group_by_db {
        items.push(PaletteItem {
            id: "cmd-group-by-db".to_string(),
            section,
            title: "Group Tabs by Database".to_string(),
            subtitle: Some("Organize unpinned tabs into database folders".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Layers,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "group folder organize tidy tabs database".to_string(),
            action: PaletteAction::GroupTabsByDatabase,
        });
    }

    if snapshot.can_undo_grouping {
        items.push(PaletteItem {
            id: "cmd-undo-group".to_string(),
            section,
            title: "Undo Tab Grouping".to_string(),
            subtitle: Some("Ungroup the most recent database folders".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Undo2,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "undo ungroup folder tabs".to_string(),
            action: PaletteAction::UndoGrouping,
        });
    }

    match snapshot.connection_state {
        ConnectionState::Connected => {
            items.push(PaletteItem {
                id: "cmd-disconnect".to_string(),
                section,
                title: "Disconnect Active Workspace".to_string(),
                subtitle: Some("Close server connection".to_string()),
                badge: None,
                shortcut: None,
                icon: IconName::Power,
                icon_tint: None,
                enabled: true,
                is_current: false,
                keywords: "disconnect server workspace close connection".to_string(),
                action: PaletteAction::DisconnectActiveSpace,
            });
        }
        ConnectionState::Connecting => {}
        ConnectionState::Disconnected | ConnectionState::Faulted => {
            items.push(PaletteItem {
                id: "cmd-connect".to_string(),
                section,
                title: "Connect Active Workspace".to_string(),
                subtitle: Some("Open database server connection".to_string()),
                badge: None,
                shortcut: None,
                icon: IconName::Power,
                icon_tint: Some(snapshot.space_color),
                enabled: true,
                is_current: false,
                keywords: "connect server workspace database".to_string(),
                action: PaletteAction::ConnectActiveSpace,
            });
        }
    }

    items.push(PaletteItem {
        id: "cmd-conn-settings".to_string(),
        section,
        title: "Workspace Connection Settings…".to_string(),
        subtitle: Some("Edit server, credentials, icon, and space color".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::Server,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "connection settings workspace color icon credentials host".to_string(),
        action: PaletteAction::OpenConnectionSettings,
    });

    items.push(PaletteItem {
        id: "cmd-new-workspace".to_string(),
        section,
        title: "New Workspace".to_string(),
        subtitle: Some("Create a new connection space".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::Plus,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "new workspace space connection server".to_string(),
        action: PaletteAction::CreateWorkspace,
    });

    items.push(PaletteItem {
        id: "cmd-toggle-theme".to_string(),
        section,
        title: if snapshot.is_dark {
            "Switch to Light Theme".to_string()
        } else {
            "Switch to Dark Theme".to_string()
        },
        subtitle: Some("Toggle appearance between dark and light".to_string()),
        badge: None,
        shortcut: Some("Ctrl+Shift+L"),
        icon: if snapshot.is_dark {
            IconName::Sun
        } else {
            IconName::Moon
        },
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "theme dark light mode appearance toggle".to_string(),
        action: PaletteAction::ToggleTheme,
    });

    items.push(PaletteItem {
        id: "cmd-system-theme".to_string(),
        section,
        title: "Use System Theme".to_string(),
        subtitle: Some("Match Windows light or dark mode automatically".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::SunMoon,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "theme system auto windows appearance".to_string(),
        action: PaletteAction::SetTheme(ThemePreference::System),
    });

    items.push(PaletteItem {
        id: "cmd-toggle-animations".to_string(),
        section,
        title: if snapshot.animations_enabled {
            "Disable UI Animations".to_string()
        } else {
            "Enable UI Animations".to_string()
        },
        subtitle: Some("Toggle subtle motion transitions".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::Sparkles,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "animations motion reduce transitions toggle".to_string(),
        action: PaletteAction::ToggleAnimations,
    });

    items.push(PaletteItem {
        id: "cmd-check-updates".to_string(),
        section,
        title: "Check for Updates".to_string(),
        subtitle: Some("Look for a newer Larik SQL Studio release".to_string()),
        badge: None,
        shortcut: None,
        icon: IconName::RefreshCw,
        icon_tint: None,
        enabled: true,
        is_current: false,
        keywords: "update version release check".to_string(),
        action: PaletteAction::CheckForUpdates,
    });

    items
}

fn build_settings_items(snapshot: &PaletteSnapshot) -> Vec<PaletteItem> {
    vec![
        PaletteItem {
            id: "nav-settings".to_string(),
            section: PaletteSection::Settings,
            title: "Open Settings".to_string(),
            subtitle: Some("Appearance, Snippets, AI Agents & Updates".to_string()),
            badge: None,
            shortcut: Some("Ctrl+,"),
            icon: IconName::Settings,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "settings preferences options config".to_string(),
            action: PaletteAction::OpenSettingsSection(SettingsSection::Appearance),
        },
        PaletteItem {
            id: "nav-settings-snippets".to_string(),
            section: PaletteSection::Settings,
            title: "Settings: Snippets".to_string(),
            subtitle: Some("Create, edit, or toggle SQL snippets".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Braces,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "snippets templates manage settings sql".to_string(),
            action: PaletteAction::OpenSettingsSection(SettingsSection::Snippets),
        },
        PaletteItem {
            id: "nav-settings-appearance".to_string(),
            section: PaletteSection::Settings,
            title: "Settings: Appearance".to_string(),
            subtitle: Some("Theme mode and UI animations".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Palette,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "appearance theme dark light animations settings".to_string(),
            action: PaletteAction::OpenSettingsSection(SettingsSection::Appearance),
        },
        PaletteItem {
            id: "nav-settings-agents".to_string(),
            section: PaletteSection::Settings,
            title: "Settings: AI Agents (MCP)".to_string(),
            subtitle: Some("Configure MCP clients and agent access".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Cpu,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "ai agents mcp claude codex cursor settings".to_string(),
            action: PaletteAction::OpenSettingsSection(SettingsSection::AiAgents),
        },
        PaletteItem {
            id: "nav-settings-updates".to_string(),
            section: PaletteSection::Settings,
            title: "Settings: Updates".to_string(),
            subtitle: Some("Auto-update check preferences".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::RefreshCw,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "updates version release settings".to_string(),
            action: PaletteAction::OpenSettingsSection(SettingsSection::Updates),
        },
        PaletteItem {
            id: "nav-settings-about".to_string(),
            section: PaletteSection::Settings,
            title: "Settings: About".to_string(),
            subtitle: Some("App version, data path, and providers".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Info,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "about version info database path settings".to_string(),
            action: PaletteAction::OpenSettingsSection(SettingsSection::About),
        },
        PaletteItem {
            id: "nav-history-runs".to_string(),
            section: PaletteSection::Settings,
            title: "Open Query History".to_string(),
            subtitle: Some("Review previously executed SQL queries".to_string()),
            badge: None,
            shortcut: Some("Ctrl+Shift+H"),
            icon: IconName::Clock,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "history runs log past queries".to_string(),
            action: PaletteAction::OpenHistory(HistorySegment::Runs),
        },
        PaletteItem {
            id: "nav-history-archived".to_string(),
            section: PaletteSection::Settings,
            title: "Open Archived Tabs".to_string(),
            subtitle: Some(if snapshot.has_archived_tabs {
                "Restore recently closed or auto-archived tabs".to_string()
            } else {
                "View archived tabs and retention settings".to_string()
            }),
            badge: None,
            shortcut: None,
            icon: IconName::Archive,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "archive archived closed tabs restore history".to_string(),
            action: PaletteAction::OpenHistory(HistorySegment::Archived),
        },
        PaletteItem {
            id: "nav-manage-workspaces".to_string(),
            section: PaletteSection::Settings,
            title: "Manage Workspaces".to_string(),
            subtitle: Some("Reorder, hide, edit, or delete workspaces".to_string()),
            badge: None,
            shortcut: None,
            icon: IconName::Folder,
            icon_tint: None,
            enabled: true,
            is_current: false,
            keywords: "manage workspaces spaces connections organize".to_string(),
            action: PaletteAction::OpenManageWorkspaces,
        },
    ]
}

fn build_workspace_items(snapshot: &PaletteSnapshot) -> Vec<PaletteItem> {
    snapshot
        .spaces
        .iter()
        .map(|sp| {
            let color = parse_hex_color(&sp.color);
            PaletteItem {
                id: format!("space-{}", sp.id),
                section: PaletteSection::Workspaces,
                title: sp.name.clone(),
                subtitle: Some(sp.provider_label.clone()),
                badge: sp.is_active.then(|| "Active".to_string()),
                shortcut: None,
                icon: sp.icon.unwrap_or(IconName::Server),
                icon_tint: Some(color),
                enabled: true,
                is_current: false,
                keywords: format!("workspace space switch {} {}", sp.name, sp.provider_label),
                action: PaletteAction::SwitchSpace(sp.id.clone()),
            }
        })
        .collect()
}

fn build_tab_items(snapshot: &PaletteSnapshot) -> Vec<PaletteItem> {
    snapshot
        .tabs
        .iter()
        .map(|tab| PaletteItem {
            id: format!("tab-{}", tab.id),
            section: PaletteSection::OpenTabs,
            title: tab.title.clone(),
            subtitle: tab.database.clone(),
            badge: if tab.is_active {
                Some("Open".to_string())
            } else if tab.is_pinned {
                Some("Pinned".to_string())
            } else {
                None
            },
            shortcut: None,
            icon: IconName::FileCode,
            icon_tint: tab.is_active.then_some(snapshot.space_color),
            enabled: true,
            is_current: false,
            keywords: format!(
                "tab switch jump {} {}",
                tab.title,
                tab.database.as_deref().unwrap_or("")
            ),
            action: PaletteAction::SwitchTab(tab.id.clone()),
        })
        .collect()
}

fn build_snippet_items(snapshot: &PaletteSnapshot) -> Vec<PaletteItem> {
    snapshot
        .snippets
        .iter()
        .map(|sn| PaletteItem {
            id: format!("snippet-{}", sn.id),
            section: PaletteSection::Snippets,
            title: sn.name.clone(),
            subtitle: Some(format!("Insert snippet · {}", sn.trigger)),
            badge: Some(sn.category.clone()),
            shortcut: None,
            icon: IconName::Braces,
            icon_tint: None,
            enabled: snapshot.has_active_tab,
            is_current: false,
            keywords: format!("snippet insert {} {} {}", sn.trigger, sn.name, sn.category),
            action: PaletteAction::InsertSnippet {
                trigger: sn.trigger.clone(),
                body: sn.body.clone(),
            },
        })
        .collect()
}

pub fn build_palette_items(
    snapshot: &PaletteSnapshot,
    mode: CommandPaletteMode,
    scope: PaletteScope,
    raw_query: &str,
) -> Vec<PaletteItem> {
    let (effective_scope, query_trimmed) = parse_query_scope(scope, raw_query);
    let query_lower = query_trimmed.to_ascii_lowercase();

    let mut candidates = Vec::new();

    if query_lower.is_empty() && effective_scope == PaletteScope::All {
        match mode {
            CommandPaletteMode::NewTab => {
                candidates.extend(build_new_tab_db_items(snapshot));
                let quick_ids = [
                    "cmd-toggle-rail",
                    "cmd-toggle-results",
                    "cmd-toggle-schema",
                    "cmd-toggle-theme",
                ];
                for item in build_command_items(snapshot, PaletteSection::QuickActions) {
                    if quick_ids.contains(&item.id.as_str()) {
                        candidates.push(item);
                    }
                }
                let quick_nav = ["nav-settings", "nav-settings-snippets", "nav-history-runs"];
                for mut item in build_settings_items(snapshot) {
                    if quick_nav.contains(&item.id.as_str()) {
                        item.section = PaletteSection::QuickActions;
                        candidates.push(item);
                    }
                }
                candidates.extend(build_workspace_items(snapshot));
                return candidates;
            }
            CommandPaletteMode::Commands => {
                candidates.extend(build_command_items(snapshot, PaletteSection::Commands));
                candidates.extend(build_settings_items(snapshot));
                candidates.extend(build_workspace_items(snapshot));
                candidates.extend(build_new_tab_db_items(snapshot));
                candidates.extend(build_tab_items(snapshot));
                candidates.extend(build_snippet_items(snapshot));
                return candidates;
            }
        }
    }

    match effective_scope {
        PaletteScope::All => {
            if mode == CommandPaletteMode::NewTab {
                candidates.extend(build_new_tab_db_items(snapshot));
                candidates.extend(build_command_items(snapshot, PaletteSection::Commands));
                candidates.extend(build_settings_items(snapshot));
                candidates.extend(build_workspace_items(snapshot));
                candidates.extend(build_tab_items(snapshot));
                candidates.extend(build_snippet_items(snapshot));
                candidates.extend(build_switch_db_items(snapshot));
            } else {
                candidates.extend(build_command_items(snapshot, PaletteSection::Commands));
                candidates.extend(build_settings_items(snapshot));
                candidates.extend(build_workspace_items(snapshot));
                candidates.extend(build_new_tab_db_items(snapshot));
                candidates.extend(build_switch_db_items(snapshot));
                candidates.extend(build_tab_items(snapshot));
                candidates.extend(build_snippet_items(snapshot));
            }
        }
        PaletteScope::Databases => {
            candidates.extend(build_new_tab_db_items(snapshot));
            candidates.extend(build_switch_db_items(snapshot));
        }
        PaletteScope::Commands => {
            candidates.extend(build_command_items(snapshot, PaletteSection::Commands));
            candidates.extend(build_settings_items(snapshot));
        }
        PaletteScope::Snippets => {
            candidates.extend(build_snippet_items(snapshot));
            for item in build_settings_items(snapshot) {
                if item.id == "nav-settings-snippets" {
                    candidates.push(item);
                }
            }
        }
        PaletteScope::Tabs => {
            candidates.extend(build_tab_items(snapshot));
            candidates.extend(build_workspace_items(snapshot));
        }
    }

    if query_lower.is_empty() {
        return candidates;
    }

    let mut scored: Vec<(i32, usize, PaletteItem)> = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let mut score = score_item(&query_lower, &item)?;
            if mode == CommandPaletteMode::NewTab
                && item.section == PaletteSection::NewTabDatabases
                && item.enabled
            {
                score += 40;
            }
            if !item.enabled {
                score -= 200;
            }
            Some((score, idx, item))
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut section_order: Vec<PaletteSection> = Vec::new();
    for (_, _, item) in &scored {
        if !section_order.contains(&item.section) {
            section_order.push(item.section);
        }
    }

    let mut grouped = Vec::with_capacity(scored.len());
    for section in section_order {
        for (_, _, item) in &scored {
            if item.section == section {
                grouped.push(item.clone());
            }
        }
    }
    grouped
}

pub fn initial_palette_selection(
    items: &[PaletteItem],
    mode: CommandPaletteMode,
    query_lower: &str,
) -> Option<usize> {
    if query_lower.is_empty()
        && mode == CommandPaletteMode::NewTab
        && let Some(ix) = items
            .iter()
            .position(|it| it.enabled && it.section == PaletteSection::NewTabDatabases && it.is_current)
    {
        return Some(ix);
    }
    items.iter().position(|it| it.enabled)
}

pub fn resolve_palette_selection(
    items: &[PaletteItem],
    stored: Option<usize>,
    mode: CommandPaletteMode,
    query_lower: &str,
) -> Option<usize> {
    if let Some(ix) = stored
        && items.get(ix).is_some_and(|it| it.enabled)
    {
        return Some(ix);
    }
    initial_palette_selection(items, mode, query_lower)
}

pub fn child_index_for_item(items: &[PaletteItem], item_index: usize) -> usize {
    let mut headers = 0usize;
    let mut last_section: Option<PaletteSection> = None;
    for item in items.iter().take(item_index + 1) {
        if last_section != Some(item.section) {
            headers += 1;
            last_section = Some(item.section);
        }
    }
    item_index + headers
}

pub fn step_palette_selection(
    items: &[PaletteItem],
    current: Option<usize>,
    delta: isize,
) -> Option<usize> {
    let len = items.len();
    if len == 0 {
        return None;
    }

    let start = match current {
        Some(ix) if ix < len => ix,
        _ => {
            if delta >= 0 {
                len - 1
            } else {
                0
            }
        }
    };

    let mut next = start;
    for _ in 0..len {
        next = (next as isize + delta).rem_euclid(len as isize) as usize;
        if items[next].enabled {
            return Some(next);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn render_command_palette(
    input: Option<&Entity<InputState>>,
    scroll_handle: &ScrollHandle,
    mode: CommandPaletteMode,
    active_scope: PaletteScope,
    effective_scope: PaletteScope,
    items: &[PaletteItem],
    selected_ix: Option<usize>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<StudioView>,
) -> AnyElement {
    let enabled_count = items.iter().filter(|it| it.enabled).count();

    div()
        .id("command-palette-backdrop")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, if arc.is_dark { 0.46 } else { 0.24 }))
        .flex()
        .items_start()
        .justify_center()
        .pt(px(86.0))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.close_command_palette(Some(window), cx);
            }),
        )
        .child(animate_card_enter(
            v_flex()
                .id("command-palette-card")
                .w(px(580.0))
                .max_h(px(492.0))
                .rounded(px(16.0))
                .bg(arc.palette_bg)
                .border_1()
                .border_color(arc.palette_border)
                .shadow_2xl()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    h_flex()
                        .h(px(54.0))
                        .px(px(18.0))
                        .gap(px(12.0))
                        .items_center()
                        .border_b_1()
                        .border_color(arc.chrome_divider)
                        .child(
                            Icon::new(if mode == CommandPaletteMode::NewTab {
                                IconName::Search
                            } else {
                                IconName::Command
                            })
                            .size(px(17.0))
                            .text_color(arc.space_accent),
                        )
                        .child(if let Some(input) = input {
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(input).appearance(false))
                                .into_any_element()
                        } else {
                            div().flex_1().into_any_element()
                        })
                        .child(
                            div()
                                .id("command-palette-esc")
                                .px(px(7.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(arc.palette_kbd_bg)
                                .text_size(px(10.5))
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(palette.text_muted)
                                .cursor_pointer()
                                .hover(|s| s.text_color(palette.text_primary))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_command_palette(Some(window), cx);
                                }))
                                .child("Esc"),
                        ),
                )
                .child(
                    h_flex()
                        .px(px(14.0))
                        .py(px(8.0))
                        .gap(px(5.0))
                        .items_center()
                        .border_b_1()
                        .border_color(palette.hairline_subtle)
                        .children(PaletteScope::ALL.iter().copied().map(|scope| {
                            let is_active = effective_scope == scope;
                            let is_manual = active_scope == scope;
                            h_flex()
                                .id(SharedString::from(format!("palette-scope-{}", scope.label())))
                                .px(px(9.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .gap(px(4.0))
                                .items_center()
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .font_weight(if is_active {
                                    gpui_kit::FontWeight::SEMIBOLD
                                } else {
                                    gpui_kit::FontWeight::MEDIUM
                                })
                                .when(is_active, |el| {
                                    el.bg(arc.space_accent_soft).text_color(arc.space_accent)
                                })
                                .when(!is_active, |el| {
                                    el.text_color(palette.text_muted)
                                        .hover(|s| s.bg(arc.palette_surface).text_color(palette.text_primary))
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let target = if is_manual && scope != PaletteScope::All {
                                        PaletteScope::All
                                    } else {
                                        scope
                                    };
                                    this.set_command_palette_scope(target, window, cx);
                                }))
                                .when_some(scope.prefix_hint(), |row, hint| {
                                    row.child(
                                        div()
                                            .text_size(px(10.5))
                                            .opacity(0.65)
                                            .child(hint),
                                    )
                                })
                                .child(scope.label())
                        })),
                )
                .child(
                    v_flex()
                        .id("command-palette-list")
                        .flex_1()
                        .min_h(px(120.0))
                        .max_h(px(352.0))
                        .overflow_y_scroll()
                        .track_scroll(scroll_handle)
                        .px(px(10.0))
                        .py(px(8.0))
                        .gap(px(2.0))
                        .when(items.is_empty(), |el| {
                            el.child(
                                v_flex()
                                    .py(px(32.0))
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .child(
                                        Icon::new(IconName::Search)
                                            .size(px(18.0))
                                            .text_color(palette.text_muted),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(palette.text_muted)
                                            .child("No matching commands, databases, or snippets."),
                                    ),
                            )
                        })
                        .when(!items.is_empty(), |el| {
                            let mut children: Vec<AnyElement> = Vec::with_capacity(items.len() + 6);
                            let mut last_section: Option<PaletteSection> = None;

                            for (ix, item) in items.iter().enumerate() {
                                if last_section != Some(item.section) {
                                    let top_pad = if last_section.is_some() {
                                        px(8.0)
                                    } else {
                                        px(2.0)
                                    };
                                    children.push(
                                        div()
                                            .px(px(10.0))
                                            .pt(top_pad)
                                            .pb(px(4.0))
                                            .text_size(px(10.0))
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(palette.text_muted)
                                            .child(item.section.heading())
                                            .into_any_element(),
                                    );
                                    last_section = Some(item.section);
                                }

                                let is_selected = item.enabled && selected_ix == Some(ix);
                                let action = item.action.clone();
                                let enabled = item.enabled;
                                let icon_color = if !enabled {
                                    palette.text_muted.opacity(0.42)
                                } else if let Some(tint) = item.icon_tint {
                                    tint
                                } else if is_selected {
                                    arc.space_accent
                                } else {
                                    palette.text_secondary
                                };

                                children.push(
                                    h_flex()
                                        .id(SharedString::from(format!("cmd-item-{}", item.id)))
                                        .h(px(38.0))
                                        .px(px(10.0))
                                        .rounded(px(10.0))
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .when(is_selected, |row| {
                                            row.bg(arc.palette_selected_bg)
                                        })
                                        .when(enabled && !is_selected, |row| {
                                            row.cursor_pointer()
                                                .hover(|s| s.bg(arc.palette_surface))
                                        })
                                        .when(enabled, |row| {
                                            row.cursor_pointer().on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.execute_palette_action(
                                                        action.clone(),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            ))
                                        })
                                        .child(
                                            h_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .size(px(24.0))
                                                        .flex_shrink_0()
                                                        .rounded(px(7.0))
                                                        .bg(if is_selected {
                                                            arc.space_accent_soft
                                                        } else {
                                                            arc.palette_surface
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            Icon::new(item.icon)
                                                                .size(px(13.5))
                                                                .text_color(icon_color),
                                                        ),
                                                )
                                                .child(
                                                    h_flex()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .items_baseline()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(if is_selected {
                                                                    gpui_kit::FontWeight::SEMIBOLD
                                                                } else {
                                                                    gpui_kit::FontWeight::MEDIUM
                                                                })
                                                                .text_color(if enabled {
                                                                    palette.text_primary
                                                                } else {
                                                                    palette.text_muted.opacity(0.5)
                                                                })
                                                                .truncate()
                                                                .child(item.title.clone()),
                                                        )
                                                        .when_some(
                                                            item.subtitle.clone(),
                                                            |row, sub| {
                                                                row.child(
                                                                    div()
                                                                        .text_size(px(11.5))
                                                                        .text_color(
                                                                            palette.text_muted,
                                                                        )
                                                                        .truncate()
                                                                        .child(sub),
                                                                )
                                                            },
                                                        ),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap(px(6.0))
                                                .when_some(item.badge.clone(), |row, badge| {
                                                    let is_highlight = item.is_current
                                                        || badge == "Active"
                                                        || badge == "Current";
                                                    row.child(
                                                        div()
                                                            .px(px(7.0))
                                                            .py(px(2.0))
                                                            .rounded(px(6.0))
                                                            .bg(if is_highlight {
                                                                arc.space_accent_soft
                                                            } else {
                                                                arc.palette_surface
                                                            })
                                                            .text_size(px(10.5))
                                                            .font_weight(
                                                                gpui_kit::FontWeight::MEDIUM,
                                                            )
                                                            .text_color(if is_highlight {
                                                                arc.space_accent
                                                            } else {
                                                                palette.text_muted
                                                            })
                                                            .child(badge),
                                                    )
                                                })
                                                .when_some(item.shortcut, |row, shortcut| {
                                                    row.child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(2.0))
                                                            .rounded(px(5.0))
                                                            .bg(arc.palette_kbd_bg)
                                                            .text_size(px(10.5))
                                                            .font_weight(
                                                                gpui_kit::FontWeight::MEDIUM,
                                                            )
                                                            .text_color(palette.text_secondary)
                                                            .child(shortcut),
                                                    )
                                                })
                                                .when(is_selected, |row| {
                                                    row.child(
                                                        Icon::new(IconName::CornerDownLeft)
                                                            .size(px(12.0))
                                                            .text_color(arc.space_accent),
                                                    )
                                                }),
                                        )
                                        .into_any_element(),
                                );
                            }

                            el.children(children)
                        }),
                )
                .child(
                    h_flex()
                        .h(px(34.0))
                        .px(px(16.0))
                        .border_t_1()
                        .border_color(palette.hairline_subtle)
                        .items_center()
                        .justify_between()
                        .text_size(px(11.0))
                        .text_color(palette.text_muted)
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(12.0))
                                .child("↑↓ Navigate")
                                .child("↵ Select")
                                .child("Tab Filter")
                                .child("Esc Close"),
                        )
                        .child(format!(
                            "{enabled_count} {}",
                            if enabled_count == 1 { "item" } else { "items" }
                        )),
                ),
            "command-palette-enter",
            -10.0,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> PaletteSnapshot {
        PaletteSnapshot {
            space_color: parse_hex_color("#6366F1"),
            connection_state: ConnectionState::Connected,
            databases: vec![
                DatabaseInfo::inaccessible("restricted_db"),
                DatabaseInfo::accessible("analytics"),
                DatabaseInfo::accessible("larik_prod"),
            ],
            current_db: Some("larik_prod".to_string()),
            rail_open: true,
            schema_pane_open: false,
            notes_pane_open: false,
            has_results: true,
            results_visible: true,
            is_running: false,
            is_dark: true,
            animations_enabled: true,
            active_tab_pinned: false,
            active_tab_popped_out: false,
            has_active_tab: true,
            can_group_by_db: true,
            can_undo_grouping: false,
            has_archived_tabs: true,
            tabs: vec![
                PaletteTabSummary {
                    id: "t1".to_string(),
                    title: "Customers & Orders".to_string(),
                    database: Some("larik_prod".to_string()),
                    is_active: true,
                    is_pinned: false,
                },
                PaletteTabSummary {
                    id: "t2".to_string(),
                    title: "Revenue Report".to_string(),
                    database: Some("analytics".to_string()),
                    is_active: false,
                    is_pinned: true,
                },
            ],
            spaces: vec![
                PaletteSpaceSummary {
                    id: "s1".to_string(),
                    name: "Demo Studio".to_string(),
                    color: "#6366F1".to_string(),
                    icon: None,
                    provider_label: "Demo".to_string(),
                    is_active: true,
                },
                PaletteSpaceSummary {
                    id: "s2".to_string(),
                    name: "Local Postgres".to_string(),
                    color: "#10B981".to_string(),
                    icon: Some(IconName::Server),
                    provider_label: "PostgreSQL".to_string(),
                    is_active: false,
                },
            ],
            snippets: vec![PaletteSnippetSummary {
                id: "sn1".to_string(),
                trigger: "sel".to_string(),
                name: "SELECT TOP 100".to_string(),
                category: "Select".to_string(),
                body: "SELECT TOP 100 * FROM ${1:dbo.table_name}${cursor};".to_string(),
            }],
        }
    }

    #[test]
    fn new_tab_mode_preselects_current_database_and_exposes_quick_actions() {
        let snap = sample_snapshot();
        let items = build_palette_items(&snap, CommandPaletteMode::NewTab, PaletteScope::All, "");
        assert_eq!(items[0].section, PaletteSection::NewTabDatabases);
        let initial = initial_palette_selection(&items, CommandPaletteMode::NewTab, "");
        assert_eq!(initial, Some(2));
        assert_eq!(
            items[2].action,
            PaletteAction::NewTabForDatabase(Some("larik_prod".to_string()))
        );
        assert!(items.iter().any(|i| i.action == PaletteAction::ToggleRail));
        assert!(items.iter().any(|i| i.action == PaletteAction::ToggleResultsPane));
        assert!(items.iter().any(|i| i.action == PaletteAction::OpenSettingsSection(SettingsSection::Snippets)));
    }

    #[test]
    fn all_in_one_search_finds_sidebar_results_settings_snippets_and_databases() {
        let snap = sample_snapshot();

        let sidebar_hits =
            build_palette_items(&snap, CommandPaletteMode::NewTab, PaletteScope::All, "hide sidebar");
        assert_eq!(sidebar_hits[0].action, PaletteAction::ToggleRail);

        let results_hits =
            build_palette_items(&snap, CommandPaletteMode::NewTab, PaletteScope::All, "results pane");
        assert_eq!(results_hits[0].action, PaletteAction::ToggleResultsPane);

        let snippet_hits =
            build_palette_items(&snap, CommandPaletteMode::NewTab, PaletteScope::All, "/sel");
        assert!(snippet_hits.iter().any(|i| matches!(i.action, PaletteAction::InsertSnippet { .. })));

        let db_hits =
            build_palette_items(&snap, CommandPaletteMode::Commands, PaletteScope::All, "@analy");
        assert!(db_hits
            .iter()
            .any(|i| i.action == PaletteAction::NewTabForDatabase(Some("analytics".to_string()))));
    }

    #[test]
    fn navigation_skips_disabled_items_and_wraps() {
        let snap = sample_snapshot();
        let items = build_palette_items(&snap, CommandPaletteMode::NewTab, PaletteScope::Databases, "");
        assert!(!items[0].enabled);
        let first = initial_palette_selection(&items, CommandPaletteMode::NewTab, "");
        assert_eq!(first, Some(2));
        assert_eq!(step_palette_selection(&items, Some(1), -1), Some(items.len() - 1));
        assert_eq!(step_palette_selection(&items, Some(items.len() - 1), 1), Some(1));
    }

    #[test]
    fn snippet_body_expansion_strips_tabstops_and_keeps_defaults() {
        assert_eq!(
            expand_snippet_body("SELECT * FROM ${1:dbo.users} WHERE id = $2${cursor};"),
            "SELECT * FROM dbo.users WHERE id = ;"
        );
        assert_eq!(
            expand_snippet_body("SELECT 1${cursor}"),
            "SELECT 1"
        );
    }

    #[test]
    fn scope_prefix_parsing_overrides_manual_scope() {
        assert_eq!(
            parse_query_scope(PaletteScope::All, ">hide sidebar"),
            (PaletteScope::Commands, "hide sidebar")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::All, "@prod"),
            (PaletteScope::Databases, "prod")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::All, "/sel"),
            (PaletteScope::Snippets, "sel")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::All, "#revenue"),
            (PaletteScope::Tabs, "revenue")
        );
        assert_eq!(
            parse_query_scope(PaletteScope::Snippets, "top"),
            (PaletteScope::Snippets, "top")
        );
    }

    #[test]
    fn child_index_accounts_for_section_headers() {
        let snap = sample_snapshot();
        let items = build_palette_items(&snap, CommandPaletteMode::NewTab, PaletteScope::All, "");
        assert_eq!(child_index_for_item(&items, 0), 1);
        assert_eq!(child_index_for_item(&items, 1), 2);
        assert_eq!(child_index_for_item(&items, 2), 3);
        let first_quick = items
            .iter()
            .position(|it| it.section == PaletteSection::QuickActions)
            .expect("quick action exists");
        assert_eq!(child_index_for_item(&items, first_quick), first_quick + 2);
    }
}
