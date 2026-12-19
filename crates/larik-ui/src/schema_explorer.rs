use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Entity, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, UniformListScrollHandle, WeakEntity, Window, div, px, uniform_list,
};
use larik_data::{
    ConnectionState, ForeignKeySchema, RoutineKind, RoutineSchema, SchemaObjectKind, TableKind,
    TableSchema,
};

use crate::studio::StudioView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SchemaCategory {
    Tables,
    Views,
    Procedures,
    Functions,
}

impl SchemaCategory {
    pub const ALL: [Self; 4] = [Self::Tables, Self::Views, Self::Procedures, Self::Functions];

    pub fn label(self, is_mongodb: bool) -> &'static str {
        match self {
            Self::Tables if is_mongodb => "Collections",
            Self::Tables => "Tables",
            Self::Views => "Views",
            Self::Procedures => "Stored Procedures",
            Self::Functions => "Functions",
        }
    }

    pub fn chip_label(self, is_mongodb: bool) -> &'static str {
        match self {
            Self::Tables if is_mongodb => "Collections",
            Self::Tables => "Tables",
            Self::Views => "Views",
            Self::Procedures => "Procs",
            Self::Functions => "Funcs",
        }
    }

    pub fn empty_label(self, is_mongodb: bool) -> &'static str {
        match self {
            Self::Tables if is_mongodb => "No collections in this database.",
            Self::Tables => "No tables in this database.",
            Self::Views => "No views in this database.",
            Self::Procedures => "No stored procedures in this database.",
            Self::Functions => "No functions in this database.",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Tables => IconName::Table2,
            Self::Views => IconName::Eye,
            Self::Procedures => IconName::Terminal,
            Self::Functions => IconName::Code,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SchemaCategoryFilter {
    #[default]
    All,
    Only(SchemaCategory),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchemaCategoryCounts {
    pub tables: usize,
    pub views: usize,
    pub procedures: usize,
    pub functions: usize,
}

impl SchemaCategoryCounts {
    pub fn total(self) -> usize {
        self.tables + self.views + self.procedures + self.functions
    }
}

#[derive(Debug, Clone)]
pub enum SchemaRow {
    Group {
        category: SchemaCategory,
        label: SharedString,
        count: SharedString,
        expanded: bool,
    },
    Table {
        key: SharedString,
        schema: SharedString,
        schema_prefix: Option<SharedString>,
        table_name: SharedString,
        is_view: bool,
        expanded: bool,
        col_count: SharedString,
        indented: bool,
    },
    Column {
        name: SharedString,
        data_type: Option<SharedString>,
        is_pk: bool,
        is_fk: bool,
        indented: bool,
    },
    ForeignKey {
        source_schema: SharedString,
        source_table: SharedString,
        fk: Arc<ForeignKeySchema>,
        summary: SharedString,
        indented: bool,
    },
    Routine {
        key: SharedString,
        schema: SharedString,
        schema_prefix: Option<SharedString>,
        name: SharedString,
        kind: RoutineKind,
        expanded: bool,
        param_count: SharedString,
        routine: Arc<RoutineSchema>,
        indented: bool,
    },
    Parameter {
        name: SharedString,
        data_type: Option<SharedString>,
        indented: bool,
    },
    EmptyHint {
        message: SharedString,
        indented: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct SchemaBuildResult {
    pub rows: Vec<SchemaRow>,
    pub total_objects: usize,
    pub matched_objects: usize,
    pub counts: SchemaCategoryCounts,
}

pub fn default_expanded_categories() -> HashSet<SchemaCategory> {
    let mut set = HashSet::new();
    set.insert(SchemaCategory::Tables);
    set
}

fn qualified_name(schema: &str, name: &str) -> String {
    if schema.trim().is_empty() {
        name.to_string()
    } else {
        format!("{schema}.{name}")
    }
}

fn schema_prefix_label(schema: &str) -> Option<SharedString> {
    let trimmed = schema.trim();
    (!trimmed.is_empty()).then(|| SharedString::from(format!("{trimmed}.")))
}

fn object_key(prefix: &str, schema: &str, name: &str) -> String {
    format!("{prefix}:{}", qualified_name(schema, name))
}

fn format_fk_summary(fk: &ForeignKeySchema) -> String {
    let target = match fk
        .referenced_schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => format!("{s}.{}.{}", fk.referenced_table, fk.referenced_column),
        None => format!("{}.{}", fk.referenced_table, fk.referenced_column),
    };
    format!("{} → {target}", fk.column)
}

#[allow(clippy::too_many_arguments)]
pub fn build_schema_rows(
    tables: &[TableSchema],
    routines: &[RoutineSchema],
    expanded_categories: &HashSet<SchemaCategory>,
    expanded_objects: &HashSet<String>,
    category_filter: SchemaCategoryFilter,
    filter_query: &str,
    is_mongodb: bool,
) -> SchemaBuildResult {
    let mut base_tables: Vec<&TableSchema> = Vec::new();
    let mut views: Vec<&TableSchema> = Vec::new();
    for t in tables {
        match t.kind {
            TableKind::Table => base_tables.push(t),
            TableKind::View => views.push(t),
        }
    }

    let mut procedures: Vec<&RoutineSchema> = Vec::new();
    let mut functions: Vec<&RoutineSchema> = Vec::new();
    for r in routines {
        match r.kind {
            RoutineKind::Procedure => procedures.push(r),
            RoutineKind::Function => functions.push(r),
        }
    }

    let counts = SchemaCategoryCounts {
        tables: base_tables.len(),
        views: views.len(),
        procedures: procedures.len(),
        functions: functions.len(),
    };
    let total_objects = counts.total();

    let query = filter_query.trim().to_ascii_lowercase();
    let filtering = !query.is_empty();

    let categories: Vec<SchemaCategory> = match category_filter {
        SchemaCategoryFilter::Only(cat) => vec![cat],
        SchemaCategoryFilter::All => {
            if is_mongodb && views.is_empty() && routines.is_empty() {
                vec![SchemaCategory::Tables]
            } else {
                SchemaCategory::ALL.to_vec()
            }
        }
    };

    let show_group_headers = matches!(category_filter, SchemaCategoryFilter::All)
        && !(is_mongodb && views.is_empty() && routines.is_empty());

    let mut rows = Vec::with_capacity((total_objects + 8).min(512));
    let mut matched_objects = 0usize;

    for category in categories {
        match category {
            SchemaCategory::Tables | SchemaCategory::Views => {
                let source = if category == SchemaCategory::Tables {
                    &base_tables
                } else {
                    &views
                };
                let prefix = if category == SchemaCategory::Tables {
                    "tbl"
                } else {
                    "view"
                };

                let mut matched_entries: Vec<(&TableSchema, bool, Vec<usize>, Vec<usize>)> =
                    Vec::new();
                for table in source {
                    let qual = qualified_name(&table.schema, &table.name);
                    let table_matches = !filtering
                        || table.name.to_ascii_lowercase().contains(&query)
                        || table.schema.to_ascii_lowercase().contains(&query)
                        || qual.to_ascii_lowercase().contains(&query);

                    let matched_cols: Vec<usize> = if filtering && !table_matches {
                        table
                            .columns
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| c.name.to_ascii_lowercase().contains(&query))
                            .map(|(i, _)| i)
                            .collect()
                    } else {
                        Vec::new()
                    };

                    let matched_fks: Vec<usize> = if filtering && !table_matches {
                        table
                            .foreign_keys
                            .iter()
                            .enumerate()
                            .filter(|(_, fk)| {
                                fk.column.to_ascii_lowercase().contains(&query)
                                    || fk.referenced_table.to_ascii_lowercase().contains(&query)
                                    || fk.referenced_column.to_ascii_lowercase().contains(&query)
                            })
                            .map(|(i, _)| i)
                            .collect()
                    } else {
                        Vec::new()
                    };

                    if table_matches || !matched_cols.is_empty() || !matched_fks.is_empty() {
                        matched_entries.push((table, table_matches, matched_cols, matched_fks));
                    }
                }

                if filtering && matched_entries.is_empty() && show_group_headers {
                    continue;
                }

                matched_objects += matched_entries.len();

                let group_expanded = if show_group_headers {
                    let expanded = filtering || expanded_categories.contains(&category);
                    let count_str = if filtering {
                        format!("{} / {}", matched_entries.len(), source.len())
                    } else {
                        source.len().to_string()
                    };
                    rows.push(SchemaRow::Group {
                        category,
                        label: SharedString::from(category.label(is_mongodb)),
                        count: SharedString::from(count_str),
                        expanded,
                    });
                    expanded
                } else {
                    true
                };

                if !group_expanded {
                    continue;
                }

                if matched_entries.is_empty() {
                    if !filtering {
                        rows.push(SchemaRow::EmptyHint {
                            message: SharedString::from(category.empty_label(is_mongodb)),
                            indented: show_group_headers,
                        });
                    }
                    continue;
                }

                for (table, table_matches, matched_cols, matched_fks) in matched_entries {
                    let key = object_key(prefix, &table.schema, &table.name);
                    let manually_expanded = expanded_objects.contains(&key);
                    let auto_expanded = filtering
                        && !table_matches
                        && (!matched_cols.is_empty() || !matched_fks.is_empty());
                    let expanded = manually_expanded || auto_expanded;

                    rows.push(SchemaRow::Table {
                        key: SharedString::from(key),
                        schema_prefix: schema_prefix_label(&table.schema),
                        schema: SharedString::from(table.schema.clone()),
                        table_name: SharedString::from(table.name.clone()),
                        is_view: table.kind == TableKind::View,
                        expanded,
                        col_count: SharedString::from(table.columns.len().to_string()),
                        indented: show_group_headers,
                    });

                    if expanded {
                        let push_col =
                            |rows: &mut Vec<SchemaRow>, col: &larik_data::ColumnSchema| {
                                let is_pk = table
                                    .primary_key
                                    .iter()
                                    .any(|pk| pk.eq_ignore_ascii_case(&col.name));
                                let is_fk = table
                                    .foreign_keys
                                    .iter()
                                    .any(|fk| fk.column.eq_ignore_ascii_case(&col.name));
                                let data_type = col.data_type.as_ref().map(|dt| {
                                    if col.nullable {
                                        SharedString::from(format!("{dt}?"))
                                    } else {
                                        SharedString::from(dt.clone())
                                    }
                                });
                                rows.push(SchemaRow::Column {
                                    name: SharedString::from(col.name.clone()),
                                    data_type,
                                    is_pk,
                                    is_fk,
                                    indented: show_group_headers,
                                });
                            };

                        if auto_expanded && !manually_expanded {
                            for col_idx in matched_cols {
                                if let Some(col) = table.columns.get(col_idx) {
                                    push_col(&mut rows, col);
                                }
                            }
                            for fk_idx in matched_fks {
                                if let Some(fk) = table.foreign_keys.get(fk_idx) {
                                    rows.push(SchemaRow::ForeignKey {
                                        source_schema: SharedString::from(table.schema.clone()),
                                        source_table: SharedString::from(table.name.clone()),
                                        summary: SharedString::from(format_fk_summary(fk)),
                                        fk: Arc::new(fk.clone()),
                                        indented: show_group_headers,
                                    });
                                }
                            }
                        } else {
                            for col in &table.columns {
                                push_col(&mut rows, col);
                            }
                            for fk in &table.foreign_keys {
                                rows.push(SchemaRow::ForeignKey {
                                    source_schema: SharedString::from(table.schema.clone()),
                                    source_table: SharedString::from(table.name.clone()),
                                    summary: SharedString::from(format_fk_summary(fk)),
                                    fk: Arc::new(fk.clone()),
                                    indented: show_group_headers,
                                });
                            }
                        }
                    }
                }
            }
            SchemaCategory::Procedures | SchemaCategory::Functions => {
                let source = if category == SchemaCategory::Procedures {
                    &procedures
                } else {
                    &functions
                };
                let prefix = if category == SchemaCategory::Procedures {
                    "proc"
                } else {
                    "fn"
                };

                let mut matched_entries: Vec<(&RoutineSchema, bool, Vec<usize>)> = Vec::new();
                for routine in source {
                    let qual = qualified_name(&routine.schema, &routine.name);
                    let routine_matches = !filtering
                        || routine.name.to_ascii_lowercase().contains(&query)
                        || routine.schema.to_ascii_lowercase().contains(&query)
                        || qual.to_ascii_lowercase().contains(&query);

                    let matched_params: Vec<usize> = if filtering && !routine_matches {
                        routine
                            .parameters
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| {
                                p.name.to_ascii_lowercase().contains(&query)
                                    || p.data_type
                                        .as_deref()
                                        .is_some_and(|dt| dt.to_ascii_lowercase().contains(&query))
                            })
                            .map(|(i, _)| i)
                            .collect()
                    } else {
                        Vec::new()
                    };

                    if routine_matches || !matched_params.is_empty() {
                        matched_entries.push((routine, routine_matches, matched_params));
                    }
                }

                if filtering && matched_entries.is_empty() && show_group_headers {
                    continue;
                }

                matched_objects += matched_entries.len();

                let group_expanded = if show_group_headers {
                    let expanded = filtering || expanded_categories.contains(&category);
                    let count_str = if filtering {
                        format!("{} / {}", matched_entries.len(), source.len())
                    } else {
                        source.len().to_string()
                    };
                    rows.push(SchemaRow::Group {
                        category,
                        label: SharedString::from(category.label(is_mongodb)),
                        count: SharedString::from(count_str),
                        expanded,
                    });
                    expanded
                } else {
                    true
                };

                if !group_expanded {
                    continue;
                }

                if matched_entries.is_empty() {
                    if !filtering {
                        rows.push(SchemaRow::EmptyHint {
                            message: SharedString::from(category.empty_label(is_mongodb)),
                            indented: show_group_headers,
                        });
                    }
                    continue;
                }

                for (routine, routine_matches, matched_params) in matched_entries {
                    let key = object_key(prefix, &routine.schema, &routine.name);
                    let manually_expanded = expanded_objects.contains(&key);
                    let auto_expanded = filtering && !routine_matches && !matched_params.is_empty();
                    let expanded = manually_expanded || auto_expanded;

                    rows.push(SchemaRow::Routine {
                        key: SharedString::from(key),
                        schema_prefix: schema_prefix_label(&routine.schema),
                        schema: SharedString::from(routine.schema.clone()),
                        name: SharedString::from(routine.name.clone()),
                        kind: routine.kind,
                        expanded,
                        param_count: SharedString::from(routine.parameters.len().to_string()),
                        routine: Arc::new((*routine).clone()),
                        indented: show_group_headers,
                    });

                    if expanded {
                        if routine.parameters.is_empty() {
                            rows.push(SchemaRow::EmptyHint {
                                message: SharedString::from("No parameters"),
                                indented: show_group_headers,
                            });
                        } else if auto_expanded && !manually_expanded {
                            for p_idx in matched_params {
                                if let Some(param) = routine.parameters.get(p_idx) {
                                    rows.push(SchemaRow::Parameter {
                                        name: SharedString::from(param.name.clone()),
                                        data_type: param
                                            .data_type
                                            .as_ref()
                                            .map(|dt| SharedString::from(dt.clone())),
                                        indented: show_group_headers,
                                    });
                                }
                            }
                        } else {
                            for param in &routine.parameters {
                                rows.push(SchemaRow::Parameter {
                                    name: SharedString::from(param.name.clone()),
                                    data_type: param
                                        .data_type
                                        .as_ref()
                                        .map(|dt| SharedString::from(dt.clone())),
                                    indented: show_group_headers,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    SchemaBuildResult {
        rows,
        total_objects,
        matched_objects,
        counts,
    }
}

pub struct SchemaExplorerView {
    studio: WeakEntity<StudioView>,
    filter_input: Entity<InputState>,
    _filter_observe_sub: Subscription,
    scroll_handle: UniformListScrollHandle,
    hovered_row: Option<usize>,
    rows: Arc<Vec<SchemaRow>>,
    rows_gen: u64,
    connection_state: ConnectionState,
    active_db_raw: Option<String>,
    active_db_label: Option<SharedString>,
    is_mongodb: bool,
    is_loading: bool,
    total_objects: usize,
    matched_objects: usize,
    count_label: SharedString,
    counts: SchemaCategoryCounts,
    category_filter: SchemaCategoryFilter,
    has_filter: bool,
    has_expanded_objects: bool,
    arc: Option<ArcSpaceTheme>,
    palette: Option<StudioPalette>,
}

pub struct SchemaExplorerSync<'a> {
    pub rows: &'a Arc<Vec<SchemaRow>>,
    pub rows_gen: u64,
    pub connection_state: ConnectionState,
    pub active_db: Option<&'a str>,
    pub is_mongodb: bool,
    pub is_loading: bool,
    pub total_objects: usize,
    pub matched_objects: usize,
    pub counts: SchemaCategoryCounts,
    pub category_filter: SchemaCategoryFilter,
    pub has_filter: bool,
    pub has_expanded_objects: bool,
    pub arc: ArcSpaceTheme,
    pub palette: StudioPalette,
}

impl SchemaExplorerView {
    pub fn new(
        studio: WeakEntity<StudioView>,
        filter_input: Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _filter_observe_sub = cx.observe(&filter_input, |_, _, cx| cx.notify());
        Self {
            studio,
            filter_input,
            _filter_observe_sub,
            scroll_handle: UniformListScrollHandle::new(),
            hovered_row: None,
            rows: Arc::new(Vec::new()),
            rows_gen: 0,
            connection_state: ConnectionState::Disconnected,
            active_db_raw: None,
            active_db_label: None,
            is_mongodb: false,
            is_loading: false,
            total_objects: 0,
            matched_objects: 0,
            count_label: SharedString::from("0"),
            counts: SchemaCategoryCounts::default(),
            category_filter: SchemaCategoryFilter::All,
            has_filter: false,
            has_expanded_objects: false,
            arc: None,
            palette: None,
        }
    }

    pub fn needs_sync(&self, next: &SchemaExplorerSync<'_>) -> bool {
        self.rows_gen != next.rows_gen
            || self.connection_state != next.connection_state
            || self.active_db_raw.as_deref() != next.active_db
            || self.is_mongodb != next.is_mongodb
            || self.is_loading != next.is_loading
            || self.total_objects != next.total_objects
            || self.matched_objects != next.matched_objects
            || self.counts != next.counts
            || self.category_filter != next.category_filter
            || self.has_filter != next.has_filter
            || self.has_expanded_objects != next.has_expanded_objects
            || self.arc != Some(next.arc)
            || self.palette != Some(next.palette)
    }

    pub fn sync(&mut self, next: SchemaExplorerSync<'_>, cx: &mut Context<Self>) {
        if self.rows_gen != next.rows_gen {
            self.rows = Arc::clone(next.rows);
            self.rows_gen = next.rows_gen;
            self.hovered_row = None;
        }
        self.connection_state = next.connection_state;
        if self.active_db_raw.as_deref() != next.active_db {
            self.active_db_raw = next.active_db.map(str::to_string);
            self.active_db_label = next
                .active_db
                .map(|db| SharedString::from(format!("· {db}")));
        }
        self.is_mongodb = next.is_mongodb;
        self.is_loading = next.is_loading;
        self.total_objects = next.total_objects;
        self.matched_objects = next.matched_objects;
        self.has_filter = next.has_filter;
        self.count_label = if next.is_loading {
            SharedString::from("…")
        } else if !next.has_filter {
            SharedString::from(next.total_objects.to_string())
        } else {
            SharedString::from(format!("{} / {}", next.matched_objects, next.total_objects))
        };
        self.counts = next.counts;
        self.category_filter = next.category_filter;
        self.has_expanded_objects = next.has_expanded_objects;
        self.arc = Some(next.arc);
        self.palette = Some(next.palette);
        cx.notify();
    }

    fn set_hovered_row(&mut self, idx: usize, hovered: bool, cx: &mut Context<Self>) {
        let next = if hovered {
            Some(idx)
        } else if self.hovered_row == Some(idx) {
            None
        } else {
            return;
        };
        if self.hovered_row != next {
            self.hovered_row = next;
            cx.notify();
        }
    }

    fn clear_hovered_row(&mut self, cx: &mut Context<Self>) {
        if self.hovered_row.take().is_some() {
            cx.notify();
        }
    }

    fn render_row(
        &self,
        idx: usize,
        row: &SchemaRow,
        is_hovered: bool,
        surface_bg: Hsla,
        palette: StudioPalette,
        mono_font: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            SchemaRow::Group {
                category,
                label,
                count,
                expanded,
            } => {
                let category = *category;
                let expanded = *expanded;
                let label = label.clone();
                let count = count.clone();

                h_flex()
                    .id(("schema-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .px_1p5()
                    .rounded(px(5.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.toggle_schema_category(category, cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(12.0))
                                .text_color(palette.text_muted),
                            )
                            .child(Icon::new(category.icon()).size(px(12.5)).text_color(
                                if expanded {
                                    palette.accent
                                } else {
                                    palette.text_secondary
                                },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child(label),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px_1p5()
                            .py(px(0.5))
                            .rounded(px(4.0))
                            .bg(palette.subtle_fill)
                            .text_size(px(10.0))
                            .text_color(palette.text_muted)
                            .child(count),
                    )
                    .into_any_element()
            }
            SchemaRow::Table {
                key,
                schema,
                schema_prefix,
                table_name,
                is_view,
                expanded,
                col_count,
                indented,
            } => {
                let key_toggle = key.clone();
                let schema_mid = schema.clone();
                let table_mid = table_name.clone();
                let schema_prefix = schema_prefix.clone();
                let table_label = table_name.clone();
                let col_count_label = col_count.clone();
                let is_view = *is_view;
                let expanded = *expanded;
                let left_pad = if *indented { px(16.0) } else { px(6.0) };

                let mut el = h_flex()
                    .id(("schema-row", idx))
                    .relative()
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_2()
                    .rounded(px(5.0))
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .cursor_pointer()
                    .when(is_hovered, |s| s.bg(palette.subtle_hover))
                    .on_hover(cx.listener(move |this, &hovered, _, cx| {
                        this.set_hovered_row(idx, hovered, cx);
                    }))
                    .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            cx.stop_propagation();
                            let schema_opt =
                                (!schema_mid.is_empty()).then_some(schema_mid.as_ref());
                            let _ = this.studio.update(cx, |studio, cx| {
                                studio.open_table_preview_in_new_tab(
                                    schema_opt,
                                    table_mid.as_ref(),
                                    window,
                                    cx,
                                );
                            });
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.toggle_schema_object(key_toggle.as_ref(), cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(11.5))
                                .text_color(palette.text_muted),
                            )
                            .child(
                                Icon::new(if is_view {
                                    IconName::Eye
                                } else {
                                    IconName::Table2
                                })
                                .size(px(12.0))
                                .text_color(palette.accent),
                            )
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .items_center()
                                    .when_some(schema_prefix, |row, prefix| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(palette.text_muted)
                                                .child(prefix),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(palette.text_primary)
                                            .child(table_label),
                                    ),
                            ),
                    );

                if is_hovered {
                    let schema_def = schema.clone();
                    let table_def = table_name.clone();
                    let schema_insert = schema.clone();
                    let table_insert = table_name.clone();
                    let schema_select = schema.clone();
                    let table_select = table_name.clone();

                    el = el.child(
                        h_flex()
                            .absolute()
                            .right(px(4.0))
                            .top(px(2.0))
                            .bottom(px(2.0))
                            .px(px(3.0))
                            .rounded(px(5.0))
                            .bg(surface_bg)
                            .border_1()
                            .border_color(palette.hairline_subtle)
                            .items_center()
                            .gap(px(1.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .when(is_view, |actions| {
                                actions.child(
                                    Button::new(("schema-def", idx))
                                        .ghost()
                                        .xsmall()
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .icon(IconName::FileCode)
                                        .tooltip("Open view definition (ALTER)")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            let schema_opt = (!schema_def.is_empty())
                                                .then(|| schema_def.to_string());
                                            let _ = this.studio.update(cx, |studio, cx| {
                                                studio.open_object_definition(
                                                    schema_opt,
                                                    table_def.to_string(),
                                                    SchemaObjectKind::View,
                                                    window,
                                                    cx,
                                                );
                                            });
                                        })),
                                )
                            })
                            .child(
                                Button::new(("schema-insert", idx))
                                    .ghost()
                                    .xsmall()
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .icon(IconName::CornerDownLeft)
                                    .tooltip("Insert qualified name")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            let lang = studio.active_editor_language();
                                            let schema_opt = (!schema_insert.is_empty())
                                                .then_some(schema_insert.as_ref());
                                            let ident = lang.qualified_identifier(
                                                schema_opt,
                                                table_insert.as_ref(),
                                            );
                                            studio.insert_into_editor(ident, window, cx);
                                        });
                                    })),
                            )
                            .child(
                                Button::new(("schema-play", idx))
                                    .ghost()
                                    .xsmall()
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .icon(IconName::Play)
                                    .tooltip("Insert SELECT preview")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            let lang = studio.active_editor_language();
                                            let schema_opt = (!schema_select.is_empty())
                                                .then_some(schema_select.as_ref());
                                            let stmt = lang.preview_statement(
                                                schema_opt,
                                                table_select.as_ref(),
                                                100,
                                            );
                                            studio.insert_into_editor(
                                                format!("\n{stmt}\n"),
                                                window,
                                                cx,
                                            );
                                        });
                                    })),
                            ),
                    );
                } else {
                    el = el.child(
                        div()
                            .flex_shrink_0()
                            .min_w(px(16.0))
                            .text_right()
                            .text_size(px(10.0))
                            .text_color(palette.text_muted)
                            .child(col_count_label),
                    );
                }

                el.into_any_element()
            }
            SchemaRow::Column {
                name,
                data_type,
                is_pk,
                is_fk,
                indented,
            } => {
                let col_insert = name.clone();
                let col_label = name.clone();
                let dt_label = data_type.clone();
                let is_pk = *is_pk;
                let is_fk = *is_fk;
                let left_pad = if *indented { px(34.0) } else { px(24.0) };

                h_flex()
                    .id(("schema-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_2()
                    .rounded(px(5.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.insert_into_editor(col_insert.to_string(), window, cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(palette.text_secondary)
                                    .child(col_label),
                            )
                            .when(is_pk, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1()
                                        .rounded(px(3.0))
                                        .bg(palette.warning.opacity(0.18))
                                        .text_size(px(10.0))
                                        .text_color(palette.warning)
                                        .child("PK"),
                                )
                            })
                            .when(is_fk, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1()
                                        .rounded(px(3.0))
                                        .bg(palette.accent_soft)
                                        .text_size(px(10.0))
                                        .text_color(palette.accent)
                                        .child("FK"),
                                )
                            }),
                    )
                    .when_some(dt_label, |d, dt| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.5))
                                .font_family(mono_font.clone())
                                .text_color(palette.text_muted)
                                .child(dt),
                        )
                    })
                    .into_any_element()
            }
            SchemaRow::ForeignKey {
                source_schema,
                source_table,
                fk,
                summary,
                indented,
            } => {
                let source_schema = source_schema.clone();
                let source_table = source_table.clone();
                let fk = Arc::clone(fk);
                let summary = summary.clone();
                let left_pad = if *indented { px(34.0) } else { px(24.0) };

                h_flex()
                    .id(("schema-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_2()
                    .rounded(px(5.0))
                    .items_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            let lang = studio.active_editor_language();
                            let schema_opt =
                                (!source_schema.is_empty()).then_some(source_schema.as_ref());
                            let clause = lang.join_clause(schema_opt, source_table.as_ref(), &fk);
                            studio.insert_into_editor(format!("\n{clause}\n"), window, cx);
                        });
                    }))
                    .child(
                        Icon::new(IconName::Link)
                            .size(px(11.0))
                            .text_color(palette.accent),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(palette.text_muted)
                            .child(summary),
                    )
                    .into_any_element()
            }
            SchemaRow::Routine {
                key,
                schema,
                schema_prefix,
                name,
                kind,
                expanded,
                param_count,
                routine,
                indented,
            } => {
                let key_toggle = key.clone();
                let schema_mid = schema.clone();
                let name_mid = name.clone();
                let schema_prefix = schema_prefix.clone();
                let routine_label = name.clone();
                let param_count_label = param_count.clone();
                let expanded = *expanded;
                let (icon, obj_kind, def_tooltip, call_tooltip) = match kind {
                    RoutineKind::Procedure => (
                        IconName::Terminal,
                        SchemaObjectKind::Procedure,
                        "Open procedure definition (ALTER)",
                        "Insert EXEC / CALL statement",
                    ),
                    RoutineKind::Function => (
                        IconName::Code,
                        SchemaObjectKind::Function,
                        "Open function definition (ALTER)",
                        "Insert SELECT call",
                    ),
                };
                let left_pad = if *indented { px(16.0) } else { px(6.0) };

                let mut el = h_flex()
                    .id(("schema-row", idx))
                    .relative()
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_2()
                    .rounded(px(5.0))
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .cursor_pointer()
                    .when(is_hovered, |s| s.bg(palette.subtle_hover))
                    .on_hover(cx.listener(move |this, &hovered, _, cx| {
                        this.set_hovered_row(idx, hovered, cx);
                    }))
                    .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            cx.stop_propagation();
                            let schema_opt =
                                (!schema_mid.is_empty()).then(|| schema_mid.to_string());
                            let _ = this.studio.update(cx, |studio, cx| {
                                studio.open_object_definition(
                                    schema_opt,
                                    name_mid.to_string(),
                                    obj_kind,
                                    window,
                                    cx,
                                );
                            });
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.toggle_schema_object(key_toggle.as_ref(), cx);
                        });
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(11.5))
                                .text_color(palette.text_muted),
                            )
                            .child(Icon::new(icon).size(px(12.0)).text_color(palette.accent))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .items_center()
                                    .when_some(schema_prefix, |row, prefix| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(palette.text_muted)
                                                .child(prefix),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(palette.text_primary)
                                            .child(routine_label),
                                    ),
                            ),
                    );

                if is_hovered {
                    let schema_def = schema.clone();
                    let name_def = name.clone();
                    let schema_insert = schema.clone();
                    let name_insert = name.clone();
                    let routine_call = Arc::clone(routine);

                    el = el.child(
                        h_flex()
                            .absolute()
                            .right(px(4.0))
                            .top(px(2.0))
                            .bottom(px(2.0))
                            .px(px(3.0))
                            .rounded(px(5.0))
                            .bg(surface_bg)
                            .border_1()
                            .border_color(palette.hairline_subtle)
                            .items_center()
                            .gap(px(1.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Button::new(("schema-def", idx))
                                    .ghost()
                                    .xsmall()
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .icon(IconName::FileCode)
                                    .tooltip(def_tooltip)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let schema_opt = (!schema_def.is_empty())
                                            .then(|| schema_def.to_string());
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.open_object_definition(
                                                schema_opt,
                                                name_def.to_string(),
                                                obj_kind,
                                                window,
                                                cx,
                                            );
                                        });
                                    })),
                            )
                            .child(
                                Button::new(("schema-insert", idx))
                                    .ghost()
                                    .xsmall()
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .icon(IconName::CornerDownLeft)
                                    .tooltip("Insert qualified name")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            let lang = studio.active_editor_language();
                                            let schema_opt = (!schema_insert.is_empty())
                                                .then_some(schema_insert.as_ref());
                                            let ident = lang.qualified_identifier(
                                                schema_opt,
                                                name_insert.as_ref(),
                                            );
                                            studio.insert_into_editor(ident, window, cx);
                                        });
                                    })),
                            )
                            .child(
                                Button::new(("schema-play", idx))
                                    .ghost()
                                    .xsmall()
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .icon(IconName::Play)
                                    .tooltip(call_tooltip)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            let lang = studio.active_editor_language();
                                            let stmt = lang.routine_call_statement(&routine_call);
                                            studio.insert_into_editor(
                                                format!("\n{stmt}\n"),
                                                window,
                                                cx,
                                            );
                                        });
                                    })),
                            ),
                    );
                } else {
                    el = el.child(
                        div()
                            .flex_shrink_0()
                            .min_w(px(16.0))
                            .text_right()
                            .text_size(px(10.0))
                            .text_color(palette.text_muted)
                            .child(param_count_label),
                    );
                }

                el.into_any_element()
            }
            SchemaRow::Parameter {
                name,
                data_type,
                indented,
            } => {
                let param_insert = name.clone();
                let param_label = name.clone();
                let dt_opt = data_type.clone();
                let left_pad = if *indented { px(34.0) } else { px(24.0) };

                h_flex()
                    .id(("schema-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_2()
                    .rounded(px(5.0))
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.subtle_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let _ = this.studio.update(cx, |studio, cx| {
                            studio.insert_into_editor(param_insert.to_string(), window, cx);
                        });
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_family(mono_font.clone())
                            .text_color(palette.text_secondary)
                            .child(param_label),
                    )
                    .when_some(dt_opt, |d, dt| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.5))
                                .font_family(mono_font.clone())
                                .text_color(palette.text_muted)
                                .child(dt),
                        )
                    })
                    .into_any_element()
            }
            SchemaRow::EmptyHint { message, indented } => {
                let left_pad = if *indented { px(34.0) } else { px(16.0) };
                h_flex()
                    .id(("schema-row", idx))
                    .h(px(28.0))
                    .w_full()
                    .pl(left_pad)
                    .pr_2()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(palette.text_muted)
                            .child(message.clone()),
                    )
                    .into_any_element()
            }
        }
    }
}

