use std::ops::Range;

use crate::theme::{FontSize, Space, ThemeExt as _};
use gpui::{
    App, Bounds, Context, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, GlobalElementId, Hsla, InteractiveElement, IntoElement, Keystroke, LayoutId,
    MouseButton, MouseDownEvent, PaintQuad, ParentElement, Pixels, Point, RenderOnce, ShapedLine,
    SharedString, Style, Styled, TextAlign, TextRun, UTF16Selection, Window, div, fill, point, px,
    relative, size,
};
use vim_engine_rs::{
    engine::{EngineConfig, Mode, Region, VimEngine},
    pos::Pos,
    registers::{RegisterKind, RegisterValue, SharedRegisterStore},
    utf8::{byte_to_char, char_len, char_to_byte},
};

use sable_core::core::{Dir2D, EmbeddedVimSubmode, FieldCoupling};

pub fn yank_into_shared_store(store: &SharedRegisterStore, text: &str, linewise: bool) {
    let mut snap = store.read();
    let kind = if linewise {
        RegisterKind::Line
    } else {
        RegisterKind::Char
    };
    let val = RegisterValue::new(text, kind);
    snap.values.insert('0', val.clone());
    snap.values.insert('"', val);
    snap.previous = Some('0');
    store.write(snap);
}

pub fn read_unnamed_register(store: &SharedRegisterStore) -> Option<String> {
    let snap = store.read();
    if let Some(prev) = snap.previous
        && let Some(val) = snap.values.get(&prev)
    {
        return Some(val.text.clone());
    }
    snap.values
        .get(&'"')
        .or_else(|| snap.values.get(&'0'))
        .map(|v| v.text.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VimKeyOutcome {
    Handled,
    PropagateForIme,
    ExitToUiNormal,
    SubmitAndExit(String),
    SpillVertical(Dir2D),
}

struct ShapedRow {
    shaped: ShapedLine,
}

pub struct VimInputState {
    engine: VimEngine,
    store: SharedRegisterStore,
    multiline: bool,
    rows: usize,
    placeholder: SharedString,
    monospace: bool,
    active_edit: bool,
    last_rows: Vec<ShapedRow>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
}

impl VimInputState {
    pub fn single_line(initial: impl Into<String>, store: SharedRegisterStore) -> Self {
        Self::new_inner(initial.into(), false, 1, store)
    }

    pub fn multiline(initial: impl Into<String>, rows: usize, store: SharedRegisterStore) -> Self {
        Self::new_inner(initial.into(), true, rows.max(2), store)
    }

    fn new_inner(
        initial: String,
        multiline: bool,
        rows: usize,
        store: SharedRegisterStore,
    ) -> Self {
        let clean = if multiline {
            initial
        } else {
            initial.replace('\n', " ")
        };
        let mut cfg = EngineConfig::with_text(clean);
        cfg.register_store = Some(store.clone());
        let mut engine = VimEngine::new(cfg);
        engine.set_size(120, rows.max(1));
        Self {
            engine,
            store,
            multiline,
            rows: rows.max(1),
            placeholder: SharedString::default(),
            monospace: false,
            active_edit: false,
            last_rows: Vec::new(),
            last_bounds: None,
            last_line_height: px(18.0),
        }
    }

    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }

    pub fn monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    pub fn is_active_edit(&self) -> bool {
        self.active_edit
    }

    pub fn value(&mut self) -> String {
        self.engine.core.text()
    }

    pub fn lines(&self) -> &[String] {
        self.engine.core.lines()
    }

    pub fn display_value(&self) -> String {
        self.engine.core.lines().join("\n")
    }

    pub fn set_value(&mut self, next: &str) {
        let clean = if self.multiline {
            next.to_owned()
        } else {
            next.replace('\n', " ")
        };
        let mut cfg = EngineConfig::with_text(clean);
        cfg.register_store = Some(self.store.clone());
        let mut engine = VimEngine::new(cfg);
        engine.set_size(120, self.rows.max(1));
        self.engine = engine;
    }

    pub fn cursor(&self) -> Pos {
        self.engine.core.cursor()
    }

    pub fn submode(&self) -> EmbeddedVimSubmode {
        if matches!(self.engine.core.mode, Mode::Insert | Mode::Replace) {
            EmbeddedVimSubmode::Insert
        } else if self.engine.core.visual.is_some() {
            EmbeddedVimSubmode::Visual
        } else if !self.engine.core.is_idle() || self.engine.core.cmdline.is_some() {
            EmbeddedVimSubmode::NormalPending
        } else {
            EmbeddedVimSubmode::Normal
        }
    }

    pub fn enter_edit(&mut self, entry_notation: Option<&str>) {
        if !self.active_edit {
            if self.submode() != EmbeddedVimSubmode::Normal {
                self.engine.feed_notation("<Esc>");
            }
            self.active_edit = true;
        }
        if let Some(keys) = entry_notation {
            self.engine.feed_notation(keys);
            self.enforce_single_line();
        }
    }

    pub fn exit_edit(&mut self) {
        if self.submode() != EmbeddedVimSubmode::Normal {
            self.engine.feed_notation("<Esc>");
        }
        if self.submode() != EmbeddedVimSubmode::Normal {
            self.engine.feed_notation("<Esc>");
        }
        self.active_edit = false;
    }

    fn enforce_single_line(&mut self) {
        if self.multiline || self.engine.core.lines().len() <= 1 {
            return;
        }
        let joined = self.engine.core.lines().join(" ");
        let col = self.engine.core.cursor().col;
        self.set_value(&joined);
        let max_col = char_len(&joined).saturating_sub(1);
        self.engine.core.set_cursor(Pos::new(0, col.min(max_col)));
    }

    pub fn handle_notation(&mut self, notation: &str, coupling: FieldCoupling) -> VimKeyOutcome {
        let before = self.submode();

        if notation == "<Esc>" {
            match (coupling, before) {
                (FieldCoupling::DirectInsert, EmbeddedVimSubmode::Insert) => {
                    self.exit_edit();
                    return VimKeyOutcome::ExitToUiNormal;
                }
                (_, EmbeddedVimSubmode::Normal) => {
                    self.active_edit = false;
                    return VimKeyOutcome::ExitToUiNormal;
                }
                _ => {
                    self.engine.feed_notation("<Esc>");
                    return VimKeyOutcome::Handled;
                }
            }
        }

        if notation == "<CR>" && !self.multiline {
            if before == EmbeddedVimSubmode::Insert {
                self.engine.feed_notation("<Esc>");
                if coupling == FieldCoupling::DirectInsert {
                    self.active_edit = false;
                    return VimKeyOutcome::SubmitAndExit(self.display_value());
                }
                return VimKeyOutcome::Handled;
            } else if before == EmbeddedVimSubmode::Normal {
                self.active_edit = false;
                return VimKeyOutcome::SubmitAndExit(self.display_value());
            }
        }

        if coupling == FieldCoupling::Seamless && before == EmbeddedVimSubmode::Normal {
            let row = self.engine.core.cursor().row;
            let line_count = self.engine.core.lines().len();
            if (notation == "j" || notation == "<Down>")
                && (!self.multiline || row + 1 >= line_count)
            {
                self.active_edit = false;
                return VimKeyOutcome::SpillVertical(Dir2D::Down);
            }
            if (notation == "k" || notation == "<Up>") && (!self.multiline || row == 0) {
                self.active_edit = false;
                return VimKeyOutcome::SpillVertical(Dir2D::Up);
            }
        }

        if !self.multiline
            && before == EmbeddedVimSubmode::Normal
            && (notation == "o" || notation == "O")
        {
            return VimKeyOutcome::Handled;
        }

        self.engine.feed_notation(notation);
        self.enforce_single_line();
        VimKeyOutcome::Handled
    }

    pub fn handle_keystroke(
        &mut self,
        ks: &Keystroke,
        coupling: FieldCoupling,
    ) -> Option<VimKeyOutcome> {
        let notation = gpui_keystroke_to_vim(ks)?;
        Some(self.handle_notation(&notation, coupling))
    }

    /// Sole paint-phase IME text path (sable contract): in Insert submode, printable keys
    /// matching `key_char.is_some() && !control && !platform && !function && !alt` (Shift
    /// allowed; `tab` and `enter` handled explicitly!) return `PropagateForIme` so GPUI
    /// routes text exclusively through `EntityInputHandler::replace_text_in_range`.
    pub fn handle_keystroke_with_ime(
        &mut self,
        ks: &Keystroke,
        coupling: FieldCoupling,
    ) -> Option<VimKeyOutcome> {
        if self.submode() == EmbeddedVimSubmode::Insert {
            let key = ks.key.as_str();
            if key == "tab" {
                return Some(VimKeyOutcome::Handled);
            }
            let is_printable_for_ime = ks.key_char.is_some()
                && !ks.modifiers.control
                && !ks.modifiers.platform
                && !ks.modifiers.function
                && !ks.modifiers.alt
                && !matches!(
                    key,
                    "escape" | "enter" | "return" | "backspace" | "delete" | "tab"
                );
            if is_printable_for_ime {
                return Some(VimKeyOutcome::PropagateForIme);
            }
        }
        let notation = gpui_keystroke_to_vim(ks)?;
        Some(self.handle_notation(&notation, coupling))
    }

    pub fn insert_ime_text(&mut self, text: &str) {
        if self.submode() != EmbeddedVimSubmode::Insert {
            return;
        }
        for ch in text.chars() {
            if ch == '\t' && !self.multiline {
                continue;
            }
            if ch == '\n' || ch == '\r' {
                if self.multiline {
                    self.engine.feed_notation("<CR>");
                }
                continue;
            }
            if ch == '<' {
                self.engine.feed_notation("<lt>");
            } else {
                self.engine.feed_notation(&ch.to_string());
            }
        }
        self.enforce_single_line();
    }

    pub fn click_at(&mut self, position: Point<Pixels>, coupling: FieldCoupling) {
        if let Some(bounds) = self.last_bounds
            && !self.last_rows.is_empty()
        {
            let rel_y = (position.y - bounds.top()).max(px(0.0));
            let row_idx = ((rel_y / self.last_line_height).floor() as usize)
                .min(self.last_rows.len().saturating_sub(1));
            let rel_x = (position.x - bounds.left()).max(px(0.0));
            let byte_idx = self.last_rows[row_idx].shaped.closest_index_for_x(rel_x);
            let line = self
                .engine
                .core
                .lines()
                .get(row_idx)
                .map(String::as_str)
                .unwrap_or("");
            let col = byte_to_char(line, byte_idx);
            self.engine.core.set_cursor(Pos::new(row_idx, col));
        }
        match coupling {
            FieldCoupling::DirectInsert => self.enter_edit(Some("i")),
            FieldCoupling::TwoTier | FieldCoupling::Seamless => self.enter_edit(None),
        }
    }
}

pub fn gpui_keystroke_to_vim(ks: &Keystroke) -> Option<String> {
    if ks.modifiers.platform || ks.modifiers.alt {
        return None;
    }
    let key = ks.key.as_str();
    if ks.modifiers.control {
        return match key {
            "space" => Some("<C-Space>".into()),
            "backspace" => Some("<C-w>".into()),
            k if k.chars().count() == 1 => Some(format!("<C-{}>", k.to_lowercase())),
            _ => None,
        };
    }
    match key {
        "escape" => Some("<Esc>".into()),
        "backspace" => Some("<BS>".into()),
        "delete" => Some("<Del>".into()),
        "enter" | "return" => Some("<CR>".into()),
        "tab" => Some(
            if ks.modifiers.shift {
                "<S-Tab>"
            } else {
                "<Tab>"
            }
            .into(),
        ),
        "space" => Some(" ".into()),
        "left" => Some("<Left>".into()),
        "right" => Some("<Right>".into()),
        "up" => Some("<Up>".into()),
        "down" => Some("<Down>".into()),
        "home" => Some("<Home>".into()),
        "end" => Some("<End>".into()),
        _ => {
            let text = ks.key_char.as_deref().unwrap_or(key);
            if text.is_empty() {
                return None;
            }
            let mut ch_iter = text.chars();
            let first = ch_iter.next()?;
            if ch_iter.next().is_some() {
                return None;
            }
            let rendered = if ks.modifiers.shift && first.is_ascii_lowercase() {
                first.to_ascii_uppercase()
            } else {
                first
            };
            if rendered == '<' {
                Some("<lt>".into())
            } else {
                Some(rendered.to_string())
            }
        }
    }
}

impl EntityInputHandler for VimInputState {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let full = self.display_value();
        let utf16: Vec<u16> = full.encode_utf16().collect();
        let start = range_utf16.start.min(utf16.len());
        let end = range_utf16.end.min(utf16.len()).max(start);
        *adjusted_range = Some(start..end);
        String::from_utf16(&utf16[start..end]).ok()
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let pos = self.engine.core.cursor();
        let lines = self.engine.core.lines();
        let mut offset = 0usize;
        for (i, line) in lines.iter().enumerate() {
            if i == pos.row {
                let b = char_to_byte(line, pos.col);
                offset += line[..b].encode_utf16().count();
                break;
            }
            offset += line.encode_utf16().count() + 1;
        }
        Some(UTF16Selection {
            range: offset..offset,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert_ime_text(text);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text_in_range(range_utf16, new_text, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(element_bounds)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

struct VimTextCanvas {
    state: Entity<VimInputState>,
    ime_focus: Option<FocusHandle>,
}

struct VimPrepaint {
    rows: Vec<ShapedRow>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    line_height: Pixels,
}

impl Element for VimTextCanvas {
    type RequestLayoutState = ();
    type PrepaintState = VimPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let st = self.state.read(cx);
        let lh = window.line_height();
        let count = if st.multiline {
            st.engine.core.lines().len().max(st.rows)
        } else {
            1
        };
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (lh * count as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.theme().clone();
        let (active, submode, cursor_pos, vis_region, lines, placeholder) =
            self.state.update(cx, |st, _| {
                (
                    st.active_edit,
                    st.submode(),
                    st.cursor(),
                    st.engine.visual_region(),
                    st.engine.core.lines().to_vec(),
                    st.placeholder.clone(),
                )
            });
        let is_empty = lines.len() == 1 && lines[0].is_empty();

        let text_style = window.text_style();
        let font = text_style.font();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let lh = window.line_height();

        let mut rows = Vec::new();
        let mut selections = Vec::new();
        let mut cursor = None;

        if is_empty && !active && !placeholder.is_empty() {
            let run = TextRun {
                len: placeholder.len(),
                font,
                color: theme.colors.fg_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(placeholder, font_size, &[run], None);
            rows.push(ShapedRow { shaped });
        } else {
            for (row_idx, raw_line) in lines.iter().enumerate() {
                let run = TextRun {
                    len: raw_line.len(),
                    font: font.clone(),
                    color: theme.colors.fg,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(raw_line.clone()),
                    font_size,
                    std::slice::from_ref(&run),
                    None,
                );
                let row_top = bounds.top() + lh * row_idx as f32;

                if active && let Some(region) = &vis_region {
                    let sel_cols: Option<(usize, usize)> = match region {
                        Region::Line { start, end }
                            if row_idx >= start.row && row_idx <= end.row =>
                        {
                            Some((0, char_len(raw_line).max(1)))
                        }
                        Region::Char { start, end, .. }
                            if row_idx >= start.row && row_idx <= end.row =>
                        {
                            let c0 = if row_idx == start.row { start.col } else { 0 };
                            let c1 = if row_idx == end.row {
                                end.col
                            } else {
                                char_len(raw_line)
                            };
                            (c1 > c0).then_some((c0, c1))
                        }
                        Region::Block { start, end, .. }
                            if row_idx >= start.row && row_idx <= end.row =>
                        {
                            let c0 = start.col.min(end.col);
                            let c1 = start.col.max(end.col) + 1;
                            Some((c0, c1))
                        }
                        _ => None,
                    };
                    if let Some((c0, c1)) = sel_cols {
                        let b0 = char_to_byte(raw_line, c0);
                        let b1 = char_to_byte(raw_line, c1);
                        let x0 = shaped.x_for_index(b0);
                        let x1 = if c1 > char_len(raw_line) || b1 == b0 {
                            x0 + px(7.5)
                        } else {
                            shaped.x_for_index(b1)
                        };
                        selections.push(fill(
                            Bounds::from_corners(
                                point(bounds.left() + x0, row_top),
                                point(bounds.left() + x1, row_top + lh),
                            ),
                            theme.colors.selection,
                        ));
                    }
                }

                if active && row_idx == cursor_pos.row {
                    let b_cur = char_to_byte(raw_line, cursor_pos.col);
                    let x_cur = shaped.x_for_index(b_cur);
                    if submode == EmbeddedVimSubmode::Insert {
                        cursor = Some(fill(
                            Bounds::new(point(bounds.left() + x_cur, row_top), size(px(1.8), lh)),
                            theme.colors.accent,
                        ));
                    } else {
                        let b_next = char_to_byte(raw_line, cursor_pos.col + 1);
                        let w = if b_next > b_cur {
                            (shaped.x_for_index(b_next) - x_cur).max(px(7.0))
                        } else {
                            px(7.5)
                        };
                        let mut block_color: Hsla = theme.colors.accent;
                        block_color.a = 0.42;
                        cursor = Some(fill(
                            Bounds::new(point(bounds.left() + x_cur, row_top), size(w, lh)),
                            block_color,
                        ));
                    }
                }

                rows.push(ShapedRow { shaped });
            }
        }

        VimPrepaint {
            rows,
            selections,
            cursor,
            line_height: lh,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(ref fh) = self.ime_focus
            && self.state.read(cx).active_edit
        {
            window.handle_input(fh, ElementInputHandler::new(bounds, self.state.clone()), cx);
        }
        for quad in &prepaint.selections {
            window.paint_quad(quad.clone());
        }
        for (i, row) in prepaint.rows.iter().enumerate() {
            let origin = point(
                bounds.left(),
                bounds.top() + prepaint.line_height * i as f32,
            );
            let _ = row.shaped.paint(
                origin,
                prepaint.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if let Some(cur) = &prepaint.cursor {
            window.paint_quad(cur.clone());
        }
        let rows = std::mem::take(&mut prepaint.rows);
        let lh = prepaint.line_height;
        self.state.update(cx, |st, _| {
            st.last_rows = rows;
            st.last_bounds = Some(bounds);
            st.last_line_height = lh;
        });
    }
}

type ClickCallback = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct VimInput {
    id: ElementId,
    state: Entity<VimInputState>,
    ui_focused: bool,
    show_entry_hint: bool,
    ime_focus: Option<FocusHandle>,
    on_mouse_down: Option<ClickCallback>,
}

impl VimInput {
    pub fn new(id: impl Into<ElementId>, state: Entity<VimInputState>) -> Self {
        Self {
            id: id.into(),
            state,
            ui_focused: false,
            show_entry_hint: true,
            ime_focus: None,
            on_mouse_down: None,
        }
    }

    pub(crate) fn show_entry_hint(mut self, show: bool) -> Self {
        self.show_entry_hint = show;
        self
    }

    pub fn ui_focused(mut self, focused: bool) -> Self {
        self.ui_focused = focused;
        self
    }

    pub fn ime_focus(mut self, focus_handle: FocusHandle) -> Self {
        self.ime_focus = Some(focus_handle);
        self
    }

    pub fn on_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_down = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for VimInput {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let colors = &theme.colors;
        let st = self.state.read(cx);
        let multiline = st.multiline;
        let monospace = st.monospace;
        let active = st.active_edit;
        let submode = st.submode();

        let border_color = if active {
            match submode {
                EmbeddedVimSubmode::Insert => Some(colors.success),
                EmbeddedVimSubmode::Visual => Some(colors.warning),
                _ => Some(colors.accent_strong),
            }
        } else if self.ui_focused {
            Some(colors.focus)
        } else {
            None
        };

        let (tag_text, tag_color) = if active {
            match submode {
                EmbeddedVimSubmode::Insert => ("INS", colors.success),
                EmbeddedVimSubmode::Visual => ("VIS", colors.warning),
                _ => ("VIM", colors.accent),
            }
        } else if self.ui_focused && self.show_entry_hint {
            ("i/RET", colors.fg_muted)
        } else {
            ("", colors.fg_muted)
        };

        let mut box_el = div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_row()
            .items_start()
            .gap(Space::S2.px())
            .px(Space::S2.px())
            .bg(colors.bg_deep)
            .border_1()
            .border_color(border_color.unwrap_or(colors.bg_deep))
            .rounded(theme.metrics.radius)
            .text_size(FontSize::Md.px());

        if multiline {
            box_el = box_el.py(Space::S1.px()).min_h(px(64.0));
        } else {
            box_el = box_el.items_center().h(theme.metrics.control_height);
        }

        if monospace {
            box_el = box_el.font_family(theme.metrics.font_mono.clone());
        }

        if let Some(cb) = self.on_mouse_down {
            box_el = box_el.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                cb(ev, window, cx);
            });
        }

        box_el = box_el.child(div().flex_1().min_w_0().child(VimTextCanvas {
            state: self.state,
            ime_focus: self.ime_focus,
        }));

        if !tag_text.is_empty() {
            box_el = box_el.child(
                div()
                    .font_family(theme.metrics.font_mono.clone())
                    .text_size(FontSize::Xs.px())
                    .text_color(tag_color)
                    .child(tag_text),
            );
        }

        box_el
    }
}
