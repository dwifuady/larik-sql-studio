use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::base::Disableable as _;
use gpui_kit::base::InteractiveElementExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, Enter, IndentInline, InputEvent};
use gpui_kit::component::resizable::{resizable_panel, v_resizable};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::theme::ActiveTheme;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    Image, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement as _, Pixels, Point, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, WeakEntity, Window, WindowControlArea, div, img, px, rgb,
    transparent_black,
};
use larik_core::run_log::{RunLogRecord, run_status};
use larik_core::session::SessionManager;
use larik_core::snippets::{SnippetRecord, snippets_for_dialect};
use larik_core::store::StudioStore;
use larik_core::ThemePreference;
use larik_data::sql_language::SqlLanguage;
use larik_data::{
    ConnectionProfile, ConnectionState, DatabaseInfo, ProviderCatalog, QueryExecutionOptions,
    QueryResult, TableSchema,
};

use crate::completion::{CompletionSnapshot, PostInsertAction, SqlCompletionProvider};
use crate::grid_autoscroll::{
    AutoscrollMoveOutcome, GridAutoscrollState, render_grid_autoscroll_overlay,
    start_grid_autoscroll, tick_grid_autoscroll,
};
use crate::motion::animate_positioned_card_enter;
use crate::result_grid::ResultGridState;
use crate::results_table::ResultTableDelegate;
use crate::studio::{
    AcceptCompletionOrIndent, CloseTab, DismissModal, EditorCursorPositionView, GridCopy,
    GridCopyWithHeaders, GridEscape, GridExtendDown, GridExtendLeft, GridExtendRight, GridExtendUp,
    GridSelectAll, RunAll, RunStatement, RunStatementNewResult, StudioView, TabRuntime,
    ToggleResults,
};
use crate::theme::{ArcSpaceTheme, StudioPalette, parse_hex_color};
use crate::window_title_bar::render_window_controls;

#[derive(Clone)]
pub(crate) struct PopoutLiveContext {
    pub(crate) space_name: String,
    pub(crate) space_color: String,
    pub(crate) profile: ConnectionProfile,
    pub(crate) tab_title: String,
    pub(crate) database: Option<String>,
    pub(crate) theme: ThemePreference,
    pub(crate) connection_state: ConnectionState,
    pub(crate) databases: Arc<Vec<DatabaseInfo>>,
    pub(crate) schema: Arc<Vec<TableSchema>>,
    pub(crate) server_version: Option<SharedString>,
}

pub(crate) struct PopoutTabInit {
    pub(crate) parent: WeakEntity<StudioView>,
    pub(crate) space_id: String,
    pub(crate) tab_id: String,
    pub(crate) initial_sql: String,
    pub(crate) initial_context: PopoutLiveContext,
    pub(crate) initial_runtime: TabRuntime,
    pub(crate) snippets: Vec<SnippetRecord>,
    pub(crate) catalog: ProviderCatalog,
    pub(crate) store: Arc<StudioStore>,
    pub(crate) sessions: Arc<SessionManager>,
    pub(crate) app_icon: Arc<Image>,
}

pub struct PopoutTabView {
    focus_handle: FocusHandle,
    parent: WeakEntity<StudioView>,
    space_id: String,
    tab_id: String,
    fallback_context: PopoutLiveContext,
    catalog: ProviderCatalog,
    store: Arc<StudioStore>,
    sessions: Arc<SessionManager>,
    app_icon: Arc<Image>,
    editor_state: Entity<EditorState>,
    editor_cursor_view: Entity<EditorCursorPositionView>,
    editor_sync_gen: u64,
    editor_sync_dirty: bool,
    completion_snapshot: Arc<RwLock<CompletionSnapshot>>,
    _editor_sub: Subscription,
    tab_runtime: TabRuntime,
    result_tables: HashMap<String, Entity<ResultGridState>>,
    grid_autoscroll: Option<GridAutoscrollState>,
    db_dropdown_open: bool,
    copied_toast: bool,
    docked_back: bool,
}

