use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::ScrollbarHandle;
use gpui_kit::base::actions::{
    SelectDown, SelectFirst, SelectLast, SelectNextColumn, SelectPageDown, SelectPageUp,
    SelectPrevColumn, SelectUp,
};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::table::TableEvent;
use gpui_kit::component::theme::ActiveTheme;
use gpui_kit::{
    App, BorderStyle, Bounds, ContentMask, Context, CursorStyle, EventEmitter, FocusHandle,
    Focusable, Font, FontFeatures, FontStyle, FontWeight, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Point, Render, ScrollEvent, ShapedLine, SharedString, Size,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, TextAlign, TextRun, Window,
    canvas, div, fill, outline, point, px, size,
};

use crate::results_table::ResultTableDelegate;

const HEADER_HEIGHT_PX: f32 = 30.0;
const ROW_HEIGHT_PX: f32 = 26.0;
const CELL_PAD_X_PX: f32 = 8.0;
const MIN_COL_WIDTH_PX: f32 = 72.0;
const MAX_COL_WIDTH_PX: f32 = 640.0;
const RESIZE_HANDLE_TOLERANCE_PX: f32 = 5.0;
const HEADER_DRAG_THRESHOLD_PX: f32 = 6.0;
const WHEEL_LINE_HEIGHT_PX: f32 = ROW_HEIGHT_PX * 3.0;
const MAX_SHAPED_CACHE_ENTRIES: usize = 6_144;
const TRAILING_SCROLL_PAD_PX: f32 = 16.0;

#[derive(Debug, Clone)]
struct GridScrollInner {
    offset: Point<Pixels>,
    viewport_bounds: Bounds<Pixels>,
    content_size: Size<Pixels>,
}

impl Default for GridScrollInner {
    fn default() -> Self {
        Self {
            offset: Point::default(),
            viewport_bounds: Bounds::default(),
            content_size: Size::default(),
        }
    }
}

#[derive(Clone, Default)]
pub struct GridScrollHandle(Rc<RefCell<GridScrollInner>>);

impl GridScrollHandle {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(GridScrollInner::default())))
    }

    pub fn offset(&self) -> Point<Pixels> {
        self.0.borrow().offset
    }

    pub fn max_offset(&self) -> Point<Pixels> {
        let inner = self.0.borrow();
        let max_x = (inner.content_size.width - inner.viewport_bounds.size.width).max(px(0.0));
        let max_y = (inner.content_size.height - inner.viewport_bounds.size.height).max(px(0.0));
        point(max_x, max_y)
    }

    pub fn viewport_size(&self) -> Size<Pixels> {
        self.0.borrow().viewport_bounds.size
    }

    pub fn set_offset_clamped(&self, next: Point<Pixels>) -> bool {
        let mut inner = self.0.borrow_mut();
        let max_x = (inner.content_size.width - inner.viewport_bounds.size.width).max(px(0.0));
        let max_y = (inner.content_size.height - inner.viewport_bounds.size.height).max(px(0.0));
        let clamped = point(next.x.clamp(-max_x, px(0.0)), next.y.clamp(-max_y, px(0.0)));
        if (f32::from(clamped.x) - f32::from(inner.offset.x)).abs() > 1e-4
            || (f32::from(clamped.y) - f32::from(inner.offset.y)).abs() > 1e-4
        {
            inner.offset = clamped;
            true
        } else {
            false
        }
    }

    fn sync_geometry(&self, viewport_bounds: Bounds<Pixels>, content_size: Size<Pixels>) {
        let mut inner = self.0.borrow_mut();
        inner.viewport_bounds = viewport_bounds;
        inner.content_size = content_size;
        let max_x = (content_size.width - viewport_bounds.size.width).max(px(0.0));
        let max_y = (content_size.height - viewport_bounds.size.height).max(px(0.0));
        inner.offset = point(
            inner.offset.x.clamp(-max_x, px(0.0)),
            inner.offset.y.clamp(-max_y, px(0.0)),
        );
    }
}