impl Render for SchemaExplorerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(arc) = self.arc else {
            return div().size_full().into_any_element();
        };
        let Some(palette) = self.palette else {
            return div().size_full().into_any_element();
        };

        let is_connected = self.connection_state == ConnectionState::Connected;
        let show_category_pills = is_connected
            && !(self.is_mongodb
                && self.counts.views == 0
                && self.counts.procedures == 0
                && self.counts.functions == 0);
        let row_count = self.rows.len();
        let active_db = self.active_db_label.clone();
        let count_label = self.count_label.clone();

        v_flex()
            .id("schema-explorer-root")
            .w_full()
            .h_full()
            .min_w_0()
            .rounded_tl(px(11.0))
            .bg(arc.canvas_surface)
            .border_r_1()
            .border_color(palette.hairline_subtle)
            .on_hover(cx.listener(|this, &hovered: &bool, _, cx| {
                if !hovered {
                    this.clear_hovered_row(cx);
                }
            }))
            .child(
                h_flex()
                    .h(px(38.0))
                    .px_3()
                    .border_b_1()
                    .border_color(palette.hairline_subtle)
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_primary)
                                    .child("Schema"),
                            )
                            .when_some(active_db, |row, db| {
                                row.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(palette.text_muted)
                                        .truncate()
                                        .child(db),
                                )
                            })
                            .when(is_connected, |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(palette.subtle_fill)
                                        .text_size(px(10.5))
                                        .text_color(palette.text_muted)
                                        .child(count_label),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(2.0))
                            .when(self.has_expanded_objects, |bar| {
                                bar.child(
                                    Button::new("collapse-all-schema")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::ChevronUp)
                                        .tooltip("Collapse expanded objects")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let _ = this.studio.update(cx, |studio, cx| {
                                                studio.collapse_all_schema_objects(cx);
                                            });
                                        })),
                                )
                            })
                            .when(is_connected, |bar| {
                                bar.child(
                                    Button::new("refresh-schema-drawer")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::RefreshCw)
                                        .tooltip("Refresh schema")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let _ = this.studio.update(cx, |studio, cx| {
                                                studio.refresh_active_schema(cx);
                                            });
                                        })),
                                )
                            })
                            .child(
                                Button::new("close-schema-drawer")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .tooltip("Close schema explorer (Ctrl+Shift+E)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.toggle_schema_pane(cx);
                                        });
                                    })),
                            ),
                    ),
            )
            .when(is_connected, |el| {
                el.child(
                    h_flex()
                        .px_2p5()
                        .py_1p5()
                        .gap_1p5()
                        .items_center()
                        .border_b_1()
                        .border_color(palette.hairline_subtle)
                        .child(
                            Icon::new(IconName::Search)
                                .size(px(12.5))
                                .text_color(palette.text_muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&self.filter_input).xsmall().appearance(false)),
                        )
                        .when(self.has_filter, |bar| {
                            bar.child(
                                Button::new("clear-schema-filter")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let _ = this.studio.update(cx, |studio, cx| {
                                            studio.clear_schema_filter(window, cx);
                                        });
                                    })),
                            )
                        }),
                )
            })
            .when(show_category_pills, |el| {
                let filters = [
                    (
                        "schema-cat-all",
                        SchemaCategoryFilter::All,
                        "All",
                        self.counts.total(),
                    ),
                    (
                        "schema-cat-tables",
                        SchemaCategoryFilter::Only(SchemaCategory::Tables),
                        SchemaCategory::Tables.chip_label(self.is_mongodb),
                        self.counts.tables,
                    ),
                    (
                        "schema-cat-views",
                        SchemaCategoryFilter::Only(SchemaCategory::Views),
                        SchemaCategory::Views.chip_label(self.is_mongodb),
                        self.counts.views,
                    ),
                    (
                        "schema-cat-procs",
                        SchemaCategoryFilter::Only(SchemaCategory::Procedures),
                        SchemaCategory::Procedures.chip_label(self.is_mongodb),
                        self.counts.procedures,
                    ),
                    (
                        "schema-cat-funcs",
                        SchemaCategoryFilter::Only(SchemaCategory::Functions),
                        SchemaCategory::Functions.chip_label(self.is_mongodb),
                        self.counts.functions,
                    ),
                ];
                el.child(
                    h_flex()
                        .px_2()
                        .py(px(6.0))
                        .gap(px(3.0))
                        .items_center()
                        .border_b_1()
                        .border_color(palette.hairline_subtle)
                        .children(filters.into_iter().map(|(id, filter, label, count)| {
                            let is_active = self.category_filter == filter;
                            let is_zero = filter != SchemaCategoryFilter::All && count == 0;
                            h_flex()
                                .id(id)
                                .px(px(6.5))
                                .py(px(2.5))
                                .rounded(px(6.0))
                                .gap(px(3.0))
                                .items_center()
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .font_weight(if is_active {
                                    gpui_kit::FontWeight::SEMIBOLD
                                } else {
                                    gpui_kit::FontWeight::MEDIUM
                                })
                                .when(is_active, |pill| {
                                    pill.bg(arc.space_accent_soft).text_color(arc.space_accent)
                                })
                                .when(!is_active, |pill| {
                                    pill.text_color(if is_zero {
                                        palette.text_muted.opacity(0.6)
                                    } else {
                                        palette.text_muted
                                    })
                                    .hover(|s| {
                                        s.bg(palette.subtle_hover).text_color(palette.text_primary)
                                    })
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let _ = this.studio.update(cx, |studio, cx| {
                                        studio.set_schema_category_filter(filter, cx);
                                    });
                                }))
                                .child(label)
                        })),
                )
            })
            .child(if !is_connected {
                div()
                    .flex_1()
                    .p_4()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child(
                        "Connect a workspace to browse tables, views, procedures, and functions.",
                    )
                    .into_any_element()
            } else if self.is_loading && self.total_objects == 0 {
                div()
                    .flex_1()
                    .p_4()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child("Loading database schema…")
                    .into_any_element()
            } else if row_count == 0 {
                div()
                    .flex_1()
                    .p_4()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child(if self.has_filter {
                        "No objects, columns, or parameters match your filter."
                    } else {
                        "No database objects found."
                    })
                    .into_any_element()
            } else {
                div()
                    .id("schema-list-container")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_scroll(cx.listener(|this, _, _, cx| {
                        this.hovered_row = None;
                        cx.notify();
                    }))
                    .child(
                        uniform_list(
                            "schema-uniform-list",
                            row_count,
                            cx.processor(move |this, range: Range<usize>, _window, cx| {
                                let mono_font = cx.theme().mono_font_family.clone();
                                let hovered = this.hovered_row;
                                let mut items = Vec::with_capacity(range.len());
                                for idx in range {
                                    if let Some(row) = this.rows.get(idx) {
                                        items.push(this.render_row(
                                            idx,
                                            row,
                                            hovered == Some(idx),
                                            arc.canvas_surface,
                                            palette,
                                            &mono_font,
                                            cx,
                                        ));
                                    }
                                }
                                items
                            }),
                        )
                        .size_full()
                        .px_1p5()
                        .py_1()
                        .track_scroll(&self.scroll_handle),
                    )
                    .child(Scrollbar::vertical(&self.scroll_handle))
                    .into_any_element()
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larik_data::{ColumnSchema, RoutineParameter};

    fn sample_tables() -> Vec<TableSchema> {
        vec![
            TableSchema {
                schema: "dbo".into(),
                name: "customers".into(),
                kind: TableKind::Table,
                columns: vec![
                    ColumnSchema::simple("id", Some("int".into()), false),
                    ColumnSchema::simple("email", Some("nvarchar(200)".into()), true),
                ],
                primary_key: vec!["id".into()],
                foreign_keys: vec![],
            },
            TableSchema {
                schema: "dbo".into(),
                name: "orders".into(),
                kind: TableKind::Table,
                columns: vec![
                    ColumnSchema::simple("id", Some("int".into()), false),
                    ColumnSchema::simple("customer_id", Some("int".into()), false),
                ],
                primary_key: vec!["id".into()],
                foreign_keys: vec![ForeignKeySchema {
                    constraint: "FK_orders_customers".into(),
                    column: "customer_id".into(),
                    referenced_schema: Some("dbo".into()),
                    referenced_table: "customers".into(),
                    referenced_column: "id".into(),
                }],
            },
            TableSchema {
                schema: "dbo".into(),
                name: "active_orders".into(),
                kind: TableKind::View,
                columns: vec![ColumnSchema::simple("order_id", Some("int".into()), false)],
                primary_key: vec![],
                foreign_keys: vec![],
            },
        ]
    }

    fn sample_routines() -> Vec<RoutineSchema> {
        vec![
            RoutineSchema {
                schema: "dbo".into(),
                name: "get_customer_orders".into(),
                kind: RoutineKind::Procedure,
                parameters: vec![RoutineParameter {
                    name: "@customer_id".into(),
                    data_type: Some("int".into()),
                }],
            },
            RoutineSchema {
                schema: "dbo".into(),
                name: "order_subtotal".into(),
                kind: RoutineKind::Function,
                parameters: vec![RoutineParameter {
                    name: "@order_id".into(),
                    data_type: Some("int".into()),
                }],
            },
        ]
    }

    #[test]
    fn groups_objects_by_ssms_categories_with_tables_expanded_by_default() {
        let tables = sample_tables();
        let routines = sample_routines();
        let expanded_cats = default_expanded_categories();
        let expanded_objs = HashSet::new();

        let result = build_schema_rows(
            &tables,
            &routines,
            &expanded_cats,
            &expanded_objs,
            SchemaCategoryFilter::All,
            "",
            false,
        );

        assert_eq!(result.total_objects, 5);
        assert_eq!(result.matched_objects, 5);
        assert_eq!(result.counts.tables, 2);
        assert_eq!(result.counts.views, 1);
        assert_eq!(result.counts.procedures, 1);
        assert_eq!(result.counts.functions, 1);

        assert_eq!(result.rows.len(), 6);
        assert!(matches!(
            result.rows[0],
            SchemaRow::Group {
                category: SchemaCategory::Tables,
                expanded: true,
                ..
            }
        ));
        assert!(matches!(
            result.rows[1],
            SchemaRow::Table { is_view: false, .. }
        ));
        assert!(matches!(
            result.rows[2],
            SchemaRow::Table { is_view: false, .. }
        ));
        assert!(matches!(
            result.rows[3],
            SchemaRow::Group {
                category: SchemaCategory::Views,
                expanded: false,
                ..
            }
        ));
        assert!(matches!(
            result.rows[4],
            SchemaRow::Group {
                category: SchemaCategory::Procedures,
                expanded: false,
                ..
            }
        ));
        assert!(matches!(
            result.rows[5],
            SchemaRow::Group {
                category: SchemaCategory::Functions,
                expanded: false,
                ..
            }
        ));
    }

    #[test]
    fn search_auto_expands_matching_categories_and_routine_parameters() {
        let tables = sample_tables();
        let routines = sample_routines();
        let expanded_cats = default_expanded_categories();
        let expanded_objs = HashSet::new();

        let result = build_schema_rows(
            &tables,
            &routines,
            &expanded_cats,
            &expanded_objs,
            SchemaCategoryFilter::All,
            "@order_id",
            false,
        );

        assert_eq!(result.matched_objects, 1);
        assert_eq!(result.rows.len(), 3);
        assert!(matches!(
            result.rows[0],
            SchemaRow::Group {
                category: SchemaCategory::Functions,
                expanded: true,
                ..
            }
        ));
        assert!(matches!(
            result.rows[1],
            SchemaRow::Routine {
                kind: RoutineKind::Function,
                expanded: true,
                ..
            }
        ));
        assert!(matches!(result.rows[2], SchemaRow::Parameter { .. }));
    }

    #[test]
    fn single_category_filter_shows_flat_objects_without_group_header() {
        let tables = sample_tables();
        let routines = sample_routines();
        let expanded_cats = HashSet::new();
        let expanded_objs = HashSet::new();

        let result = build_schema_rows(
            &tables,
            &routines,
            &expanded_cats,
            &expanded_objs,
            SchemaCategoryFilter::Only(SchemaCategory::Procedures),
            "",
            false,
        );

        assert_eq!(result.matched_objects, 1);
        assert_eq!(result.rows.len(), 1);
        assert!(matches!(
            result.rows[0],
            SchemaRow::Routine {
                kind: RoutineKind::Procedure,
                indented: false,
                ..
            }
        ));
    }

    #[test]
    fn expanded_table_includes_columns_and_foreign_key_rows() {
        let tables = sample_tables();
        let routines = sample_routines();
        let expanded_cats = default_expanded_categories();
        let mut expanded_objs = HashSet::new();
        expanded_objs.insert("tbl:dbo.orders".to_string());

        let result = build_schema_rows(
            &tables,
            &routines,
            &expanded_cats,
            &expanded_objs,
            SchemaCategoryFilter::Only(SchemaCategory::Tables),
            "",
            false,
        );

        assert_eq!(result.rows.len(), 5);
        assert!(matches!(
            result.rows[1],
            SchemaRow::Table { expanded: true, .. }
        ));
        assert!(matches!(
            result.rows[2],
            SchemaRow::Column { is_pk: true, .. }
        ));
        assert!(matches!(
            result.rows[3],
            SchemaRow::Column { is_fk: true, .. }
        ));
        assert!(matches!(result.rows[4], SchemaRow::ForeignKey { .. }));
    }

    #[test]
    fn mongodb_hides_unused_sql_groups_when_only_collections_exist() {
        let collections = vec![TableSchema {
            schema: String::new(),
            name: "users".into(),
            kind: TableKind::Table,
            columns: vec![ColumnSchema::simple("_id", Some("objectId".into()), false)],
            primary_key: vec!["_id".into()],
            foreign_keys: vec![],
        }];
        let result = build_schema_rows(
            &collections,
            &[],
            &default_expanded_categories(),
            &HashSet::new(),
            SchemaCategoryFilter::All,
            "",
            true,
        );

        assert_eq!(result.rows.len(), 1);
        assert!(matches!(
            result.rows[0],
            SchemaRow::Table {
                indented: false,
                ..
            }
        ));
    }
}