impl PopoutTabView {
    pub(crate) fn new(init: PopoutTabInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = init
            .catalog
            .find(&init.initial_context.profile.provider_id)
            .map(|p| p.editor_language())
            .unwrap_or_else(|| Arc::new(SqlLanguage::tsql()));
        let dialect_snippets =
            snippets_for_dialect(&init.snippets, &init.initial_context.profile.provider_id);

        let completion_snapshot = Arc::new(RwLock::new(CompletionSnapshot {
            tables: Arc::clone(&init.initial_context.schema),
            databases: Arc::clone(&init.initial_context.databases),
            language,
            snippets: Arc::new(dialect_snippets),
        }));
        let provider_ref = completion_snapshot.clone();
        let pending_post_insert: Arc<RwLock<HashMap<String, PostInsertAction>>> =
            Arc::new(RwLock::new(HashMap::new()));

        let editor_state = cx.new(|cx| {
            let mut ed = EditorState::new(window, cx)
                .language("sql")
                .placeholder("-- Write SQL here. Ctrl+Enter runs statement under caret, F5 runs all.")
                .default_value(init.initial_sql);
            ed.lsp_mut().completion_provider = Some(Rc::new(SqlCompletionProvider::new(
                provider_ref,
                pending_post_insert,
            )));
            ed
        });
        editor_state.update(cx, |ed, cx| ed.focus(window, cx));

        let editor_cursor_view = cx.new(|cx| EditorCursorPositionView::new(editor_state.clone(), cx));

        let _editor_sub = cx.subscribe(&editor_state, |this, _entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.editor_sync_dirty = true;
                this.schedule_editor_sync(cx);
            }
        });

        let weak_self = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_window, cx| {
            let _ = weak_self.update(cx, |this, cx| {
                this.finish_close(false, cx);
            });
            true
        });

        Self {
            focus_handle: cx.focus_handle(),
            parent: init.parent,
            space_id: init.space_id,
            tab_id: init.tab_id,
            fallback_context: init.initial_context,
            catalog: init.catalog,
            store: init.store,
            sessions: init.sessions,
            app_icon: init.app_icon,
            editor_state,
            editor_cursor_view,
            editor_sync_gen: 0,
            editor_sync_dirty: false,
            completion_snapshot,
            _editor_sub,
            tab_runtime: init.initial_runtime,
            result_tables: HashMap::new(),
            grid_autoscroll: None,
            db_dropdown_open: false,
            copied_toast: false,
            docked_back: false,
        }
    }

    fn live_context(&self, cx: &App) -> PopoutLiveContext {
        self.parent
            .upgrade()
            .and_then(|parent| parent.read(cx).popout_context(&self.space_id, &self.tab_id))
            .unwrap_or_else(|| self.fallback_context.clone())
    }

    fn flush_editor_sync(&mut self, cx: &mut Context<Self>) {
        if !self.editor_sync_dirty {
            return;
        }
        self.editor_sync_dirty = false;
        let text = self.editor_state.read(cx).text().to_string();
        let space_id = self.space_id.clone();
        let tab_id = self.tab_id.clone();
        let _ = self.parent.update(cx, |studio, cx| {
            studio.sync_popout_tab_content(&space_id, &tab_id, text, cx);
        });
    }

    fn schedule_editor_sync(&mut self, cx: &mut Context<Self>) {
        self.editor_sync_gen = self.editor_sync_gen.wrapping_add(1);
        let sync_gen = self.editor_sync_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.editor_sync_gen == sync_gen {
                    this.flush_editor_sync(cx);
                }
            });
        })
        .detach();
    }

    fn finish_close(&mut self, activate_main: bool, cx: &mut Context<Self>) {
        if self.docked_back {
            return;
        }
        self.docked_back = true;
        self.editor_sync_dirty = false;
        self.grid_autoscroll = None;
        let latest_sql = self.editor_state.read(cx).text().to_string();
        let runtime = std::mem::take(&mut self.tab_runtime);
        let space_id = self.space_id.clone();
        let tab_id = self.tab_id.clone();
        for (_, table) in self.result_tables.drain() {
            table.update(cx, |state, _| {
                state.delegate_mut().detach_for_drop();
            });
        }
        let _ = self.parent.update(cx, |studio, cx| {
            studio.on_popout_window_closed(
                &space_id,
                &tab_id,
                latest_sql,
                runtime,
                activate_main,
                cx,
            );
        });
    }

    fn dock_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_close(true, cx);
        window.remove_window();
    }

    fn select_database(&mut self, db_name: String, cx: &mut Context<Self>) {
        self.db_dropdown_open = false;
        self.fallback_context.database = Some(db_name.clone());
        let space_id = self.space_id.clone();
        self.flush_editor_sync(cx);
        let tab_id = self.tab_id.clone();
        let _ = self.parent.update(cx, |studio, cx| {
            studio.set_popout_tab_database(&space_id, &tab_id, db_name, cx);
        });
        cx.notify();
    }

    fn sync_completion_schema(&self, ctx: &PopoutLiveContext) {
        if let Ok(mut guard) = self.completion_snapshot.write() {
            if !Arc::ptr_eq(&guard.tables, &ctx.schema) {
                guard.tables = Arc::clone(&ctx.schema);
            }
            if !Arc::ptr_eq(&guard.databases, &ctx.databases) {
                guard.databases = Arc::clone(&ctx.databases);
            }
        }
    }

    fn ensure_result_table(
        &mut self,
        result_id: &str,
        result: &Arc<QueryResult>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ResultGridState> {
        if let Some(existing) = self.result_tables.get(result_id)
            && existing.read(cx).delegate().is_same_result(result)
        {
            return existing.clone();
        }

        let delegate = ResultTableDelegate::from_result(Arc::clone(result));
        let table = cx.new(|cx| ResultGridState::new(delegate, window, cx));
        self.result_tables.insert(result_id.to_string(), table.clone());
        table
    }

    fn evict_result_table(&mut self, result_id: &str, cx: &mut Context<Self>) {
        if let Some(table) = self.result_tables.remove(result_id) {
            table.update(cx, |state, _| {
                state.delegate_mut().detach_for_drop();
            });
        }
    }

    fn toggle_results_pane(&mut self, cx: &mut Context<Self>) {
        if self.tab_runtime.results.is_empty() {
            return;
        }
        self.tab_runtime.results_dismissed = !self.tab_runtime.results_dismissed;
        cx.notify();
    }

    fn cancel_query(&mut self, cx: &mut Context<Self>) {
        self.sessions.cancel_tab_query(self.tab_id.clone());
        self.tab_runtime.running = false;
        self.tab_runtime.last_summary = Some("Cancelled".into());
        cx.notify();
    }

    fn run_query(
        &mut self,
        statement_at_caret: bool,
        append_result: bool,
        cx: &mut Context<Self>,
    ) {
        let ctx = self.live_context(cx);
        self.fallback_context = ctx.clone();

        if ctx.connection_state != ConnectionState::Connected {
            if let Some(old) = self.tab_runtime.apply_results(
                vec![QueryResult::error(
                    "Workspace is disconnected. Connect it in the main window first.",
                    Duration::ZERO,
                    ctx.database.clone(),
                )],
                append_result,
            ) {
                self.evict_result_table(&old.id, cx);
            }
            cx.notify();
            return;
        }

        let (full_sql, cursor_offset, selected_range) = {
            let ed = self.editor_state.read(cx);
            (ed.value().to_string(), ed.cursor(), ed.selected_range())
        };

        let language = self
            .catalog
            .find(&ctx.profile.provider_id)
            .map(|p| p.editor_language())
            .unwrap_or_else(|| Arc::new(SqlLanguage::tsql()));

        let sql_to_run = if selected_range.start < selected_range.end
            && selected_range.end <= full_sql.len()
        {
            full_sql[selected_range].to_string()
        } else if statement_at_caret {
            language
                .statement_at(&full_sql, cursor_offset)
                .map(|s| s.text)
                .unwrap_or(full_sql)
        } else {
            full_sql
        };

        self.flush_editor_sync(cx);
        let tab_id = self.tab_id.clone();
        let space_id = self.space_id.clone();
        let space_name = ctx.space_name.clone();
        let provider_id = ctx.profile.provider_id.clone();
        let database = ctx.database.clone();
        let logged_sql = sql_to_run.clone();
        let started_at = Instant::now();

        self.tab_runtime.running = true;
        self.tab_runtime.last_summary = Some("Running…".into());
        cx.notify();

        let rx = self.sessions.execute_tab_query(
            tab_id.clone(),
            ctx.profile,
            database.clone(),
            sql_to_run,
            QueryExecutionOptions::default(),
        );

        cx.spawn(async move |this, cx| {
            let outcome = rx.await;
            let wall_ms = started_at.elapsed().as_millis() as i64;
            let _ = this.update(cx, |this, cx| {
                this.tab_runtime.running = false;
                this.tab_runtime.results_dismissed = false;

                match outcome {
                    Ok(Ok(results)) => {
                        let total_rows: usize = results.iter().map(|r| r.rows.len()).sum();
                        let total_ms: u128 = results.iter().map(|r| r.elapsed.as_millis()).sum();
                        let first_error = results
                            .iter()
                            .find(|r| r.is_error)
                            .map(|r| r.message.clone());
                        let truncated = results.iter().find(|r| r.is_truncated);
                        let status = if first_error.is_some() {
                            run_status::FAILED
                        } else {
                            run_status::OK
                        };
                        let duration_ms = if total_ms > 0 {
                            total_ms as i64
                        } else {
                            wall_ms
                        };

                        this.tab_runtime.last_summary = Some(
                            if first_error.is_some() {
                                format!("Failed · {duration_ms} ms")
                            } else {
                                format!("{total_rows} rows · {duration_ms} ms")
                            }
                            .into(),
                        );

                        this.store.log_run(&RunLogRecord::new_user_run(
                            Some(space_id.clone()),
                            Some(space_name.clone()),
                            database.clone(),
                            Some(provider_id.clone()),
                            Some(tab_id.clone()),
                            logged_sql.clone(),
                            status,
                            first_error,
                            duration_ms,
                            total_rows as i64,
                            truncated.and_then(|r| r.row_limit).map(|l| l as i64),
                            truncated.is_some(),
                        ));

                        if let Some(old) = this.tab_runtime.apply_results(results, append_result) {
                            this.evict_result_table(&old.id, cx);
                        }
                    }
                    Ok(Err(err)) => {
                        let err_msg = err.to_string();
                        this.tab_runtime.last_summary = Some("Error".into());
                        this.store.log_run(&RunLogRecord::new_user_run(
                            Some(space_id.clone()),
                            Some(space_name.clone()),
                            database.clone(),
                            Some(provider_id.clone()),
                            Some(tab_id.clone()),
                            logged_sql.clone(),
                            run_status::FAILED,
                            Some(err_msg.clone()),
                            wall_ms,
                            0,
                            None,
                            false,
                        ));
                        if let Some(old) = this.tab_runtime.apply_results(
                            vec![QueryResult::error(
                                err_msg,
                                started_at.elapsed(),
                                database.clone(),
                            )],
                            append_result,
                        ) {
                            this.evict_result_table(&old.id, cx);
                        }
                    }
                    Err(_) => {
                        this.tab_runtime.last_summary = Some("Cancelled".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_active_tsv(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.tab_runtime.active_result() else {
            return;
        };
        let tsv = if let Some(table) = self.result_tables.get(&item.id) {
            let state = table.read(cx);
            if state.delegate().is_same_result(&item.result) {
                state.delegate().to_tsv()
            } else {
                ResultTableDelegate::from_result(Arc::clone(&item.result)).to_tsv()
            }
        } else {
            ResultTableDelegate::from_result(Arc::clone(&item.result)).to_tsv()
        };
        if tsv.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(tsv));
        self.copied_toast = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1600))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.copied_toast = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn active_table(&self) -> Option<Entity<ResultGridState>> {
        if self.tab_runtime.results_dismissed || self.tab_runtime.show_messages {
            return None;
        }
        let item = self.tab_runtime.active_result()?;
        self.result_tables.get(&item.id).cloned()
    }

    fn copy_grid_selection(&self, include_headers: bool, cx: &mut Context<Self>) {
        let Some(table) = self.active_table() else {
            return;
        };
        if let Some((tsv, _, _)) = table.read(cx).delegate().copy_selection(include_headers)
            && !tsv.is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(tsv));
        }
    }

    fn select_all_grid(&self, cx: &mut Context<Self>) {
        if let Some(table) = self.active_table() {
            table.update(cx, |t, cx| {
                t.delegate_mut().select_all();
                cx.notify();
            });
        }
    }

    fn extend_grid_selection(&self, dr: isize, dc: isize, cx: &mut Context<Self>) {
        if let Some(table) = self.active_table() {
            table.update(cx, |t, cx| {
                let d = t.delegate_mut();
                if let Some((r, c)) = d.focused_cell() {
                    let next_r = (r as isize + dr).max(0) as usize;
                    let next_c = (c as isize + dc).max(0) as usize;
                    d.select_cell(next_r, next_c, true);
                    cx.notify();
                }
            });
        }
    }

    fn start_result_grid_autoscroll(
        &mut self,
        result_id: String,
        table: Entity<ResultGridState>,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.db_dropdown_open = false;
        self.grid_autoscroll = start_grid_autoscroll(
            result_id,
            table,
            anchor,
            window,
            cx,
            |this, cx| this.step_result_grid_autoscroll(cx),
            |this, cx| this.cancel_result_grid_autoscroll(cx),
        );
        if self.grid_autoscroll.is_some() {
            cx.notify();
        }
    }

    fn cancel_result_grid_autoscroll(&mut self, cx: &mut Context<Self>) {
        if self.grid_autoscroll.take().is_some() {
            cx.notify();
        }
    }

    fn handle_result_grid_autoscroll_move(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) {
        let outcome = match self.grid_autoscroll.as_mut() {
            Some(state) => state.on_mouse_move(event.position, event.pressed_button),
            None => return,
        };
        match outcome {
            AutoscrollMoveOutcome::Cancel => {
                self.grid_autoscroll = None;
                cx.notify();
            }
            AutoscrollMoveOutcome::VisualChanged => {
                cx.notify();
            }
            AutoscrollMoveOutcome::Unchanged => {}
        }
    }

    fn handle_result_grid_autoscroll_middle_up(&mut self, cx: &mut Context<Self>) {
        let keep = self
            .grid_autoscroll
            .as_mut()
            .is_some_and(GridAutoscrollState::on_middle_mouse_up);
        if !keep && self.grid_autoscroll.take().is_some() {
            cx.notify();
        }
    }

    fn step_result_grid_autoscroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.grid_autoscroll.as_mut() else {
            return false;
        };
        let _ = tick_grid_autoscroll(state, cx);
        true
    }

    fn close_result_tab(&mut self, result_id: &str, cx: &mut Context<Self>) {
        if self
            .grid_autoscroll
            .as_ref()
            .is_some_and(|auto| auto.result_id == result_id)
        {
            self.grid_autoscroll = None;
        }
        if let Some(old) = self.tab_runtime.close_result(result_id) {
            self.evict_result_table(&old.id, cx);
        }
        cx.notify();
    }

    fn render_results_pane(
        &self,
        active_table_state: Option<&Entity<ResultGridState>>,
        arc: ArcSpaceTheme,
        palette: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_item = self.tab_runtime.active_result();
        let active_result = active_item.map(|item| item.result.as_ref());
        let active_result_id = self.tab_runtime.active_result_id.as_deref();
        let grid_message_count: usize = self
            .tab_runtime
            .results
            .iter()
            .filter(|item| !item.is_messages_only())
            .map(|item| item.result.messages.len())
            .sum();
        let has_grid = !self.tab_runtime.show_messages
            && active_result.is_some_and(|r| !r.is_error && !r.columns.is_empty());

        v_flex()
            .size_full()
            .rounded(px(10.0))
            .bg(arc.canvas_surface)
            .border_1()
            .border_color(palette.hairline_subtle)
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(36.0))
                    .px_3()
                    .border_b_1()
                    .border_color(palette.hairline_subtle)
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .id("popout-res-tabs-strip")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_x_scroll()
                            .items_center()
                            .gap_1()
                            .children(self.tab_runtime.results.iter().map(|item| {
                                let selected = !self.tab_runtime.show_messages
                                    && active_result_id == Some(item.id.as_str());
                                let is_err = item.result.is_error;
                                let detail = item.detail_label();
                                let show_detail = !detail.is_empty()
                                    && !detail.eq_ignore_ascii_case(&item.title);
                                let item_id_click = item.id.clone();
                                let item_id_mid = item.id.clone();
                                let item_id_close = item.id.clone();

                                h_flex()
                                    .id(SharedString::from(format!("popout-res-tab-{}", item.id)))
                                    .group("popout-res-tab")
                                    .relative()
                                    .flex_shrink_0()
                                    .h_full()
                                    .pl_2p5()
                                    .pr_1p5()
                                    .items_center()
                                    .gap_1p5()
                                    .cursor_pointer()
                                    .when(!selected, |d| d.hover(|s| s.bg(palette.subtle_hover)))
                                    .on_aux_click(cx.listener(
                                        move |this, event: &ClickEvent, _, cx| {
                                            if event.is_middle_click() {
                                                cx.stop_propagation();
                                                this.close_result_tab(&item_id_mid, cx);
                                            }
                                        },
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.tab_runtime.active_result_id =
                                            Some(item_id_click.clone());
                                        this.tab_runtime.show_messages = false;
                                        cx.notify();
                                    }))
                                    .when(is_err, |d| {
                                        d.child(
                                            div()
                                                .size(px(6.0))
                                                .rounded_full()
                                                .bg(palette.danger),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(if selected {
                                                gpui_kit::FontWeight::SEMIBOLD
                                            } else {
                                                gpui_kit::FontWeight::NORMAL
                                            })
                                            .text_color(if selected {
                                                if is_err {
                                                    palette.danger
                                                } else {
                                                    palette.text_primary
                                                }
                                            } else {
                                                palette.text_muted
                                            })
                                            .child(item.title.clone()),
                                    )
                                    .when(show_detail, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(palette.text_muted)
                                                .child(format!("· {detail}")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "popout-close-res-{}",
                                                item.id
                                            )))
                                            .size(px(18.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(!selected, |d| {
                                                d.invisible()
                                                    .group_hover("popout-res-tab", |s| s.visible())
                                            })
                                            .hover(|s| s.bg(palette.subtle_hover))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation();
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.close_result_tab(&item_id_close, cx);
                                            }))
                                            .child(
                                                Icon::new(IconName::X)
                                                    .size(px(10.0))
                                                    .text_color(palette.text_muted),
                                            ),
                                    )
                                    .when(selected, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .left_2()
                                                .right_2()
                                                .bottom_0()
                                                .h(px(2.0))
                                                .rounded_full()
                                                .bg(if is_err {
                                                    palette.danger
                                                } else {
                                                    arc.space_accent
                                                }),
                                        )
                                    })
                            }))
                            .when(grid_message_count > 0, |strip| {
                                let selected = self.tab_runtime.show_messages;
                                strip.child(
                                    h_flex()
                                        .id("popout-res-tab-messages")
                                        .relative()
                                        .flex_shrink_0()
                                        .h_full()
                                        .px_2p5()
                                        .items_center()
                                        .gap_1()
                                        .cursor_pointer()
                                        .when(!selected, |d| {
                                            d.hover(|s| s.bg(palette.subtle_hover))
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.tab_runtime.show_messages = true;
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if selected {
                                                    gpui_kit::FontWeight::SEMIBOLD
                                                } else {
                                                    gpui_kit::FontWeight::NORMAL
                                                })
                                                .text_color(if selected {
                                                    palette.text_primary
                                                } else {
                                                    palette.text_muted
                                                })
                                                .child(format!("Messages ({grid_message_count})")),
                                        )
                                        .when(selected, |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .left_2()
                                                    .right_2()
                                                    .bottom_0()
                                                    .h(px(2.0))
                                                    .rounded_full()
                                                    .bg(arc.space_accent),
                                            )
                                        }),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1()
                            .when(has_grid, |bar| {
                                bar.child(
                                    h_flex()
                                        .id("popout-copy-tsv")
                                        .h(px(24.0))
                                        .px_2()
                                        .rounded(px(5.0))
                                        .items_center()
                                        .gap_1()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.subtle_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.copy_active_tsv(cx);
                                        }))
                                        .child(
                                            Icon::new(if self.copied_toast {
                                                IconName::Check
                                            } else {
                                                IconName::Copy
                                            })
                                            .size(px(11.5))
                                            .text_color(if self.copied_toast {
                                                palette.success
                                            } else {
                                                palette.text_muted
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(if self.copied_toast {
                                                    palette.success
                                                } else {
                                                    palette.text_secondary
                                                })
                                                .child(if self.copied_toast {
                                                    "Copied"
                                                } else {
                                                    "Copy TSV"
                                                }),
                                        ),
                                )
                            })
                            .child(
                                Button::new("popout-dismiss-results")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .tooltip("Hide results (Ctrl+J)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.tab_runtime.results_dismissed = true;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child({
                if self.tab_runtime.show_messages {
                    let all_messages: Vec<String> = self
                        .tab_runtime
                        .results
                        .iter()
                        .flat_map(|item| item.result.messages.iter().cloned())
                        .collect();
                    let mono = cx.theme().mono_font_family.clone();
                    v_flex()
                        .id("popout-messages-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .p_3()
                        .gap_1()
                        .font_family(mono)
                        .text_xs()
                        .text_color(palette.text_secondary)
                        .children(all_messages.into_iter().map(|m| div().child(m)))
                        .into_any_element()
                } else if let Some(res) = active_result {
                    if res.is_error {
                        let mono = cx.theme().mono_font_family.clone();
                        v_flex()
                            .id("popout-error-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .p_4()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(palette.danger)
                                    .child("Query error"),
                            )
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_xs()
                                    .text_color(palette.text_primary)
                                    .child(res.message.clone()),
                            )
                            .into_any_element()
                    } else if let Some(table_state) = active_table_state {
                        let result_id_autoscroll = active_item
                            .map(|item| item.id.clone())
                            .unwrap_or_default();
                        let table_for_autoscroll = table_state.clone();
                        div()
                            .id(SharedString::from(format!(
                                "popout-res-grid-{result_id_autoscroll}"
                            )))
                            .size_full()
                            .overflow_hidden()
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(
                                    move |this, event: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.start_result_grid_autoscroll(
                                            result_id_autoscroll.clone(),
                                            table_for_autoscroll.clone(),
                                            event.position,
                                            window,
                                            cx,
                                        );
                                    },
                                ),
                            )
                            .child(table_state.clone())
                            .into_any_element()
                    } else {
                        let mono = cx.theme().mono_font_family.clone();
                        v_flex()
                            .id("popout-msg-only-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .p_4()
                            .gap_1()
                            .font_family(mono)
                            .text_xs()
                            .text_color(palette.text_secondary)
                            .children(if res.messages.is_empty() {
                                vec![div().child(res.message.clone())]
                            } else {
                                res.messages.iter().map(|m| div().child(m.clone())).collect()
                            })
                            .into_any_element()
                    }
                } else {
                    div().into_any_element()
                }
            }))
    }
}