impl ScrollbarHandle for GridScrollHandle {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().viewport_bounds
    }

    fn offset(&self) -> Point<Pixels> {
        self.0.borrow().offset
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let _ = self.set_offset_clamped(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        self.0.borrow().content_size
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum CellTextStyle {
    Data,
    DataDeleted,
    Null,
    NullDeleted,
    RowNumber,
    RowNumberDeleted,
    HeaderName,
    HeaderType,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CellShapeKey {
    text: SharedString,
    style: CellTextStyle,
}

#[derive(Default)]
struct ShapedCellCache {
    theme_key: u64,
    entries: HashMap<CellShapeKey, ShapedLine>,
}

impl ShapedCellCache {
    fn ensure_theme(&mut self, theme_key: u64) {
        if self.theme_key != theme_key {
            self.theme_key = theme_key;
            self.entries.clear();
        }
    }

    fn get_or_shape(
        &mut self,
        text: &SharedString,
        style: CellTextStyle,
        font_size: Pixels,
        font: &Font,
        color: Hsla,
        strikethrough: bool,
        window: &Window,
    ) -> &ShapedLine {
        let key = CellShapeKey {
            text: text.clone(),
            style,
        };
        if self.entries.contains_key(&key) {
            return self.entries.get(&key).expect("checked present");
        }
        if self.entries.len() >= MAX_SHAPED_CACHE_ENTRIES {
            self.entries.clear();
        }
        let clean = sanitize_single_line(text);
        let run = TextRun {
            len: clean.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: strikethrough.then_some(StrikethroughStyle {
                thickness: px(1.0),
                color: Some(color),
            }),
        };
        let shaped = window
            .text_system()
            .shape_line(clean, font_size, &[run], None);
        self.entries.entry(key).or_insert(shaped)
    }

    fn clear(&mut self) {
        self.entries.clear();
    }
}

fn sanitize_single_line(text: &SharedString) -> SharedString {
    if !text.contains(['\n', '\r']) {
        return text.clone();
    }
    let mut cleaned = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' | '\r' => cleaned.push(' '),
            other => cleaned.push(other),
        }
    }
    SharedString::from(cleaned)
}

#[derive(Debug, Clone, Copy)]
struct ResizeDragState {
    vis_col: usize,
    start_x: f32,
    orig_width: f32,
}

#[derive(Debug, Clone, Copy)]
struct HeaderDragState {
    vis_col: usize,
    start_x: f32,
    dragging: bool,
    drop_gap: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
enum DragSelectMode {
    Cells,
    Rows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitRegion {
    CornerHeader,
    ResizeHandle(usize),
    ColumnHeader(usize),
    GutterCell(usize),
    DataCell(usize, usize),
    Empty,
}

#[derive(Clone)]
struct GridPaletteColors {
    table_bg: Hsla,
    table_head_bg: Hsla,
    table_even_bg: Hsla,
    table_hover_bg: Hsla,
    table_active_bg: Hsla,
    table_active_border: Hsla,
    border: Hsla,
    row_border: Hsla,
    foreground: Hsla,
    muted_foreground: Hsla,
    primary: Hsla,
    danger: Hsla,
    mono_family: SharedString,
    ui_family: SharedString,
    theme_key: u64,
}

impl GridPaletteColors {
    fn from_app(cx: &App) -> Self {
        let theme = cx.theme();
        let mut hasher = DefaultHasher::new();
        theme.mono_font_family.hash(&mut hasher);
        theme.font_family.hash(&mut hasher);
        hash_hsla(theme.foreground, &mut hasher);
        hash_hsla(theme.muted_foreground, &mut hasher);
        hash_hsla(theme.danger, &mut hasher);
        hash_hsla(theme.primary, &mut hasher);
        Self {
            table_bg: *theme.tokens.table,
            table_head_bg: *theme.tokens.table_head,
            table_even_bg: *theme.tokens.table_even,
            table_hover_bg: *theme.tokens.table_hover,
            table_active_bg: *theme.tokens.table_active,
            table_active_border: theme.table_active_border,
            border: theme.border,
            row_border: theme.table_row_border,
            foreground: theme.foreground,
            muted_foreground: theme.muted_foreground,
            primary: theme.primary,
            danger: theme.danger,
            mono_family: theme.mono_font_family.clone(),
            ui_family: theme.font_family.clone(),
            theme_key: hasher.finish(),
        }
    }
}

fn hash_hsla(color: Hsla, hasher: &mut DefaultHasher) {
    color.h.to_bits().hash(hasher);
    color.s.to_bits().hash(hasher);
    color.l.to_bits().hash(hasher);
    color.a.to_bits().hash(hasher);
}

pub struct ResultGridState {
    focus_handle: FocusHandle,
    delegate: ResultTableDelegate,
    scroll_handle: GridScrollHandle,
    bounds: Bounds<Pixels>,
    gutter_width: f32,
    col_widths: Vec<f32>,
    col_offsets: Vec<f32>,
    selected_cell: Option<(usize, usize)>,
    hovered_row: Option<usize>,
    hovered_resize_handle: Option<usize>,
    resize_drag: Option<ResizeDragState>,
    header_drag: Option<HeaderDragState>,
    drag_select: Option<DragSelectMode>,
    shaped_cache: RefCell<ShapedCellCache>,
    null_label: SharedString,
    hash_label: SharedString,
}

impl EventEmitter<TableEvent> for ResultGridState {}

impl Focusable for ResultGridState {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ResultGridState {
    pub fn new(
        delegate: ResultTableDelegate,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let gutter_width = delegate.gutter_width();
        let col_widths = delegate.data_column_widths();
        let col_offsets = build_col_offsets(&col_widths);
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            delegate,
            scroll_handle: GridScrollHandle::new(),
            bounds: Bounds::default(),
            gutter_width,
            col_widths,
            col_offsets,
            selected_cell: None,
            hovered_row: None,
            hovered_resize_handle: None,
            resize_drag: None,
            header_drag: None,
            drag_select: None,
            shaped_cache: RefCell::new(ShapedCellCache::default()),
            null_label: SharedString::new_static("NULL"),
            hash_label: SharedString::new_static("#"),
        }
    }

    pub fn delegate(&self) -> &ResultTableDelegate {
        &self.delegate
    }

    pub fn delegate_mut(&mut self) -> &mut ResultTableDelegate {
        &mut self.delegate
    }

    pub fn scroll_handle(&self) -> &GridScrollHandle {
        &self.scroll_handle
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.gutter_width = self.delegate.gutter_width();
        let desired_widths = self.delegate.data_column_widths();
        if self.col_widths.len() != desired_widths.len() {
            self.col_widths = desired_widths;
            self.col_offsets = build_col_offsets(&self.col_widths);
            self.selected_cell = None;
            self.hovered_row = None;
            self.hovered_resize_handle = None;
            self.resize_drag = None;
            self.header_drag = None;
            self.drag_select = None;
            self.shaped_cache.borrow_mut().clear();
        }
        self.sync_scroll_geometry();
        cx.notify();
    }

    pub fn set_selected_cell(&mut self, row_ix: usize, col_ix: usize, cx: &mut Context<Self>) {
        let rows = self.delegate.row_count();
        let total_cols = self.delegate.data_col_count() + 1;
        if rows == 0 || total_cols <= 1 {
            self.selected_cell = None;
            cx.notify();
            return;
        }
        let clamped_row = row_ix.min(rows - 1);
        let clamped_col = col_ix.min(total_cols - 1);
        self.selected_cell = Some((clamped_row, clamped_col));
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selected_cell = None;
        cx.notify();
    }

    pub fn scroll_to_row(&mut self, row_ix: usize, cx: &mut Context<Self>) {
        let body_h = f32::from(self.scroll_handle.viewport_size().height);
        if body_h <= 0.0 {
            return;
        }
        let cur = self.scroll_handle.offset();
        let scroll_y = -f32::from(cur.y);
        let row_top = row_ix as f32 * ROW_HEIGHT_PX;
        let row_bottom = row_top + ROW_HEIGHT_PX;
        let next_scroll_y = if row_top < scroll_y {
            row_top
        } else if row_bottom > scroll_y + body_h {
            (row_bottom - body_h).max(0.0)
        } else {
            return;
        };
        if self
            .scroll_handle
            .set_offset_clamped(point(cur.x, px(-next_scroll_y)))
        {
            cx.notify();
        }
    }

    pub fn scroll_to_col(&mut self, col_ix: usize, cx: &mut Context<Self>) {
        if col_ix == 0 {
            return;
        }
        let vis_col = col_ix - 1;
        if vis_col >= self.col_widths.len() {
            return;
        }
        let body_w = f32::from(self.scroll_handle.viewport_size().width);
        if body_w <= 0.0 {
            return;
        }
        let cur = self.scroll_handle.offset();
        let scroll_x = -f32::from(cur.x);
        let col_left = self.col_offsets[vis_col];
        let col_right = self.col_offsets[vis_col + 1];
        let next_scroll_x = if col_left < scroll_x {
            col_left
        } else if col_right > scroll_x + body_w {
            (col_right - body_w).max(0.0)
        } else {
            return;
        };
        if self
            .scroll_handle
            .set_offset_clamped(point(px(-next_scroll_x), cur.y))
        {
            cx.notify();
        }
    }

    fn total_data_width(&self) -> f32 {
        self.col_offsets.last().copied().unwrap_or(0.0) + TRAILING_SCROLL_PAD_PX
    }

    fn total_data_height(&self) -> f32 {
        self.delegate.row_count() as f32 * ROW_HEIGHT_PX
    }

    fn sync_scroll_geometry(&self) {
        let body_origin = point(
            self.bounds.origin.x + px(self.gutter_width),
            self.bounds.origin.y + px(HEADER_HEIGHT_PX),
        );
        let body_w = (f32::from(self.bounds.size.width) - self.gutter_width).max(0.0);
        let body_h = (f32::from(self.bounds.size.height) - HEADER_HEIGHT_PX).max(0.0);
        self.scroll_handle.sync_geometry(
            Bounds {
                origin: body_origin,
                size: size(px(body_w), px(body_h)),
            },
            size(px(self.total_data_width()), px(self.total_data_height())),
        );
    }

    fn hit_test(&self, window_pos: Point<Pixels>) -> HitRegion {
        let local_x = f32::from(window_pos.x - self.bounds.origin.x);
        let local_y = f32::from(window_pos.y - self.bounds.origin.y);
        let total_w = f32::from(self.bounds.size.width);
        let total_h = f32::from(self.bounds.size.height);
        if local_x < 0.0 || local_y < 0.0 || local_x > total_w || local_y > total_h {
            return HitRegion::Empty;
        }
        let offset = self.scroll_handle.offset();
        let scroll_x = -f32::from(offset.x);
        let scroll_y = -f32::from(offset.y);
        let rows = self.delegate.row_count();

        if local_y < HEADER_HEIGHT_PX {
            if local_x < self.gutter_width {
                return HitRegion::CornerHeader;
            }
            let content_x = local_x - self.gutter_width + scroll_x;
            if let Some(vis_col) =
                hit_test_resize_handle(&self.col_offsets, content_x, RESIZE_HANDLE_TOLERANCE_PX)
            {
                return HitRegion::ResizeHandle(vis_col);
            }
            if let Some(vis_col) = hit_test_col(&self.col_offsets, content_x) {
                return HitRegion::ColumnHeader(vis_col);
            }
            return HitRegion::Empty;
        }

        let content_y = local_y - HEADER_HEIGHT_PX + scroll_y;
        if content_y < 0.0 {
            return HitRegion::Empty;
        }
        let row_ix = (content_y / ROW_HEIGHT_PX).floor() as usize;
        if row_ix >= rows {
            return HitRegion::Empty;
        }
        if local_x < self.gutter_width {
            return HitRegion::GutterCell(row_ix);
        }
        let content_x = local_x - self.gutter_width + scroll_x;
        match hit_test_col(&self.col_offsets, content_x) {
            Some(vis_col) => HitRegion::DataCell(row_ix, vis_col),
            None => HitRegion::Empty,
        }
    }

    fn auto_fit_column(&mut self, vis_col: usize, cx: &mut Context<Self>) {
        let Some(src_col) = self.delegate.src_col_for_vis(vis_col) else {
            return;
        };
        let header_chars = self
            .delegate
            .column_name_for_vis(vis_col)
            .map(|s| s.chars().count())
            .unwrap_or(0)
            + self
                .delegate
                .column_type_for_vis(vis_col)
                .map(|t| t.chars().count().min(12) + 2)
                .unwrap_or(0);
        let rows = self.delegate.row_count();
        let sample_end = rows.min(200);
        let mut max_chars = header_chars;
        for row_ix in 0..sample_end {
            if let Some(val) = self.delegate.display_value(row_ix, src_col) {
                let len = val.chars().take(72).count();
                if len > max_chars {
                    max_chars = len;
                }
            }
        }
        let width = (max_chars as f32 * 7.6 + 26.0).clamp(MIN_COL_WIDTH_PX, MAX_COL_WIDTH_PX);
        self.apply_col_width(vis_col, width, cx);
    }

    fn apply_col_width(&mut self, vis_col: usize, width: f32, cx: &mut Context<Self>) {
        if vis_col >= self.col_widths.len() {
            return;
        }
        let clamped = width.clamp(MIN_COL_WIDTH_PX, MAX_COL_WIDTH_PX);
        if (self.col_widths[vis_col] - clamped).abs() < 0.25 {
            return;
        }
        self.col_widths[vis_col] = clamped;
        self.col_offsets = build_col_offsets(&self.col_widths);
        self.delegate.set_data_column_width(vis_col, clamped);
        self.sync_scroll_geometry();
        cx.notify();
    }

    fn move_focus_by(&mut self, drow: isize, dcol: isize, cx: &mut Context<Self>) {
        let rows = self.delegate.row_count();
        let data_cols = self.delegate.data_col_count();
        if rows == 0 || data_cols == 0 {
            return;
        }
        let (cur_row, cur_vis_col) = self
            .delegate
            .focused_cell()
            .or_else(|| self.selected_cell.map(|(r, c)| (r, c.saturating_sub(1))))
            .unwrap_or((0, 0));
        let next_row = (cur_row as isize + drow).clamp(0, rows as isize - 1) as usize;
        let next_vis_col = (cur_vis_col as isize + dcol).clamp(0, data_cols as isize - 1) as usize;
        self.selected_cell = Some((next_row, next_vis_col + 1));
        self.delegate.select_cell(next_row, next_vis_col, false);
        self.scroll_to_row(next_row, cx);
        self.scroll_to_col(next_vis_col + 1, cx);
        cx.emit(TableEvent::SelectCell(next_row, next_vis_col + 1));
        cx.notify();
    }

    fn move_focus_to(&mut self, row: usize, vis_col: usize, cx: &mut Context<Self>) {
        let rows = self.delegate.row_count();
        let data_cols = self.delegate.data_col_count();
        if rows == 0 || data_cols == 0 {
            return;
        }
        let r = row.min(rows - 1);
        let c = vis_col.min(data_cols - 1);
        self.selected_cell = Some((r, c + 1));
        self.delegate.select_cell(r, c, false);
        self.scroll_to_row(r, cx);
        self.scroll_to_col(c + 1, cx);
        cx.emit(TableEvent::SelectCell(r, c + 1));
        cx.notify();
    }

    fn page_rows(&self) -> isize {
        let body_h = f32::from(self.scroll_handle.viewport_size().height);
        ((body_h / ROW_HEIGHT_PX).floor() as isize).max(1)
    }

    fn on_scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let mut delta = event.delta.pixel_delta(px(WHEEL_LINE_HEIGHT_PX));
        if event.modifiers.shift
            && f32::from(delta.x).abs() < 1e-3
            && f32::from(delta.y).abs() > 0.0
        {
            delta = point(delta.y, px(0.0));
        }
        let cur = self.scroll_handle.offset();
        let next = point(cur.x + delta.x, cur.y + delta.y);
        if self.scroll_handle.set_offset_clamped(next) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_mouse_down_left(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        match self.hit_test(event.position) {
            HitRegion::CornerHeader => {
                self.delegate.select_all();
                cx.emit(TableEvent::SelectColumn(0));
                cx.notify();
            }
            HitRegion::ResizeHandle(vis_col) => {
                if event.click_count >= 2 {
                    self.auto_fit_column(vis_col, cx);
                } else if let Some(&orig_width) = self.col_widths.get(vis_col) {
                    self.resize_drag = Some(ResizeDragState {
                        vis_col,
                        start_x: f32::from(event.position.x),
                        orig_width,
                    });
                }
            }
            HitRegion::ColumnHeader(vis_col) => {
                self.header_drag = Some(HeaderDragState {
                    vis_col,
                    start_x: f32::from(event.position.x),
                    dragging: false,
                    drop_gap: None,
                });
            }
            HitRegion::GutterCell(row_ix) => {
                let extend = window.modifiers().shift;
                self.selected_cell = Some((row_ix, 0));
                self.delegate.select_row(row_ix, extend);
                self.drag_select = Some(DragSelectMode::Rows);
                cx.emit(TableEvent::SelectCell(row_ix, 0));
                cx.notify();
            }
            HitRegion::DataCell(row_ix, vis_col) => {
                let col_ix = vis_col + 1;
                let extend = window.modifiers().shift;
                self.selected_cell = Some((row_ix, col_ix));
                if event.click_count >= 2 {
                    self.delegate.select_cell(row_ix, vis_col, false);
                    self.drag_select = None;
                    cx.emit(TableEvent::DoubleClickedCell(row_ix, col_ix));
                } else {
                    self.delegate.select_cell(row_ix, vis_col, extend);
                    self.drag_select = Some(DragSelectMode::Cells);
                    cx.emit(TableEvent::SelectCell(row_ix, col_ix));
                }
                cx.notify();
            }
            HitRegion::Empty => {}
        }
    }

    fn on_mouse_down_right(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        match self.hit_test(event.position) {
            HitRegion::GutterCell(row_ix) => {
                self.selected_cell = Some((row_ix, 0));
                cx.emit(TableEvent::RightClickedRow(Some(row_ix)));
                cx.notify();
            }
            HitRegion::DataCell(row_ix, vis_col) => {
                let col_ix = vis_col + 1;
                self.selected_cell = Some((row_ix, col_ix));
                cx.emit(TableEvent::RightClickedCell(row_ix, col_ix));
                cx.notify();
            }
            _ => {}
        }
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(drag) = self.resize_drag {
            if event.pressed_button != Some(MouseButton::Left) {
                self.resize_drag = None;
                cx.notify();
                return;
            }
            let dx = f32::from(event.position.x) - drag.start_x;
            self.apply_col_width(drag.vis_col, drag.orig_width + dx, cx);
            return;
        }

        if let Some(mut drag) = self.header_drag {
            if event.pressed_button != Some(MouseButton::Left) {
                self.header_drag = None;
                cx.notify();
                return;
            }
            let cur_x = f32::from(event.position.x);
            if !drag.dragging && (cur_x - drag.start_x).abs() > HEADER_DRAG_THRESHOLD_PX {
                drag.dragging = true;
            }
            if drag.dragging {
                let scroll_x = -f32::from(self.scroll_handle.offset().x);
                let content_x =
                    (cur_x - f32::from(self.bounds.origin.x) - self.gutter_width) + scroll_x;
                let gap = drop_gap_for_x(&self.col_offsets, content_x);
                if drag.drop_gap != Some(gap) {
                    drag.drop_gap = Some(gap);
                    self.header_drag = Some(drag);
                    cx.notify();
                    return;
                }
            }
            self.header_drag = Some(drag);
            return;
        }

        if let Some(mode) = self.drag_select {
            if event.pressed_button != Some(MouseButton::Left) {
                self.drag_select = None;
                return;
            }
            let local_x = f32::from(event.position.x - self.bounds.origin.x);
            let local_y = f32::from(event.position.y - self.bounds.origin.y);
            let rows = self.delegate.row_count();
            let cols = self.delegate.data_col_count();
            if rows == 0 || cols == 0 {
                return;
            }
            let offset = self.scroll_handle.offset();
            let scroll_x = -f32::from(offset.x);
            let scroll_y = -f32::from(offset.y);
            let content_y = (local_y - HEADER_HEIGHT_PX + scroll_y).max(0.0);
            let row_ix = ((content_y / ROW_HEIGHT_PX).floor() as usize).min(rows - 1);
            match mode {
                DragSelectMode::Rows => {
                    let prev = self.delegate.selection();
                    self.delegate.select_row(row_ix, true);
                    if self.delegate.selection() != prev {
                        self.selected_cell = Some((row_ix, 0));
                        self.scroll_to_row(row_ix, cx);
                        cx.notify();
                    }
                }
                DragSelectMode::Cells => {
                    let content_x = (local_x - self.gutter_width + scroll_x).max(0.0);
                    let vis_col = hit_test_col(&self.col_offsets, content_x)
                        .unwrap_or(cols - 1)
                        .min(cols - 1);
                    let prev = self.delegate.selection();
                    self.delegate.select_cell(row_ix, vis_col, true);
                    if self.delegate.selection() != prev {
                        self.selected_cell = Some((row_ix, vis_col + 1));
                        self.scroll_to_row(row_ix, cx);
                        self.scroll_to_col(vis_col + 1, cx);
                        cx.notify();
                    }
                }
            }
            return;
        }

        if event.pressed_button.is_some() {
            return;
        }
        let hit = self.hit_test(event.position);
        let next_row = match hit {
            HitRegion::GutterCell(r) | HitRegion::DataCell(r, _) => Some(r),
            _ => None,
        };
        let next_resize = match hit {
            HitRegion::ResizeHandle(c) => Some(c),
            _ => None,
        };
        if next_row != self.hovered_row || next_resize != self.hovered_resize_handle {
            self.hovered_row = next_row;
            self.hovered_resize_handle = next_resize;
            cx.notify();
        }
    }

    fn on_mouse_up_left(&mut self, cx: &mut Context<Self>) {
        if self.resize_drag.take().is_some() {
            cx.notify();
        }
        if let Some(drag) = self.header_drag.take() {
            if drag.dragging {
                if let Some(gap) = drag.drop_gap {
                    let target = if drag.vis_col < gap {
                        gap.saturating_sub(1)
                    } else {
                        gap
                    };
                    if self.delegate.move_data_column(drag.vis_col, target) {
                        let w = self.col_widths.remove(drag.vis_col);
                        self.col_widths.insert(target, w);
                        self.col_offsets = build_col_offsets(&self.col_widths);
                        self.sync_scroll_geometry();
                    }
                }
            } else {
                self.delegate.select_column(drag.vis_col);
                cx.emit(TableEvent::SelectColumn(drag.vis_col + 1));
            }
            cx.notify();
        }
        self.drag_select = None;
    }

    fn paint_grid(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if self.bounds != bounds {
            self.bounds = bounds;
            self.sync_scroll_geometry();
        }

        let colors = GridPaletteColors::from_app(cx);
        self.shaped_cache
            .borrow_mut()
            .ensure_theme(colors.theme_key);

        let origin = bounds.origin;
        let total_w = f32::from(bounds.size.width);
        let total_h = f32::from(bounds.size.height);
        if total_w <= 0.0 || total_h <= 0.0 {
            return;
        }

        let gutter_w = self.gutter_width.min(total_w);
        let header_h = HEADER_HEIGHT_PX.min(total_h);
        let body_w = (total_w - gutter_w).max(0.0);
        let body_h = (total_h - header_h).max(0.0);
        let offset = self.scroll_handle.offset();
        let scroll_x = -f32::from(offset.x);
        let scroll_y = -f32::from(offset.y);

        window.paint_quad(fill(bounds, colors.table_bg));

        let rows_count = self.delegate.row_count();
        let data_cols = self.col_widths.len();
        let vis_cols = visible_col_range(&self.col_offsets, scroll_x, body_w);
        let vis_rows = visible_row_range(scroll_y, body_h, rows_count);
        let extra_stripe_rows = if body_h > 0.0 {
            ((body_h / ROW_HEIGHT_PX).ceil() as usize).saturating_add(1)
        } else {
            0
        };
        let render_end_row = vis_rows.end.max(
            (vis_rows.start + extra_stripe_rows)
                .min(rows_count.max(vis_rows.start + extra_stripe_rows)),
        );

        let mono_font = Font {
            family: colors.mono_family.clone(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        };
        let mono_italic_font = Font {
            style: FontStyle::Italic,
            ..mono_font.clone()
        };
        let header_font = Font {
            family: colors.ui_family.clone(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight: FontWeight::SEMIBOLD,
            style: FontStyle::Normal,
        };

        let selection = self.delegate.selection();
        let focused_cell = self.selected_cell;
        let hovered_row = self.hovered_row;

        let body_mask = Bounds {
            origin: point(origin.x + px(gutter_w), origin.y + px(header_h)),
            size: size(px(body_w), px(body_h)),
        };

        window.with_content_mask(Some(ContentMask { bounds: body_mask }), |window| {
            let mut cache = self.shaped_cache.borrow_mut();

            for row_ix in vis_rows.start..render_end_row {
                let row_y =
                    f32::from(origin.y) + header_h + (row_ix as f32 * ROW_HEIGHT_PX) - scroll_y;
                if row_y >= f32::from(origin.y) + total_h {
                    break;
                }
                let row_bounds = Bounds {
                    origin: point(origin.x + px(gutter_w), px(row_y)),
                    size: size(px(body_w), px(ROW_HEIGHT_PX)),
                };
                let is_real_row = row_ix < rows_count;
                let is_hovered = is_real_row && hovered_row == Some(row_ix);
                let is_deleted = is_real_row && self.delegate.is_row_deleted(row_ix);

                if is_hovered {
                    window.paint_quad(fill(row_bounds, colors.table_hover_bg));
                } else if row_ix % 2 == 1 {
                    window.paint_quad(fill(row_bounds, colors.table_even_bg));
                }

                window.paint_quad(fill(
                    Bounds {
                        origin: point(origin.x + px(gutter_w), px(row_y + ROW_HEIGHT_PX - 1.0)),
                        size: size(px(body_w), px(1.0)),
                    },
                    colors.row_border,
                ));

                if !is_real_row {
                    continue;
                }

                for vis_col in vis_cols.clone() {
                    let col_x =
                        f32::from(origin.x) + gutter_w + self.col_offsets[vis_col] - scroll_x;
                    let col_w = self.col_widths[vis_col];
                    let cell_bounds = Bounds {
                        origin: point(px(col_x), px(row_y)),
                        size: size(px(col_w), px(ROW_HEIGHT_PX - 1.0)),
                    };

                    let src_col = self.delegate.src_col_for_vis(vis_col).unwrap_or(vis_col);
                    let is_edited = self.delegate.is_cell_edited(row_ix, src_col);
                    let in_multi_sel = selection
                        .is_some_and(|sel| !sel.is_single_cell() && sel.contains(row_ix, vis_col));
                    let is_active_cell = focused_cell == Some((row_ix, vis_col + 1));

                    if is_deleted {
                        window.paint_quad(fill(cell_bounds, colors.danger.opacity(0.15)));
                    } else if is_edited {
                        window.paint_quad(fill(cell_bounds, colors.primary.opacity(0.16)));
                    } else if in_multi_sel {
                        window.paint_quad(fill(cell_bounds, colors.primary.opacity(0.12)));
                    }

                    if is_active_cell {
                        window.paint_quad(fill(cell_bounds, colors.table_active_bg));
                        window.paint_quad(outline(
                            cell_bounds,
                            colors.table_active_border,
                            BorderStyle::Solid,
                        ));
                    }

                    let text_clip = Bounds {
                        origin: point(px(col_x + CELL_PAD_X_PX), px(row_y)),
                        size: size(
                            px((col_w - CELL_PAD_X_PX * 2.0).max(0.0)),
                            px(ROW_HEIGHT_PX),
                        ),
                    };
                    if f32::from(text_clip.size.width) > 1.0 {
                        let cell_preview = self.delegate.preview_cell(row_ix, src_col);
                        let (label, style, font_size, font, color, strike) = match cell_preview {
                            Some(ref text) => (
                                text,
                                if is_deleted {
                                    CellTextStyle::DataDeleted
                                } else {
                                    CellTextStyle::Data
                                },
                                px(12.0),
                                &mono_font,
                                if is_deleted {
                                    colors.muted_foreground
                                } else {
                                    colors.foreground
                                },
                                is_deleted,
                            ),
                            None => (
                                &self.null_label,
                                if is_deleted {
                                    CellTextStyle::NullDeleted
                                } else {
                                    CellTextStyle::Null
                                },
                                px(11.5),
                                &mono_italic_font,
                                colors.muted_foreground.opacity(0.65),
                                is_deleted,
                            ),
                        };

                        let shaped = cache
                            .get_or_shape(label, style, font_size, font, color, strike, window);
                        window.with_content_mask(
                            Some(ContentMask { bounds: text_clip }),
                            |window| {
                                let _ = shaped.paint(
                                    point(px(col_x + CELL_PAD_X_PX), px(row_y)),
                                    px(ROW_HEIGHT_PX),
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            },
                        );
                    }

                    if is_deleted || is_edited {
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(px(col_x + col_w - 7.0), px(row_y + 3.0)),
                                size: size(px(4.5), px(4.5)),
                            },
                            if is_deleted {
                                colors.danger
                            } else {
                                colors.primary
                            },
                        ));
                    }
                }
            }
        });

        let gutter_mask = Bounds {
            origin: point(origin.x, origin.y + px(header_h)),
            size: size(px(gutter_w), px(body_h)),
        };

        window.with_content_mask(
            Some(ContentMask {
                bounds: gutter_mask,
            }),
            |window| {
                window.paint_quad(fill(gutter_mask, colors.table_bg));
                let mut cache = self.shaped_cache.borrow_mut();

                for row_ix in vis_rows.start..render_end_row {
                    let row_y =
                        f32::from(origin.y) + header_h + (row_ix as f32 * ROW_HEIGHT_PX) - scroll_y;
                    if row_y >= f32::from(origin.y) + total_h {
                        break;
                    }
                    let g_bounds = Bounds {
                        origin: point(origin.x, px(row_y)),
                        size: size(px(gutter_w), px(ROW_HEIGHT_PX)),
                    };
                    let is_real_row = row_ix < rows_count;
                    let is_deleted = is_real_row && self.delegate.is_row_deleted(row_ix);
                    let is_hovered = is_real_row && hovered_row == Some(row_ix);

                    if is_deleted {
                        window.paint_quad(fill(g_bounds, colors.danger.opacity(0.18)));
                    } else if is_hovered {
                        window.paint_quad(fill(g_bounds, colors.table_hover_bg));
                    } else if row_ix % 2 == 1 {
                        window.paint_quad(fill(g_bounds, colors.table_even_bg));
                    }

                    window.paint_quad(fill(
                        Bounds {
                            origin: point(origin.x, px(row_y + ROW_HEIGHT_PX - 1.0)),
                            size: size(px(gutter_w), px(1.0)),
                        },
                        colors.row_border,
                    ));

                    if is_real_row {
                        let label = self.delegate.row_number_label(row_ix);
                        let (style, color) = if is_deleted {
                            (CellTextStyle::RowNumberDeleted, colors.danger)
                        } else {
                            (
                                CellTextStyle::RowNumber,
                                colors.muted_foreground.opacity(0.75),
                            )
                        };
                        let shaped = cache.get_or_shape(
                            &label,
                            style,
                            px(11.5),
                            &mono_font,
                            color,
                            false,
                            window,
                        );
                        let _ = shaped.paint(
                            point(origin.x, px(row_y)),
                            px(ROW_HEIGHT_PX),
                            TextAlign::Right,
                            Some(px((gutter_w - CELL_PAD_X_PX).max(0.0))),
                            window,
                            cx,
                        );
                    }
                }

                window.paint_quad(fill(
                    Bounds {
                        origin: point(origin.x + px(gutter_w - 1.0), origin.y + px(header_h)),
                        size: size(px(1.0), px(body_h)),
                    },
                    colors.border,
                ));
            },
        );

        let header_mask = Bounds {
            origin: point(origin.x + px(gutter_w), origin.y),
            size: size(px(body_w), px(header_h)),
        };

        window.with_content_mask(
            Some(ContentMask {
                bounds: header_mask,
            }),
            |window| {
                window.paint_quad(fill(header_mask, colors.table_head_bg));
                let mut cache = self.shaped_cache.borrow_mut();

                for vis_col in vis_cols.clone() {
                    let col_x =
                        f32::from(origin.x) + gutter_w + self.col_offsets[vis_col] - scroll_x;
                    let col_w = self.col_widths[vis_col];
                    let name = self
                        .delegate
                        .column_name_for_vis(vis_col)
                        .unwrap_or_default();
                    let data_type = self.delegate.column_type_for_vis(vis_col);
                    let has_fk = self.delegate.column_has_fk_for_vis(vis_col);

                    let mut right_reserved = CELL_PAD_X_PX;
                    if let Some(ref dt) = data_type {
                        let shaped_dt = cache.get_or_shape(
                            dt,
                            CellTextStyle::HeaderType,
                            px(10.5),
                            &mono_font,
                            colors.muted_foreground.opacity(0.7),
                            false,
                            window,
                        );
                        let dt_w = f32::from(shaped_dt.width);
                        if col_w > dt_w + 48.0 {
                            let dt_x = col_x + col_w - CELL_PAD_X_PX - dt_w;
                            let _ = shaped_dt.paint(
                                point(px(dt_x), origin.y),
                                px(header_h),
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                            right_reserved += dt_w + 6.0;
                        }
                    }

                    let name_x = col_x + CELL_PAD_X_PX + if has_fk { 9.0 } else { 0.0 };
                    let name_max_w = (col_x + col_w - right_reserved - name_x).max(0.0);

                    if has_fk && col_w > 24.0 {
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(
                                    px(col_x + CELL_PAD_X_PX),
                                    origin.y + px((header_h - 5.0) * 0.5),
                                ),
                                size: size(px(5.0), px(5.0)),
                            },
                            colors.primary.opacity(0.85),
                        ));
                    }

                    if name_max_w > 2.0 {
                        let name_clip = Bounds {
                            origin: point(px(name_x), origin.y),
                            size: size(px(name_max_w), px(header_h)),
                        };
                        let shaped_name = cache.get_or_shape(
                            &name,
                            CellTextStyle::HeaderName,
                            px(12.0),
                            &header_font,
                            colors.foreground,
                            false,
                            window,
                        );
                        window.with_content_mask(
                            Some(ContentMask { bounds: name_clip }),
                            |window| {
                                let _ = shaped_name.paint(
                                    point(px(name_x), origin.y),
                                    px(header_h),
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            },
                        );
                    }

                    let sep_color = if self.hovered_resize_handle == Some(vis_col)
                        || self.resize_drag.is_some_and(|r| r.vis_col == vis_col)
                    {
                        colors.primary
                    } else {
                        colors.row_border
                    };
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(px(col_x + col_w - 1.0), origin.y + px(4.0)),
                            size: size(px(1.0), px((header_h - 8.0).max(0.0))),
                        },
                        sep_color,
                    ));
                }

                if let Some(drag) = self.header_drag
                    && drag.dragging
                    && let Some(gap) = drag.drop_gap
                    && gap <= data_cols
                {
                    let gap_x = f32::from(origin.x) + gutter_w + self.col_offsets[gap] - scroll_x;
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(px(gap_x - 1.0), origin.y),
                            size: size(px(2.0), px(header_h)),
                        },
                        colors.primary,
                    ));
                }

                window.paint_quad(fill(
                    Bounds {
                        origin: point(origin.x + px(gutter_w), origin.y + px(header_h - 1.0)),
                        size: size(px(body_w), px(1.0)),
                    },
                    colors.border,
                ));
            },
        );

        let corner_bounds = Bounds {
            origin,
            size: size(px(gutter_w), px(header_h)),
        };
        window.paint_quad(fill(corner_bounds, colors.table_head_bg));
        {
            let mut cache = self.shaped_cache.borrow_mut();
            let shaped_hash = cache.get_or_shape(
                &self.hash_label,
                CellTextStyle::RowNumber,
                px(11.0),
                &mono_font,
                colors.muted_foreground.opacity(0.75),
                false,
                window,
            );
            let _ = shaped_hash.paint(
                origin,
                px(header_h),
                TextAlign::Right,
                Some(px((gutter_w - CELL_PAD_X_PX).max(0.0))),
                window,
                cx,
            );
        }
        window.paint_quad(fill(
            Bounds {
                origin: point(origin.x, origin.y + px(header_h - 1.0)),
                size: size(px(gutter_w), px(1.0)),
            },
            colors.border,
        ));
        window.paint_quad(fill(
            Bounds {
                origin: point(origin.x + px(gutter_w - 1.0), origin.y),
                size: size(px(1.0), px(header_h)),
            },
            colors.border,
        ));
    }
}