impl Focusable for PopoutTabView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PopoutTabView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ctx = self.live_context(cx);
        self.fallback_context = ctx.clone();
        self.sync_completion_schema(&ctx);

        let palette = StudioPalette::for_window(ctx.theme, window);
        let arc = ArcSpaceTheme::for_window(&ctx.space_color, ctx.theme, window);
        let space_dot = parse_hex_color(&ctx.space_color);
        let is_macos = cfg!(target_os = "macos");
        let is_linux = cfg!(target_os = "linux");

        let active_grid = if !self.tab_runtime.results_dismissed && !self.tab_runtime.show_messages
        {
            self.tab_runtime
                .active_result()
                .filter(|item| !item.result.is_error && !item.result.columns.is_empty())
                .map(|item| (item.id.clone(), Arc::clone(&item.result)))
                .map(|(id, result)| {
                    let table = self.ensure_result_table(&id, &result, window, cx);
                    (id, table)
                })
        } else {
            None
        };
        if let Some(auto) = self.grid_autoscroll.as_ref()
            && !active_grid
                .as_ref()
                .is_some_and(|(id, _)| id == &auto.result_id)
        {
            self.grid_autoscroll = None;
        }
        let active_table_state = active_grid.map(|(_, table)| table);

        let is_running = self.tab_runtime.running;
        let has_results = !self.tab_runtime.results.is_empty();
        let show_results = has_results && !self.tab_runtime.results_dismissed;
        let has_dismissed_results = has_results && self.tab_runtime.results_dismissed;
        let can_pick_db =
            ctx.connection_state == ConnectionState::Connected && !ctx.databases.is_empty();

        let left_status = match ctx.connection_state {
            ConnectionState::Connected => {
                if let Some(summary) = self.tab_runtime.last_summary.as_deref() {
                    if let Some(db_name) = ctx.database.as_deref() {
                        format!("Connected · {db_name} · {summary}")
                    } else {
                        format!("Connected · {summary}")
                    }
                } else if let Some(ver) = ctx.server_version.as_deref() {
                    format!("Connected · {ver}")
                } else {
                    "Connected".to_string()
                }
            }
            ConnectionState::Connecting => "Connecting…".to_string(),
            ConnectionState::Faulted => "Connection failed".to_string(),
            ConnectionState::Disconnected => "Disconnected".to_string(),
        };

        let key_ctx = if self.db_dropdown_open || self.grid_autoscroll.is_some() {
            "Studio StudioModal"
        } else {
            "Studio"
        };

        v_flex()
            .id("popout-tab-root")
            .track_focus(&self.focus_handle)
            .key_context(key_ctx)
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    if this.grid_autoscroll.is_some() {
                        cx.stop_propagation();
                        this.handle_result_grid_autoscroll_middle_up(cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &RunStatement, _, cx| {
                this.run_query(true, false, cx);
            }))
            .on_action(cx.listener(|this, _: &RunStatementNewResult, _, cx| {
                this.run_query(true, true, cx);
            }))
            .on_action(cx.listener(|this, _: &RunAll, _, cx| {
                this.run_query(false, false, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleResults, _, cx| {
                this.toggle_results_pane(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.dock_back(window, cx);
            }))
            .on_action(cx.listener(|this, _: &AcceptCompletionOrIndent, window, cx| {
                if this.editor_state.read(cx).completion_menu_state().open {
                    window.dispatch_action(
                        Box::new(Enter {
                            secondary: false,
                            shift: false,
                        }),
                        cx,
                    );
                } else {
                    window.dispatch_action(Box::new(IndentInline), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DismissModal, _, cx| {
                if this.grid_autoscroll.is_some() {
                    this.cancel_result_grid_autoscroll(cx);
                } else if this.db_dropdown_open {
                    this.db_dropdown_open = false;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &GridEscape, _, cx| {
                if this.grid_autoscroll.is_some() {
                    this.cancel_result_grid_autoscroll(cx);
                } else if let Some(table) = this.active_table() {
                    table.update(cx, |t, cx| {
                        t.clear_selection(cx);
                        cx.notify();
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &GridCopy, _, cx| {
                this.copy_grid_selection(false, cx);
            }))
            .on_action(cx.listener(|this, _: &GridCopyWithHeaders, _, cx| {
                this.copy_grid_selection(true, cx);
            }))
            .on_action(cx.listener(|this, _: &GridSelectAll, _, cx| {
                this.select_all_grid(cx);
            }))
            .on_action(cx.listener(|this, _: &GridExtendUp, _, cx| {
                this.extend_grid_selection(-1, 0, cx);
            }))
            .on_action(cx.listener(|this, _: &GridExtendDown, _, cx| {
                this.extend_grid_selection(1, 0, cx);
            }))
            .on_action(cx.listener(|this, _: &GridExtendLeft, _, cx| {
                this.extend_grid_selection(0, -1, cx);
            }))
            .on_action(cx.listener(|this, _: &GridExtendRight, _, cx| {
                this.extend_grid_selection(0, 1, cx);
            }))
            .relative()
            .size_full()
            .bg(arc.frame_bg)
            .text_color(palette.text_primary)
            .overflow_hidden()
            .child(
                h_flex()
                    .id("popout-titlebar")
                    .w_full()
                    .h(px(36.0))
                    .flex_shrink_0()
                    .items_center()
                    .when(is_macos, |el| el.pl(px(76.0)))
                    .when(!is_macos, |el| el.pl(px(12.0)))
                    .child(
                        h_flex()
                            .id("popout-drag-region")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .items_center()
                            .gap(px(8.0))
                            .window_control_area(WindowControlArea::Drag)
                            .when(is_macos, |el| {
                                el.on_double_click(|_, window, _| window.titlebar_double_click())
                            })
                            .when(is_linux, |el| {
                                el.on_double_click(|_, window, _| window.zoom_window())
                            })
                            .child(img(self.app_icon.clone()).size(px(15.0)).rounded(px(4.0)))
                            .child(div().size(px(7.0)).rounded_full().bg(space_dot))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(arc.chrome_text_secondary)
                                    .child(ctx.space_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(arc.chrome_text_muted)
                                    .child("/"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(arc.chrome_text)
                                    .truncate()
                                    .child(ctx.tab_title.clone()),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("popout-dock-back-btn")
                            .h(px(24.0))
                            .px(px(9.0))
                            .mr(px(6.0))
                            .rounded(px(7.0))
                            .bg(arc.url_bar_bg)
                            .border_1()
                            .border_color(arc.url_bar_border)
                            .items_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(arc.url_bar_hover))
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dock_back(window, cx);
                            }))
                            .child(
                                Icon::new(IconName::SquareArrowDownLeft)
                                    .size(px(12.0))
                                    .text_color(arc.chrome_text_secondary),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(arc.chrome_text)
                                    .child("Dock back"),
                            ),
                    )
                    .child(render_window_controls(
                        "popout",
                        arc.chrome_text_secondary,
                        arc.tab_hover_bg,
                        arc.dock_active_bg,
                        arc.chrome_text,
                        window,
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .mx(px(8.0))
                    .mb(px(8.0))
                    .rounded(px(12.0))
                    .bg(arc.canvas_bg)
                    .border_1()
                    .border_color(arc.canvas_border)
                    .shadow_sm()
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .h(px(42.0))
                            .pl(px(16.0))
                            .pr(px(12.0))
                            .border_b_1()
                            .border_color(palette.hairline_subtle)
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(palette.text_primary)
                                            .truncate()
                                            .child(ctx.tab_title.clone()),
                                    )
                                    .when_some(ctx.database.clone(), |el, db| {
                                        el.child(
                                            h_flex()
                                                .id("popout-db-pill")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(7.0))
                                                .bg(arc.space_accent_soft)
                                                .items_center()
                                                .gap(px(5.0))
                                                .when(can_pick_db, |pill| {
                                                    pill.cursor_pointer()
                                                        .hover(|s| {
                                                            s.bg(arc.space_accent.opacity(0.24))
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.db_dropdown_open =
                                                                !this.db_dropdown_open;
                                                            cx.notify();
                                                        }))
                                                })
                                                .child(
                                                    Icon::new(IconName::Database)
                                                        .size(px(11.0))
                                                        .text_color(arc.space_accent),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .text_color(arc.space_accent)
                                                        .child(db),
                                                )
                                                .when(can_pick_db, |pill| {
                                                    pill.child(
                                                        Icon::new(IconName::ChevronDown)
                                                            .size(px(10.5))
                                                            .text_color(arc.space_accent),
                                                    )
                                                }),
                                        )
                                    }),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .when(is_running, |el| {
                                        el.child(
                                            h_flex()
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(7.0))
                                                .bg(palette.warning.opacity(0.14))
                                                .gap_1p5()
                                                .items_center()
                                                .child(Spinner::new().xsmall())
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .text_color(palette.warning)
                                                        .child("Running…"),
                                                ),
                                        )
                                    })
                                    .when(has_results, |el| {
                                        el.child(
                                            div()
                                                .id("popout-toggle-results")
                                                .size(px(28.0))
                                                .rounded(px(7.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .when(show_results, |d| {
                                                    d.bg(arc.space_accent_soft)
                                                })
                                                .hover(|s| s.bg(palette.subtle_hover))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_results_pane(cx);
                                                }))
                                                .child(
                                                    Icon::new(if show_results {
                                                        IconName::PanelBottomClose
                                                    } else {
                                                        IconName::PanelBottomOpen
                                                    })
                                                    .size(px(14.0))
                                                    .text_color(if show_results {
                                                        arc.space_accent
                                                    } else {
                                                        palette.text_secondary
                                                    }),
                                                ),
                                        )
                                    })
                                    .child(
                                        Button::new("popout-run-all")
                                            .ghost()
                                            .xsmall()
                                            .w(px(30.0))
                                            .h(px(28.0))
                                            .icon(IconName::FastForward)
                                            .disabled(is_running)
                                            .tooltip("Run entire script (F5)")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.run_query(false, false, cx);
                                            })),
                                    )
                                    .child(if is_running {
                                        div()
                                            .id("popout-stop")
                                            .w(px(32.0))
                                            .h(px(28.0))
                                            .rounded(px(8.0))
                                            .bg(palette.danger)
                                            .hover(|s| s.bg(palette.danger.opacity(0.88)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cancel_query(cx);
                                            }))
                                            .child(
                                                Icon::new(IconName::Square)
                                                    .size(px(12.0))
                                                    .text_color(rgb(0xFFFFFF)),
                                            )
                                            .into_any_element()
                                    } else {
                                        div()
                                            .id("popout-run")
                                            .w(px(32.0))
                                            .h(px(28.0))
                                            .rounded(px(8.0))
                                            .bg(palette.accent)
                                            .hover(|s| s.bg(palette.accent_hover))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.run_query(true, false, cx);
                                            }))
                                            .child(
                                                Icon::new(IconName::Play)
                                                    .size(px(13.0))
                                                    .text_color(palette.accent_on),
                                            )
                                            .into_any_element()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .p(px(10.0))
                            .child(if show_results {
                                v_resizable("popout-editor-results-split")
                                    .child(
                                        resizable_panel().size(px(320.0)).child(
                                            div().size_full().pb(px(5.0)).child(
                                                div()
                                                    .relative()
                                                    .size_full()
                                                    .rounded(px(10.0))
                                                    .bg(arc.canvas_surface)
                                                    .border_1()
                                                    .border_color(palette.hairline_subtle)
                                                    .overflow_hidden()
                                                    .child(
                                                        Editor::new(&self.editor_state)
                                                            .appearance(false)
                                                            .bordered(false)
                                                            .h_full(),
                                                    )
                                                    .when(is_running, |el| {
                                                        el.child(
                                                            div()
                                                                .absolute()
                                                                .left_0()
                                                                .right_0()
                                                                .top_0()
                                                                .h(px(2.0))
                                                                .bg(palette.accent),
                                                        )
                                                    }),
                                            ),
                                        ),
                                    )
                                    .child(
                                        resizable_panel().size(px(280.0)).child(
                                            div().size_full().pt(px(5.0)).child(
                                                self.render_results_pane(
                                                    active_table_state.as_ref(),
                                                    arc,
                                                    palette,
                                                    cx,
                                                ),
                                            ),
                                        ),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .relative()
                                    .size_full()
                                    .rounded(px(10.0))
                                    .bg(arc.canvas_surface)
                                    .border_1()
                                    .border_color(palette.hairline_subtle)
                                    .overflow_hidden()
                                    .child(
                                        Editor::new(&self.editor_state)
                                            .appearance(false)
                                            .bordered(false)
                                            .h_full(),
                                    )
                                    .when(is_running, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .right_0()
                                                .top_0()
                                                .h(px(2.0))
                                                .bg(palette.accent),
                                        )
                                    })
                                    .into_any_element()
                            }),
                    )
                    .child(
                        h_flex()
                            .h(px(28.0))
                            .px(px(14.0))
                            .bg(transparent_black())
                            .border_t_1()
                            .border_color(palette.hairline_subtle)
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .text_size(px(11.0))
                            .child(
                                div()
                                    .text_color(palette.text_secondary)
                                    .truncate()
                                    .child(left_status),
                            )
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_3()
                                    .when(has_dismissed_results, |row| {
                                        row.child(
                                            div()
                                                .id("popout-status-show-results")
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(5.0))
                                                .text_size(px(10.5))
                                                .text_color(arc.space_accent)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(palette.subtle_hover))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_results_pane(cx);
                                                }))
                                                .child("Show results"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_color(palette.text_muted)
                                            .child(self.editor_cursor_view.clone()),
                                    ),
                            ),
                    ),
            )
            .when(self.db_dropdown_open && can_pick_db, |el| {
                let selected_db = ctx.database.as_deref();
                el.child(
                    div()
                        .id("popout-db-backdrop")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.db_dropdown_open = false;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.db_dropdown_open = false;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(|this, _, _, cx| {
                                this.db_dropdown_open = false;
                                cx.notify();
                            }),
                        )
                        .child(animate_positioned_card_enter(
                            v_flex()
                                .id("popout-db-flyout")
                                .absolute()
                                .top(px(80.0))
                                .left(px(24.0))
                                .w(px(230.0))
                                .max_h(px(260.0))
                                .overflow_y_scroll()
                                .p(px(6.0))
                                .rounded(px(12.0))
                                .bg(arc.palette_bg)
                                .border_1()
                                .border_color(arc.palette_border)
                                .shadow_2xl()
                                .gap(px(2.0))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_down(MouseButton::Right, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_mouse_down(MouseButton::Middle, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .children(ctx.databases.iter().map(|db| {
                                    let db_name = db.name.clone();
                                    let is_selected = selected_db
                                        .is_some_and(|cur| cur.eq_ignore_ascii_case(&db_name));
                                    let accessible = db.is_accessible;
                                    h_flex()
                                        .id(SharedString::from(format!("popout-db-opt-{db_name}")))
                                        .h(px(32.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(12.5))
                                        .when(accessible, |d| {
                                            d.cursor_pointer()
                                                .hover(|s| s.bg(arc.palette_surface))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_database(db_name.clone(), cx);
                                                }))
                                        })
                                        .when(is_selected, |d| {
                                            d.bg(arc.space_accent_soft)
                                                .text_color(palette.text_primary)
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        })
                                        .when(!accessible, |d| {
                                            d.text_color(palette.text_muted.opacity(0.5))
                                        })
                                        .child(div().truncate().child(if accessible {
                                            db.name.clone()
                                        } else {
                                            format!("{} (no access)", db.name)
                                        }))
                                        .when(is_selected, |d| {
                                            d.child(
                                                Icon::new(IconName::Check)
                                                    .size(px(12.5))
                                                    .text_color(arc.space_accent),
                                            )
                                        })
                                })),
                            "popout-db-enter",
                            80.0,
                            -6.0,
                        )),
                )
            })
            .when_some(self.grid_autoscroll.as_ref(), |el, auto| {
                el.child(render_grid_autoscroll_overlay(
                    auto,
                    arc.space_accent,
                    palette,
                    cx,
                    |this, event, cx| this.handle_result_grid_autoscroll_move(event, cx),
                    |this, _, cx| this.handle_result_grid_autoscroll_middle_up(cx),
                    |this, cx| this.cancel_result_grid_autoscroll(cx),
                ))
            })
    }
}