impl Render for ResultGridState {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity_prepaint = cx.entity();
        let entity_paint = entity_prepaint.clone();
        let gutter_w = self.gutter_width;
        let cursor_style = if self.resize_drag.is_some() || self.hovered_resize_handle.is_some() {
            CursorStyle::ResizeColumn
        } else if self.header_drag.is_some_and(|d| d.dragging) {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::Arrow
        };

        div()
            .id("result-grid")
            .relative()
            .size_full()
            .overflow_hidden()
            .key_context("DataTable")
            .track_focus(&self.focus_handle)
            .cursor(cursor_style)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.move_focus_by(-1, 0, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.move_focus_by(1, 0, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectPrevColumn, _, cx| {
                this.move_focus_by(0, -1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNextColumn, _, cx| {
                this.move_focus_by(0, 1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| {
                let row = this.delegate.focused_cell().map_or(0, |(r, _)| r);
                this.move_focus_to(row, 0, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                let row = this.delegate.focused_cell().map_or(0, |(r, _)| r);
                let last_col = this.delegate.data_col_count().saturating_sub(1);
                this.move_focus_to(row, last_col, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectPageUp, _, cx| {
                let step = -this.page_rows();
                this.move_focus_by(step, 0, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectPageDown, _, cx| {
                let step = this.page_rows();
                this.move_focus_by(step, 0, cx);
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.on_scroll_wheel(event, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.on_mouse_down_left(event, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.on_mouse_down_right(event, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.on_mouse_move(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.on_mouse_up_left(cx);
                }),
            )
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered && (this.hovered_row.is_some() || this.hovered_resize_handle.is_some())
                {
                    this.hovered_row = None;
                    this.hovered_resize_handle = None;
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |bounds, _window, cx| {
                        entity_prepaint.update(cx, |grid, _| {
                            grid.bounds = bounds;
                            grid.sync_scroll_geometry();
                        });
                    },
                    move |bounds, _, window, cx| {
                        entity_paint.update(cx, |grid, cx| {
                            grid.paint_grid(bounds, window, cx);
                        });
                    },
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(HEADER_HEIGHT_PX))
                    .right_0()
                    .bottom_0()
                    .w(Scrollbar::width())
                    .child(Scrollbar::vertical(&self.scroll_handle).max_fps(120)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(gutter_w))
                    .right_0()
                    .bottom_0()
                    .h(Scrollbar::width())
                    .child(Scrollbar::horizontal(&self.scroll_handle).max_fps(120)),
            )
    }
}

pub fn build_col_offsets(col_widths: &[f32]) -> Vec<f32> {
    let mut offsets = Vec::with_capacity(col_widths.len() + 1);
    let mut sum = 0.0_f32;
    offsets.push(0.0);
    for &w in col_widths {
        sum += w;
        offsets.push(sum);
    }
    offsets
}

pub fn visible_col_range(col_offsets: &[f32], scroll_x: f32, viewport_w: f32) -> Range<usize> {
    let cols = col_offsets.len().saturating_sub(1);
    if cols == 0 || viewport_w <= 0.0 {
        return 0..0;
    }
    let first = col_offsets
        .partition_point(|&edge| edge <= scroll_x)
        .saturating_sub(1)
        .min(cols);
    let right_bound = scroll_x + viewport_w;
    let last = col_offsets
        .partition_point(|&edge| edge < right_bound)
        .min(cols);
    first..last.max(first)
}

pub fn visible_row_range(scroll_y: f32, viewport_h: f32, rows_count: usize) -> Range<usize> {
    if rows_count == 0 || viewport_h <= 0.0 {
        return 0..0;
    }
    let first = ((scroll_y.max(0.0)) / ROW_HEIGHT_PX).floor() as usize;
    let last = (((scroll_y.max(0.0) + viewport_h) / ROW_HEIGHT_PX).ceil() as usize).min(rows_count);
    first.min(rows_count)..last
}

fn hit_test_col(col_offsets: &[f32], content_x: f32) -> Option<usize> {
    let cols = col_offsets.len().saturating_sub(1);
    if cols == 0 || content_x < 0.0 {
        return None;
    }
    let total = col_offsets[cols];
    if content_x >= total {
        return None;
    }
    let idx = col_offsets
        .partition_point(|&edge| edge <= content_x)
        .saturating_sub(1);
    (idx < cols).then_some(idx)
}

fn hit_test_resize_handle(col_offsets: &[f32], content_x: f32, tolerance: f32) -> Option<usize> {
    let cols = col_offsets.len().saturating_sub(1);
    if cols == 0 {
        return None;
    }
    let idx = col_offsets.partition_point(|&edge| edge < content_x);
    for candidate in [idx.saturating_sub(1), idx] {
        if candidate >= 1 && candidate <= cols {
            if (col_offsets[candidate] - content_x).abs() <= tolerance {
                return Some(candidate - 1);
            }
        }
    }
    None
}

fn drop_gap_for_x(col_offsets: &[f32], content_x: f32) -> usize {
    let cols = col_offsets.len().saturating_sub(1);
    if cols == 0 || content_x <= 0.0 {
        return 0;
    }
    for i in 0..cols {
        let mid = (col_offsets[i] + col_offsets[i + 1]) * 0.5;
        if content_x < mid {
            return i;
        }
    }
    cols
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_col_range_binary_searches_wide_tables_in_log_time() {
        let widths = vec![100.0; 1_000];
        let offsets = build_col_offsets(&widths);
        assert_eq!(offsets.len(), 1_001);
        assert_eq!(visible_col_range(&offsets, 0.0, 350.0), 0..4);
        assert_eq!(visible_col_range(&offsets, 250.0, 350.0), 2..6);
        assert_eq!(visible_col_range(&offsets, 99_750.0, 500.0), 997..1_000);
        assert_eq!(visible_col_range(&offsets, 100_500.0, 500.0), 1_000..1_000);
    }

    #[test]
    fn visible_row_range_handles_large_tables_and_edges() {
        assert_eq!(visible_row_range(0.0, 260.0, 100_000), 0..10);
        assert_eq!(visible_row_range(13.0, 260.0, 100_000), 0..11);
        assert_eq!(visible_row_range(260_000.0, 260.0, 10_005), 10_000..10_005);
        assert_eq!(visible_row_range(0.0, 260.0, 0), 0..0);
    }

    #[test]
    fn hit_testing_and_resize_handles_resolve_exact_columns() {
        let offsets = build_col_offsets(&[120.0, 80.0, 200.0]);
        assert_eq!(hit_test_col(&offsets, 0.0), Some(0));
        assert_eq!(hit_test_col(&offsets, 119.9), Some(0));
        assert_eq!(hit_test_col(&offsets, 120.0), Some(1));
        assert_eq!(hit_test_col(&offsets, 399.9), Some(2));
        assert_eq!(hit_test_col(&offsets, 400.0), None);
        assert_eq!(hit_test_col(&offsets, -1.0), None);

        assert_eq!(hit_test_resize_handle(&offsets, 118.0, 5.0), Some(0));
        assert_eq!(hit_test_resize_handle(&offsets, 123.0, 5.0), Some(0));
        assert_eq!(hit_test_resize_handle(&offsets, 199.0, 5.0), Some(1));
        assert_eq!(hit_test_resize_handle(&offsets, 160.0, 5.0), None);

        assert_eq!(drop_gap_for_x(&offsets, 10.0), 0);
        assert_eq!(drop_gap_for_x(&offsets, 70.0), 1);
        assert_eq!(drop_gap_for_x(&offsets, 180.0), 2);
        assert_eq!(drop_gap_for_x(&offsets, 500.0), 3);
    }

    #[test]
    fn grid_scroll_handle_clamps_to_content_bounds() {
        let handle = GridScrollHandle::new();
        handle.sync_geometry(
            Bounds {
                origin: point(px(52.0), px(30.0)),
                size: size(px(400.0), px(300.0)),
            },
            size(px(1_200.0), px(2_600.0)),
        );
        assert_eq!(handle.max_offset(), point(px(800.0), px(2_300.0)));
        assert!(handle.set_offset_clamped(point(px(-250.0), px(-500.0))));
        assert_eq!(handle.offset(), point(px(-250.0), px(-500.0)));
        assert!(handle.set_offset_clamped(point(px(-9999.0), px(-9999.0))));
        assert_eq!(handle.offset(), point(px(-800.0), px(-2_300.0)));
        assert!(!handle.set_offset_clamped(point(px(-9999.0), px(-9999.0))));
        assert!(handle.set_offset_clamped(point(px(50.0), px(50.0))));
        assert_eq!(handle.offset(), point(px(0.0), px(0.0)));
    }
}
