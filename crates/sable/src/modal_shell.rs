//! Generic `ModalShell<A: ModalApp>` runtime: single `FocusHandle`, sole paint-phase IME
//! Insert text path, epoch-stamped `BoundsBook`, unified `LayerStack` holding
//! `OverlaySpec<ShellOrAppMsg<A::Msg>>` with exactly-once terminal `Msg`, unified H/V
//! `SplitLayout` + `RESIZE` mode, full-layer bounds and frame-error checks, and generic
//! `--control-sock` automation server.

use std::{
    any::Any,
    collections::{BTreeMap, HashMap, HashSet},
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, AsyncApp, ClipboardEntry, ClipboardItem,
    Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, Keystroke, ParentElement, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Task, WeakEntity, Window, deferred, div, point, px,
};
use sable_core::{
    core::{
        DEFAULT_HINT_KEYS, Dir2D, EmbeddedVimSubmode, HintAction, HintSession, HintStepOutcome,
        ModalMode, PendingUiChord, ShellCmd, UxConfig, WhichKeyEntry, hint_verb_entries,
        sable_match, spatial_neighbor, spatial_neighbor_in_pane, spatial_neighbor_with_want,
        universal_leader_bindings, which_key_for_leader, z_chord_entries,
    },
    shell::{
        FocusSnapshot, LayerStack, PaneId, ScrollAlign, SelectionSet, SplitAxis, SplitLayout,
        SplitSlot, TableSort, complete_ex_commands, compute_align_offset_y,
        compute_reveal_offset_y,
    },
    yank::SableTone,
};
use serde::{Deserialize, Serialize};
use vim_engine_rs::registers::{SharedRegisterStore, memory_register_store};

use crate::{
    driver::parse_key_sequence,
    framework::{
        ButtonStyle, CaptureKey, CaptureObservation, CaptureSpec, ClipboardImage, ConfirmOption,
        ConfirmSpec, ContentScrollInfo, ControlId, CustomModalSpec, DrawerSpec, FrameError,
        ModalApp, OverlayId, OverlaySpec, PickerEntry, PickerSpec, RegisteredControl, SableElement,
        ScreenSpec, ShellCtx, ShellEffect, ShellObservation, ShellOrAppMsg, ShellRenderEnv,
        TableScrollInfo, UiFrame, YankPayload, YankSelectionHook, YankSpec, content_clip_id,
        content_scroll_id_from_clip, format_bounded_digest,
    },
    primitives::{
        SableAppShell, SableBadge, SableButton, SableCluster, SableCode, SableKbd, SableStatusbar,
        SableSwitch, SableToolbar, SableWhichKey, highlight_segments,
    },
    target::{BoundsBook, HintOverlay, TargetKind, probe_only, probe_target},
    theme::{ThemeExt as _, ThemeMode, ThemeSet, load_theme_dir, overlay_shadow},
    vim_input::{VimInputState, VimKeyOutcome, read_unnamed_register, yank_into_shared_store},
};

const SCROLL_EDGE_EPS_PX: f32 = 0.5;

fn pane_slot(bg: gpui::Hsla) -> gpui::Div {
    div()
        .min_h_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(bg)
        .overflow_hidden()
}

#[derive(Clone, Debug)]
enum ActiveOverlaySpec<Msg: Clone + 'static> {
    Confirm(ConfirmSpec<ShellOrAppMsg<Msg>>),
    Drawer(DrawerSpec<ShellOrAppMsg<Msg>>),
    Picker(PickerSpec<ShellOrAppMsg<Msg>>),
    CustomModal(CustomModalSpec<Msg>),
    Help { active_tab: String },
}

impl<Msg: Clone + 'static> ActiveOverlaySpec<Msg> {
    fn from_app(spec: OverlaySpec<Msg>) -> Self {
        match spec {
            OverlaySpec::Confirm(c) => Self::Confirm(c.map_msg(ShellOrAppMsg::App)),
            OverlaySpec::Drawer(d) => Self::Drawer(d.map_msg(ShellOrAppMsg::App)),
            OverlaySpec::Picker(p) => Self::Picker(p.map_msg(ShellOrAppMsg::App)),
            OverlaySpec::CustomModal(cm) => Self::CustomModal(cm),
            OverlaySpec::Help { active_tab } => Self::Help { active_tab },
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Confirm(_) => "Confirm",
            Self::Drawer(_) => "Drawer",
            Self::Picker(_) => "Picker",
            Self::CustomModal(_) => "Modal",
            Self::Help { .. } => "Help",
        }
    }
}

#[derive(Clone, Debug)]
struct ActiveOverlayBody<Msg: Clone + 'static> {
    spec: ActiveOverlaySpec<Msg>,
    picker_query: String,
    picker_selected: usize,
}

struct ActiveSubscription {
    _task: Task<()>,
    rx: async_channel::Receiver<Box<dyn Any + Send>>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for ActiveSubscription {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.rx.close();
    }
}

pub struct ModalShell<A: ModalApp> {
    pub app: A,
    focus_handle: FocusHandle,
    pub ux: UxConfig,
    pub mode: ModalMode,
    pub screen: A::Screen,
    pub previous_screen: A::Screen,
    screens: Vec<ScreenSpec<A::Screen>>,
    screen_focus: HashMap<A::Screen, FocusSnapshot>,
    pub active_pane: PaneId,
    pub focused_id: String,
    pub want_x: Option<f32>,
    pub want_y: Option<f32>,
    pub active_region: String,
    pub cell_col: Option<usize>,
    pub editing_cell: Option<(&'static str, String)>,
    overlays: LayerStack<OverlayId, ActiveOverlayBody<A::Msg>>,
    pub splits: SplitLayout,
    pub zoom_main: bool,
    pub show_sidebar: bool,
    pub show_aside: bool,
    show_bottom: HashMap<A::Screen, bool>,
    pub register_store: SharedRegisterStore,
    pub bounds_book: BoundsBook,
    controls: Vec<RegisteredControl<A::Msg>>,
    last_rendered_visual_ids: Vec<String>,
    frame_errors: Vec<FrameError>,
    runtime_invariant_errors: Vec<String>,
    table_selections: HashMap<&'static str, SelectionSet>,
    table_sorts: HashMap<&'static str, TableSort>,
    table_filters: HashMap<&'static str, String>,
    table_scrolls: HashMap<&'static str, ScrollHandle>,
    content_scrolls: HashMap<String, ScrollHandle>,
    active_content_scrolls: Vec<(String, PaneId)>,
    table_row_order: HashMap<&'static str, Vec<(String, YankPayload)>>,
    table_yank_hooks: HashMap<&'static str, YankSelectionHook>,
    vim_fields: HashMap<String, Entity<VimInputState>>,
    pending_vim_field: Option<String>,
    cell_editor: Entity<VimInputState>,
    pub status_msg: String,
    pub last_search: String,
    search_origin_focus: Option<FocusSnapshot>,
    subscriptions: HashMap<String, ActiveSubscription>,
    capture_suspended: bool,
    capture_scroll_target: Option<String>,
    last_capture_id: Option<String>,
    show_ux_toggles: bool,
    window_active: bool,
    _activation_sub: Option<gpui::Subscription>,
    opened_urls: Vec<String>,
}

impl<A: ModalApp> Focusable for ModalShell<A> {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl<A: ModalApp> ModalShell<A> {
    pub fn new(app: A, window: Option<&mut Window>, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let (window_active, activation_sub) = if let Some(win) = window {
            focus_handle.focus(win, cx);
            let active = win.is_window_active();
            let sub = cx.observe_window_activation(win, |this, win, _cx| {
                this.window_active = win.is_window_active();
            });
            (active, Some(sub))
        } else {
            (false, None)
        };
        let screens = app.screens();
        assert!(
            !screens.is_empty(),
            "ModalApp::screens() must return at least one screen"
        );
        let first_screen = screens[0].id;
        let mut show_bottom = HashMap::new();
        for sc in &screens {
            show_bottom.insert(sc.id, sc.default_bottom_open);
        }
        let register_store = memory_register_store();
        let cell_editor = cx.new(|_| VimInputState::single_line("", register_store.clone()));
        let mut shell = Self {
            app,
            focus_handle,
            ux: UxConfig::default(),
            mode: ModalMode::quiescent(),
            screen: first_screen,
            previous_screen: first_screen,
            screens,
            screen_focus: HashMap::new(),
            active_pane: PaneId::Main,
            focused_id: String::new(),
            want_x: None,
            want_y: None,
            active_region: "region:main".into(),
            cell_col: None,
            editing_cell: None,
            overlays: LayerStack::new(),
            splits: SplitLayout::default(),
            zoom_main: false,
            show_sidebar: true,
            show_aside: true,
            show_bottom,
            register_store,
            bounds_book: BoundsBook::new(),
            controls: Vec::new(),
            last_rendered_visual_ids: Vec::new(),
            frame_errors: Vec::new(),
            runtime_invariant_errors: Vec::new(),
            table_selections: HashMap::new(),
            table_sorts: HashMap::new(),
            table_filters: HashMap::new(),
            table_scrolls: HashMap::new(),
            content_scrolls: HashMap::new(),
            active_content_scrolls: Vec::new(),
            table_row_order: HashMap::new(),
            table_yank_hooks: HashMap::new(),
            vim_fields: HashMap::new(),
            pending_vim_field: None,
            cell_editor,
            status_msg: String::new(),
            last_search: String::new(),
            search_origin_focus: None,
            subscriptions: HashMap::new(),
            capture_suspended: false,
            capture_scroll_target: None,
            last_capture_id: None,
            show_ux_toggles: false,
            window_active,
            _activation_sub: activation_sub,
            opened_urls: Vec::new(),
        };
        shell.reconcile_subscriptions(cx);
        shell.sync_capture_state();
        shell
    }

    pub fn focus_handle_clone(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn set_show_ux_toggles(&mut self, show: bool) {
        self.show_ux_toggles = show;
    }

    pub fn show_ux_toggles(&self) -> bool {
        self.show_ux_toggles
    }

    pub fn is_window_active(&self) -> bool {
        self.window_active
    }

    pub fn set_window_active(&mut self, active: bool) {
        self.window_active = active;
    }

    pub fn opened_urls(&self) -> &[String] {
        &self.opened_urls
    }

    fn has_capture(&self) -> bool {
        self.app.capture(self.screen).is_some()
    }

    fn is_shell_cmd_visible(&self, cmd: ShellCmd) -> bool {
        if cmd.is_ux_toggle() && !self.show_ux_toggles {
            return false;
        }
        if cmd == ShellCmd::ResumeCapture && !self.has_capture() {
            return false;
        }
        true
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    /// Audits active controls for yank policy integrity:
    /// - No control labeled "Yank" or "Copy" may opt out with NavigationOnly.
    /// - Every Row/Field/Branch control must carry a non-empty YankPayload.
    pub fn yank_audit_violations(&self) -> Vec<String> {
        let mut errs = Vec::new();
        for ctrl in &self.controls {
            let low = ctrl.label.to_ascii_lowercase();
            match ctrl.yank.as_payload() {
                None => {
                    if low.contains("yank") || low.contains("copy") {
                        errs.push(format!(
                            "[YANK-AUDIT] control {} labeled {} opted out of YankPayload",
                            ctrl.id.as_str(),
                            ctrl.label
                        ));
                    }
                    if matches!(
                        ctrl.kind,
                        TargetKind::CollectionRow { .. }
                            | TargetKind::VimField { .. }
                            | TargetKind::TreeItem { .. }
                    ) {
                        errs.push(format!(
                            "[YANK-AUDIT] data control {} ({:?}) missing YankPayload",
                            ctrl.id.as_str(),
                            ctrl.kind
                        ));
                    }
                }
                Some(p) => {
                    if p.as_clipboard_text().trim().is_empty() {
                        errs.push(format!(
                            "[YANK-AUDIT] control {} has empty YankPayload",
                            ctrl.id.as_str()
                        ));
                    }
                }
            }
        }
        errs
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn push_test_overlay(
        &mut self,
        id: OverlayId,
        spec: OverlaySpec<A::Msg>,
        cx: &mut Context<Self>,
    ) {
        self.push_internal_overlay(id, ActiveOverlaySpec::from_app(spec), cx);
    }

    fn current_screen_spec(&self) -> &ScreenSpec<A::Screen> {
        self.screens
            .iter()
            .find(|s| s.id == self.screen)
            .unwrap_or(&self.screens[0])
    }

    pub fn is_bottom_visible(&self) -> bool {
        self.show_bottom.get(&self.screen).copied().unwrap_or(false)
    }

    pub fn visible_split_slots(&self) -> Vec<SplitSlot> {
        if self.zoom_main {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.current_screen_spec().has_sidebar && self.show_sidebar {
            out.push(SplitSlot::Sidebar);
        }
        if self.show_aside {
            out.push(SplitSlot::Aside);
        }
        if self.is_bottom_visible() {
            out.push(SplitSlot::Bottom);
        }
        out
    }

    fn snapshot_focus(&self) -> FocusSnapshot {
        FocusSnapshot {
            target_id: self.focused_id.clone(),
            pane: self.active_pane,
            region: self.active_region.clone(),
            want_x: self.want_x,
            want_y: self.want_y,
            cell_col: self.cell_col,
        }
    }

    fn restore_focus(&mut self, snap: FocusSnapshot) {
        self.focused_id = snap.target_id;
        self.active_pane = snap.pane;
        self.active_region = snap.region;
        self.want_x = snap.want_x;
        self.want_y = snap.want_y;
        self.cell_col = snap.cell_col;
    }

    fn selection_snapshot(&self) -> HashMap<&'static str, Vec<String>> {
        let mut out = HashMap::new();
        for (&tid, sel) in &self.table_selections {
            if let Some(order) = self.table_row_order.get(tid) {
                let ordered: Vec<String> = order
                    .iter()
                    .filter(|(k, _)| sel.contains(k))
                    .map(|(k, _)| k.clone())
                    .collect();
                out.insert(tid, ordered);
            } else {
                out.insert(tid, sel.sorted_ids());
            }
        }
        out
    }

    fn reconcile_subscriptions(&mut self, cx: &mut Context<Self>) {
        let desired = self.app.subscriptions();
        let desired_keys: HashSet<String> = desired.iter().map(|s| s.key().to_owned()).collect();
        self.subscriptions.retain(|k, _| desired_keys.contains(k));
        for sub in desired {
            let key = sub.key().to_owned();
            if self.subscriptions.contains_key(&key) {
                continue;
            }
            let started = sub.start();
            let rx_guard = started.rx.clone();
            let rx = started.rx;
            let map = started.map;
            let cancelled = Arc::new(AtomicBool::new(false));
            let cancelled_pump = Arc::clone(&cancelled);
            let task = cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                while let Ok(raw) = rx.recv().await {
                    if cancelled_pump.load(Ordering::Acquire) {
                        break;
                    }
                    let msg = map(raw);
                    let ok = this
                        .update(cx, |shell, cx| {
                            shell.dispatch_app_msg(msg, cx);
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            });
            self.subscriptions.insert(
                key,
                ActiveSubscription {
                    _task: task,
                    rx: rx_guard,
                    cancelled,
                },
            );
        }
    }

    pub fn rest_mode(&self) -> ModalMode {
        if self.overlays.is_empty()
            && !self.capture_suspended
            && self.app.capture(self.screen).is_some()
        {
            ModalMode::Capture
        } else {
            ModalMode::quiescent()
        }
    }

    fn sync_capture_state(&mut self) {
        let spec_id = self.app.capture(self.screen).map(|s| s.id().to_owned());
        if spec_id != self.last_capture_id {
            self.last_capture_id = spec_id;
            self.capture_suspended = false;
        }
        if self.overlays.is_empty()
            && (self.mode.is_quiescent() || matches!(self.mode, ModalMode::Capture))
        {
            self.mode = self.rest_mode();
        }
    }

    pub fn dispatch_app_msg(&mut self, msg: A::Msg, cx: &mut Context<Self>) {
        let mut ctx = ShellCtx::with_snapshot(
            self.selection_snapshot(),
            self.focused_id.clone(),
            self.window_active,
        );
        self.app.update(msg, &mut ctx);
        for effect in ctx.drain_effects() {
            self.apply_effect(effect, cx);
        }
        self.reconcile_subscriptions(cx);
        self.sync_capture_state();
        cx.notify();
    }

    fn dispatch_shell_or_app(&mut self, msg: ShellOrAppMsg<A::Msg>, cx: &mut Context<Self>) {
        match msg {
            ShellOrAppMsg::ShellCommand(cmd_id) => self.run_shell_command(&cmd_id, cx),
            ShellOrAppMsg::App(app_msg) => self.dispatch_app_msg(app_msg, cx),
        }
    }

    fn apply_effect(&mut self, effect: ShellEffect<A::Screen, A::Msg>, cx: &mut Context<Self>) {
        match effect {
            ShellEffect::SwitchScreen(target) => self.switch_screen(target, cx),
            ShellEffect::PushOverlay(id, spec) => {
                self.push_internal_overlay(id, ActiveOverlaySpec::from_app(spec), cx);
            }
            ShellEffect::ReplaceOverlay(id, spec) => {
                let lifted = ActiveOverlaySpec::from_app(spec);
                if let Some(existing) = self.overlays.frames().iter().find(|o| o.id == id).cloned()
                {
                    self.overlays.replace(
                        &id,
                        ActiveOverlayBody {
                            spec: lifted,
                            picker_query: existing.spec.picker_query,
                            picker_selected: existing.spec.picker_selected,
                        },
                    );
                } else {
                    self.push_internal_overlay(id, lifted, cx);
                }
            }
            ShellEffect::CloseOverlay(id) => {
                // App-initiated close_overlay is silent (never fires on_dismiss)
                let was_top = self.overlays.top().is_some_and(|o| o.id == id);
                if let Some(frame) = self.overlays.remove(&id)
                    && was_top
                {
                    self.mode = self.rest_mode();
                    self.restore_focus(frame.saved_focus);
                }
            }
            ShellEffect::ClearSelection(table_id) => {
                if let Some(sel) = self.table_selections.get_mut(table_id) {
                    sel.clear();
                }
            }
            ShellEffect::SetTableFilter(table_id, query) => {
                let q = query.trim().to_owned();
                if q.is_empty() || q.eq_ignore_ascii_case("all") || q.eq_ignore_ascii_case("clear")
                {
                    self.table_filters.remove(table_id);
                } else {
                    self.table_filters.insert(table_id, q);
                }
            }
            ShellEffect::EnterVimField(id) => {
                if self.try_enter_vim_field_by_id(&id, cx) {
                    self.pending_vim_field = None;
                } else {
                    self.pending_vim_field = Some(id);
                }
            }
            ShellEffect::SetBottomVisible(visible) => {
                self.show_bottom.insert(self.screen, visible);
                if !visible && self.active_pane == PaneId::Bottom {
                    self.exit_any_vim_edit(cx);
                    self.focused_id.clear();
                }
            }
            ShellEffect::Yank(payload) => self.yank_payload(&payload, cx),
            ShellEffect::OpenUrl(url) => {
                self.opened_urls.push(url.clone());
                cx.open_url(&url);
            }
            ShellEffect::ReadClipboardImage(on_result) => {
                let image = cx.read_from_clipboard().and_then(|item| {
                    item.into_entries()
                        .into_iter()
                        .find_map(|entry| match entry {
                            ClipboardEntry::Image(img) => Some(ClipboardImage {
                                mime: img.format.mime_type().to_owned(),
                                bytes: img.bytes,
                            }),
                            _ => None,
                        })
                });
                self.dispatch_app_msg(on_result(image), cx);
            }
            ShellEffect::Status(msg) => self.status_msg = msg,
        }
    }

    fn push_internal_overlay(
        &mut self,
        id: OverlayId,
        spec: ActiveOverlaySpec<A::Msg>,
        cx: &mut Context<Self>,
    ) {
        if self.overlays.contains(&id) {
            self.runtime_invariant_errors.push(format!(
                "[OVERLAY-DUP] duplicate overlay id `{}` pushed onto LayerStack",
                id.as_str()
            ));
            return;
        }
        self.exit_any_vim_edit(cx);
        let saved_focus = self.snapshot_focus();
        let initial_focus = match &spec {
            ActiveOverlaySpec::Confirm(_) => "confirm:accept".to_owned(),
            ActiveOverlaySpec::Drawer(d) => d
                .tabs
                .first()
                .map(|(tid, _, _)| format!("drawer:tab:{tid}"))
                .unwrap_or_else(|| "drawer:close".to_owned()),
            ActiveOverlaySpec::Picker(_) => "picker:input".to_owned(),
            ActiveOverlaySpec::CustomModal(_) => String::new(),
            ActiveOverlaySpec::Help { .. } => "help:tab:nav".to_owned(),
        };
        let picker_selected = match &spec {
            ActiveOverlaySpec::Picker(p) => p
                .active_key
                .as_ref()
                .and_then(|ak| p.entries.iter().position(|e| &e.key == ak))
                .unwrap_or(0),
            _ => 0,
        };
        self.overlays.push(
            id,
            ActiveOverlayBody {
                spec,
                picker_query: String::new(),
                picker_selected,
            },
            saved_focus,
            initial_focus.clone(),
        );
        self.mode = self.rest_mode();
        self.active_pane = PaneId::Overlay;
        self.active_region = "region:overlay".into();
        self.focused_id = initial_focus;
        self.cell_col = None;
        cx.notify();
    }

    /// Dismisses top overlay by user action (Esc / q / Cancel): restores focus and emits
    /// `on_dismiss` ONCE (never also emitting confirm_msg / on_pick).
    fn dismiss_top_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(frame) = self.overlays.pop() else {
            return false;
        };
        let frame_label = frame.spec.spec.label().to_owned();
        self.mode = self.rest_mode();
        self.restore_focus(frame.saved_focus);
        let dismiss_msg = match frame.spec.spec {
            ActiveOverlaySpec::Confirm(c) => Some(c.on_dismiss),
            ActiveOverlaySpec::Drawer(d) => Some(d.on_dismiss),
            ActiveOverlaySpec::Picker(p) => Some(p.on_dismiss),
            ActiveOverlaySpec::CustomModal(cm) => Some(ShellOrAppMsg::App(cm.on_dismiss)),
            ActiveOverlaySpec::Help { .. } => None,
        };
        if let Some(m) = dismiss_msg {
            self.dispatch_shell_or_app(m, cx);
        }
        self.status_msg = format!("Closed {frame_label} (focus -> {})", self.focused_id);
        cx.notify();
        true
    }

    /// Completes top overlay with an accepting terminal Msg (confirm_msg or on_pick):
    /// pops stack, restores focus, and emits ONLY `terminal_msg` (NEVER `on_dismiss`!).
    fn accept_top_overlay(&mut self, terminal_msg: ShellOrAppMsg<A::Msg>, cx: &mut Context<Self>) {
        if let Some(frame) = self.overlays.pop() {
            self.mode = self.rest_mode();
            self.restore_focus(frame.saved_focus);
        }
        self.dispatch_shell_or_app(terminal_msg, cx);
        cx.notify();
    }

    fn yank_payload(&mut self, payload: &YankPayload, cx: &mut App) {
        let clip = payload.as_clipboard_text();
        if clip.trim().is_empty() {
            return;
        }
        yank_into_shared_store(&self.register_store, &clip, payload.is_linewise());
        cx.write_to_clipboard(ClipboardItem::new_string(clip));
        self.status_msg = format!("Yanked {} into \"0", payload.status_summary());
    }

    fn exit_any_vim_edit(&mut self, cx: &mut Context<Self>) {
        for ent in self.vim_fields.values() {
            ent.update(cx, |s, _| s.exit_edit());
        }
        self.cell_editor.update(cx, |s, _| s.exit_edit());
        self.editing_cell = None;
    }

    fn active_vim_entity(&self) -> Option<Entity<VimInputState>> {
        if self.editing_cell.is_some() {
            return Some(self.cell_editor.clone());
        }
        self.vim_fields.get(&self.focused_id).cloned()
    }

    pub fn switch_screen(&mut self, next: A::Screen, cx: &mut Context<Self>) {
        if next == self.screen {
            if self.capture_suspended {
                self.capture_suspended = false;
                self.sync_capture_state();
                cx.notify();
            }
            return;
        }
        self.exit_any_vim_edit(cx);
        self.pending_vim_field = None;
        self.screen_focus.insert(self.screen, self.snapshot_focus());
        self.previous_screen = self.screen;
        self.screen = next;
        self.capture_suspended = false;
        self.last_capture_id = self.app.capture(next).map(|s| s.id().to_owned());
        self.mode = self.rest_mode();
        self.cell_col = None;
        if let Some(saved) = self.screen_focus.get(&next).cloned() {
            self.restore_focus(saved);
        } else {
            self.focused_id.clear();
            self.active_pane = PaneId::Main;
            self.active_region = "region:main".into();
        }
        self.status_msg = format!("Switched to {}", self.current_screen_spec().title);
        cx.notify();
    }

    fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        let mut entries: Vec<PickerEntry<ShellOrAppMsg<A::Msg>>> = Vec::new();
        for spec in &self.screens {
            let title = format!("Switch to {}", spec.title);
            entries.push(PickerEntry {
                key: format!("screen:{}", spec.slug),
                label: title.clone(),
                meta: Some("View".into()),
                keys_hint: Some(format!(
                    "SPC {}",
                    self.screens
                        .iter()
                        .position(|s| s.id == spec.id)
                        .unwrap_or(0)
                        + 1
                )),
                search_haystack: format!("{} {} view screen", spec.slug, spec.title).to_lowercase(),
                yank: YankPayload::inline(spec.slug),
                on_pick: ShellOrAppMsg::ShellCommand(format!("screen:{}", spec.slug)),
            });
        }
        let has_capture = self.app.capture(self.screen).is_some();
        for b in universal_leader_bindings() {
            if b.id == "palette" {
                continue;
            }
            if !self.show_ux_toggles && matches!(b.id.as_str(), "ux-field" | "ux-nav" | "ux-hint") {
                continue;
            }
            if !has_capture && b.id == "capture-resume" {
                continue;
            }
            let keys = b.leader.as_deref().map(|l| format!("SPC {l}"));
            let lbl = if b.label.is_empty() {
                b.id.clone()
            } else {
                b.label.clone()
            };
            entries.push(PickerEntry {
                key: b.id.clone(),
                label: lbl.clone(),
                meta: Some("Shell".into()),
                keys_hint: keys,
                search_haystack: format!("{} {lbl}", b.id).to_lowercase(),
                yank: YankPayload::inline(b.id.clone()),
                on_pick: ShellOrAppMsg::ShellCommand(b.id),
            });
        }
        let local = self.app.local_keymap(self.screen);
        for lb in local.entries() {
            entries.push(PickerEntry {
                key: format!("local:{}", lb.key),
                label: lb.label.to_owned(),
                meta: Some(self.current_screen_spec().title.to_owned()),
                keys_hint: Some(format!(", {}", lb.key)),
                search_haystack: format!("{} {}", lb.label, lb.key).to_lowercase(),
                yank: YankPayload::inline(lb.label),
                on_pick: ShellOrAppMsg::App(lb.msg.clone()),
            });
        }
        let picker = PickerSpec {
            title: "Command Palette".into(),
            placeholder:
                "Type to filter shell & screen commands (C-n/C-p/Tab · RET run · Esc close)..."
                    .into(),
            active_key: None,
            entries,
            on_dismiss: ShellOrAppMsg::ShellCommand("noop".into()),
        };
        self.push_internal_overlay(
            OverlayId::new("palette"),
            ActiveOverlaySpec::Picker(picker),
            cx,
        );
    }

    fn app_ex_entries(&self, cx: &App) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .screens
            .iter()
            .map(|s| (s.slug.to_owned(), format!("Switch to {} screen", s.title)))
            .collect();
        for cmd in self.app.ex_commands() {
            out.push((cmd.command.to_owned(), cmd.description.to_owned()));
        }
        for theme in cx.theme_set().iter() {
            out.push((
                format!("theme {}", theme.name),
                format!("Switch to the {} theme {}", theme.appearance, theme.name),
            ));
        }
        out
    }

    fn open_help_overlay(&mut self, cx: &mut Context<Self>) {
        self.push_internal_overlay(
            OverlayId::new("help"),
            ActiveOverlaySpec::Help {
                active_tab: "nav".into(),
            },
            cx,
        );
    }

    fn enter_resize_mode(&mut self, cx: &mut Context<Self>) {
        if !self.overlays.is_empty() {
            self.status_msg = "Close overlay before resizing splits".into();
            return;
        }
        if self.zoom_main {
            self.status_msg = "Unzoom first (SPC w m) before resizing splits".into();
            return;
        }
        let visible = self.visible_split_slots();
        if visible.is_empty() {
            self.status_msg = "No split visible (SPC w s vertical, SPC w v aside)".into();
            return;
        }
        let horizontal_slot =
            SplitLayout::target_for_axis(SplitAxis::Horizontal, self.active_pane, None, &visible);
        self.mode = ModalMode::Resize { horizontal_slot };
        self.status_msg =
            "RESIZE mode: </> or h/l width · j/k height · Tab cycle · = equalize · Esc done".into();
        cx.notify();
    }

    fn run_shell_command(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "noop" {
            return;
        }
        if let Some(slug) = id.strip_prefix("screen:") {
            if let Some(sc) = self.screens.iter().find(|s| s.slug == slug) {
                let sid = sc.id;
                self.switch_screen(sid, cx);
            }
            return;
        }
        let Some(cmd) = ShellCmd::from_id(id) else {
            self.status_msg = format!("Unknown shell command: {id}");
            cx.notify();
            return;
        };
        match cmd {
            ShellCmd::Palette => self.open_command_palette(cx),
            ShellCmd::TabLast => self.switch_screen(self.previous_screen, cx),
            ShellCmd::WinLeft => self.move_pane(Some(Dir2D::Left), cx),
            ShellCmd::WinDown => self.move_pane(Some(Dir2D::Down), cx),
            ShellCmd::WinUp => self.move_pane(Some(Dir2D::Up), cx),
            ShellCmd::WinRight => self.move_pane(Some(Dir2D::Right), cx),
            ShellCmd::WinCycle => self.move_pane(None, cx),
            ShellCmd::WinZoom => {
                self.zoom_main = !self.zoom_main;
                self.status_msg = format!("Zoom main -> {}", self.zoom_main);
            }
            ShellCmd::WinResizeMode => self.enter_resize_mode(cx),
            ShellCmd::WinEqualize => {
                self.zoom_main = false;
                self.show_sidebar = true;
                self.show_aside = true;
                self.splits.reset_all();
                self.status_msg = "Equalized all H/V splits".into();
            }
            ShellCmd::WinToggleBottom => {
                let cur = self.is_bottom_visible();
                self.show_bottom.insert(self.screen, !cur);
                self.status_msg = format!("Bottom split -> {}", !cur);
            }
            ShellCmd::WinToggleSidebar => {
                self.show_sidebar = !self.show_sidebar;
                self.status_msg = format!("Sidebar split -> {}", self.show_sidebar);
            }
            ShellCmd::WinToggleAside => {
                self.show_aside = !self.show_aside;
                self.status_msg = format!("Inspector split -> {}", self.show_aside);
            }
            ShellCmd::View1 => {
                if let Some(s) = self.screens.first() {
                    let sid = s.id;
                    self.switch_screen(sid, cx);
                }
            }
            ShellCmd::View2 => {
                if let Some(s) = self.screens.get(1) {
                    let sid = s.id;
                    self.switch_screen(sid, cx);
                }
            }
            ShellCmd::View3 => {
                if let Some(s) = self.screens.get(2) {
                    let sid = s.id;
                    self.switch_screen(sid, cx);
                }
            }
            ShellCmd::ViewNext => {
                let idx = self
                    .screens
                    .iter()
                    .position(|s| s.id == self.screen)
                    .unwrap_or(0);
                let next = self.screens[(idx + 1) % self.screens.len()].id;
                self.switch_screen(next, cx);
            }
            ShellCmd::ViewPrev => {
                let idx = self
                    .screens
                    .iter()
                    .position(|s| s.id == self.screen)
                    .unwrap_or(0);
                let prev = self.screens[(idx + self.screens.len() - 1) % self.screens.len()].id;
                self.switch_screen(prev, cx);
            }
            ShellCmd::SearchOpen => {
                self.search_origin_focus = Some(self.snapshot_focus());
                self.mode = ModalMode::Search {
                    query: String::new(),
                    backward: false,
                };
            }
            ShellCmd::SearchClear => {
                self.last_search.clear();
                self.table_filters.clear();
                for sel in self.table_selections.values_mut() {
                    sel.clear();
                }
                self.status_msg = "Cleared search, filters & selections".into();
            }
            ShellCmd::ToggleTheme => {
                cx.toggle_theme();
                self.status_msg = theme_status(cx);
            }
            ShellCmd::UxField if self.show_ux_toggles => {
                self.ux.field_coupling = self.ux.field_coupling.cycle();
                self.status_msg = format!("Axis 1 -> {}", self.ux.field_coupling.short());
            }
            ShellCmd::UxNav if self.show_ux_toggles => {
                self.ux.nav_topology = self.ux.nav_topology.cycle();
                self.status_msg = format!("Axis 2 -> {}", self.ux.nav_topology.short());
            }
            ShellCmd::UxHint if self.show_ux_toggles => {
                self.ux.hint_semantics = self.ux.hint_semantics.cycle();
                self.status_msg = format!("Axis 3 -> {}", self.ux.hint_semantics.short());
            }
            ShellCmd::UxField | ShellCmd::UxNav | ShellCmd::UxHint => return,
            ShellCmd::ResumeCapture => {
                if self.has_capture() {
                    self.capture_suspended = false;
                    self.mode = self.rest_mode();
                    self.status_msg.clear();
                } else {
                    self.status_msg = "This screen has no capture mode".into();
                }
            }
            ShellCmd::HelpKeys => self.open_help_overlay(cx),
        }
        cx.notify();
    }

    fn printable_char(ks: &Keystroke) -> Option<char> {
        if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform {
            return None;
        }
        if let Some(s) = &ks.key_char {
            let mut it = s.chars();
            let first = it.next()?;
            if it.next().is_none() {
                return Some(first);
            }
        }
        let k = ks.key.as_str();
        if k.chars().count() == 1 {
            let c = k.chars().next()?;
            if ks.modifiers.shift && c.is_ascii_lowercase() {
                Some(c.to_ascii_uppercase())
            } else {
                Some(c)
            }
        } else {
            None
        }
    }

    fn focused_control(&self) -> Option<&RegisteredControl<A::Msg>> {
        self.controls
            .iter()
            .find(|c| c.id.as_str() == self.focused_id)
    }

    fn active_table_id(&self) -> Option<&'static str> {
        self.focused_control()
            .and_then(|c| c.table_id)
            .or_else(|| self.controls.iter().find_map(|c| c.table_id))
    }

    fn current_visual_keys(&self) -> Vec<String> {
        let ModalMode::UiVisual { anchor } = self.mode else {
            return Vec::new();
        };
        let Some(tid) = self.active_table_id() else {
            return Vec::new();
        };
        let rows: Vec<&RegisteredControl<A::Msg>> = self
            .controls
            .iter()
            .filter(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
            .collect();
        let cur_idx = rows
            .iter()
            .position(|c| c.id.as_str() == self.focused_id)
            .unwrap_or(anchor.min(rows.len().saturating_sub(1)));
        let lo = anchor.min(cur_idx);
        let hi = anchor.max(cur_idx);
        rows.iter()
            .enumerate()
            .filter(|(i, _)| *i >= lo && *i <= hi)
            .filter_map(|(_, c)| c.table_row_key.clone())
            .collect()
    }

    fn assign_focus(&mut self, id: String) -> bool {
        if let Some(c) = self.controls.iter().find(|c| c.id.as_str() == id).cloned() {
            self.focused_id = id;
            self.active_pane = c.pane;
            self.active_region = c.region;
            if c.table_row_key.is_none() {
                self.cell_col = None;
            }
            true
        } else {
            self.focused_id = id;
            false
        }
    }

    fn set_focus_id(&mut self, id: String, cx: &mut Context<Self>) {
        if self.assign_focus(id) {
            self.reveal_focused_in_scroll();
        }
        cx.notify();
    }

    fn set_focus_id_no_reveal(&mut self, id: String) {
        self.assign_focus(id);
        self.want_x = None;
        self.want_y = None;
    }

    fn reveal_focused_in_scroll(&self) {
        let Some(ctrl) = self.focused_control() else {
            return;
        };
        let Some(clip_id) = ctrl.scroll_clip.as_deref() else {
            return;
        };
        let handle = if let Some(tid) = ctrl.table_id {
            self.table_scrolls.get(tid)
        } else if let Some(scroll_id) = content_scroll_id_from_clip(clip_id) {
            self.content_scrolls.get(scroll_id)
        } else {
            None
        };
        let Some(handle) = handle else {
            return;
        };
        let (Some(rect), Some(clip)) = (
            self.bounds_book.get(ctrl.id.as_str()),
            self.bounds_book.get_clip(clip_id),
        ) else {
            return;
        };
        let cur_y = f32::from(handle.offset().y);
        let max_y = f32::from(handle.max_offset().y).abs();
        if let Some(next_y) = compute_reveal_offset_y(
            rect.y,
            rect.bottom(),
            clip.y,
            clip.bottom(),
            cur_y,
            max_y,
            6.0,
        ) {
            handle.set_offset(point(handle.offset().x, px(next_y)));
        }
    }

    fn move_pane(&mut self, dir: Option<Dir2D>, cx: &mut Context<Self>) {
        if !self.overlays.is_empty() {
            return;
        }
        let mut panes: Vec<PaneId> = Vec::new();
        for c in &self.controls {
            if !panes.contains(&c.pane) {
                panes.push(c.pane);
            }
        }
        if panes.len() <= 1 {
            return;
        }
        let next_pane = if let Some(d) = dir {
            let reg_ids: Vec<String> = panes
                .iter()
                .map(|p| p.region_target_id().to_owned())
                .collect();
            let cur_reg = self.active_pane.region_target_id().to_owned();
            let pairs = self.bounds_book.pairs(&reg_ids);
            if let Some(origin) = self.bounds_book.get(&cur_reg)
                && let Some(picked) = spatial_neighbor(Some(&cur_reg), origin, d, &pairs)
            {
                panes
                    .iter()
                    .copied()
                    .find(|p| p.region_target_id() == picked)
                    .unwrap_or(self.active_pane)
            } else {
                let idx = panes
                    .iter()
                    .position(|p| *p == self.active_pane)
                    .unwrap_or(0);
                match d {
                    Dir2D::Right | Dir2D::Down => panes[(idx + 1).min(panes.len() - 1)],
                    Dir2D::Left | Dir2D::Up => panes[idx.saturating_sub(1)],
                }
            }
        } else {
            let idx = panes
                .iter()
                .position(|p| *p == self.active_pane)
                .unwrap_or(0);
            panes[(idx + 1) % panes.len()]
        };
        if let Some(first) = self.controls.iter().find(|c| c.pane == next_pane) {
            self.set_focus_id(first.id.as_str().to_owned(), cx);
            self.status_msg = format!("Focused {} pane", next_pane.label());
        }
    }

    fn move_directional(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        for _ in 0..count.max(1) {
            // In cell mode, h/l steps table columns directly!
            if let Some(col) = self.cell_col
                && dir.is_horizontal()
                && let Some(ctrl) = self.focused_control()
                && !ctrl.table_cell_yanks.is_empty()
            {
                let ncols = ctrl.table_cell_yanks.len();
                let next = match dir {
                    Dir2D::Left => col.saturating_sub(1),
                    Dir2D::Right => (col + 1).min(ncols - 1),
                    _ => col,
                };
                self.cell_col = Some(next);
                cx.notify();
                continue;
            }

            // Table rows vertical stepping: step directly across ALL logical rows (including off-screen!)
            if !dir.is_horizontal()
                && let Some(ctrl) = self.focused_control()
                && let Some(tid) = ctrl.table_id
                && ctrl.table_row_key.is_some()
            {
                let rows: Vec<String> = self
                    .controls
                    .iter()
                    .filter(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                    .map(|c| c.id.as_str().to_owned())
                    .collect();
                if let Some(pos) = rows.iter().position(|id| id == &self.focused_id) {
                    let next = match dir {
                        Dir2D::Down if pos + 1 < rows.len() => Some(rows[pos + 1].clone()),
                        Dir2D::Up if pos > 0 => Some(rows[pos - 1].clone()),
                        _ => None,
                    };
                    if let Some(nid) = next {
                        self.set_focus_id(nid, cx);
                        continue;
                    }
                }
            }

            let same_pane_ids: Vec<String> = self
                .controls
                .iter()
                .filter(|c| c.pane == self.active_pane)
                .map(|c| c.id.as_str().to_owned())
                .collect();
            let same_pane_pairs = self.bounds_book.visible_pairs(&same_pane_ids);
            let other_pane_ids: Vec<String> = self
                .controls
                .iter()
                .filter(|c| {
                    c.pane != self.active_pane
                        && (self.overlays.is_empty() || c.pane == PaneId::Overlay)
                })
                .map(|c| c.id.as_str().to_owned())
                .collect();
            let other_pane_pairs = self.bounds_book.visible_pairs(&other_pane_ids);
            if let Some(origin) = self.bounds_book.get(&self.focused_id) {
                let (_, oy) = origin.center();
                let anchor_x = origin.x + origin.w.min(48.0) * 0.5;
                let want = if dir.is_horizontal() {
                    self.want_y.or(Some(oy))
                } else {
                    self.want_x.or(Some(anchor_x))
                };
                let next_in_clip = self
                    .focused_control()
                    .and_then(|c| c.scroll_clip.as_deref())
                    .filter(|cid| content_scroll_id_from_clip(cid).is_some())
                    .and_then(|cid| {
                        let same_clip_ids: Vec<String> = self
                            .controls
                            .iter()
                            .filter(|c| c.scroll_clip.as_deref() == Some(cid))
                            .map(|c| c.id.as_str().to_owned())
                            .collect();
                        let clip_pairs = self.bounds_book.pairs(&same_clip_ids);
                        spatial_neighbor_in_pane(
                            Some(&self.focused_id),
                            origin,
                            dir,
                            want,
                            &clip_pairs,
                        )
                    });
                let next_in_pane = next_in_clip.or_else(|| {
                    spatial_neighbor_in_pane(
                        Some(&self.focused_id),
                        origin,
                        dir,
                        want,
                        &same_pane_pairs,
                    )
                });
                if let Some(next_id) = next_in_pane.or_else(|| {
                    spatial_neighbor_with_want(
                        Some(&self.focused_id),
                        origin,
                        dir,
                        want,
                        &other_pane_pairs,
                    )
                }) {
                    if dir.is_horizontal() {
                        self.want_y = want;
                        self.want_x = None;
                    } else {
                        self.want_x = want;
                        self.want_y = None;
                    }
                    self.set_focus_id(next_id, cx);
                }
                continue;
            }
            // Linear fallback only before first-frame bounds are recorded
            let pane_ids: Vec<String> = self
                .controls
                .iter()
                .filter(|c| c.pane == self.active_pane)
                .map(|c| c.id.as_str().to_owned())
                .collect();
            if let Some(pos) = pane_ids.iter().position(|id| id == &self.focused_id) {
                let next = match dir {
                    Dir2D::Down | Dir2D::Right if pos + 1 < pane_ids.len() => {
                        Some(pane_ids[pos + 1].clone())
                    }
                    Dir2D::Up | Dir2D::Left if pos > 0 => Some(pane_ids[pos - 1].clone()),
                    _ => None,
                };
                if let Some(nid) = next {
                    self.set_focus_id(nid, cx);
                }
            }
        }
    }

    fn start_hints(&mut self, action: HintAction, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .controls
            .iter()
            .filter(|c| self.overlays.is_empty() || c.pane == PaneId::Overlay)
            .map(|c| c.id.as_str().to_owned())
            .collect();
        let pairs = self.bounds_book.visible_pairs(&ids);
        if pairs.is_empty() {
            self.status_msg = "No visible targets recorded yet".into();
            return;
        }
        let session = HintSession::new(
            &pairs,
            self.bounds_book.viewport(),
            DEFAULT_HINT_KEYS,
            action,
        );
        let count = session.items.len();
        self.mode = ModalMode::Hint(session);
        self.status_msg = format!(
            "{} ({count} targets) — type 2-char tag, BS undo, Esc cancel",
            action.badge_label()
        );
        cx.notify();
    }

    fn execute_hint_action(&mut self, id: &str, action: HintAction, cx: &mut Context<Self>) {
        if !action.is_persistent() {
            self.mode = self.rest_mode();
        }
        match action {
            HintAction::Focus => self.set_focus_id(id.to_owned(), cx),
            HintAction::Activate | HintAction::RapidActivate => {
                self.set_focus_id(id.to_owned(), cx);
                self.activate_focused(false, cx);
            }
            HintAction::Yank => {
                if let Some(ctrl) = self.controls.iter().find(|c| c.id.as_str() == id).cloned()
                    && let Some(p) = ctrl.yank.as_payload()
                {
                    self.yank_payload(p, cx);
                }
            }
            HintAction::ToggleMark => {
                let prev = self.focused_id.clone();
                self.set_focus_id(id.to_owned(), cx);
                self.toggle_mark_or_control(cx);
                self.set_focus_id(prev, cx);
            }
            HintAction::Delete => {
                if let Some(ctrl) = self.controls.iter().find(|c| c.id.as_str() == id).cloned()
                    && let Some(del) = ctrl.on_row_delete
                {
                    self.dispatch_app_msg(del, cx);
                }
            }
            HintAction::Inspect => {
                self.set_focus_id(id.to_owned(), cx);
                self.activate_focused(false, cx);
            }
        }
    }

    fn activate_focused(&mut self, from_space: bool, cx: &mut Context<Self>) {
        // Handle shell-owned overlay controls first
        if let Some(top) = self.overlays.top().cloned() {
            match top.spec.spec {
                ActiveOverlaySpec::Confirm(spec) => {
                    if self.focused_id == "confirm:accept" {
                        if !from_space {
                            self.accept_top_overlay(spec.confirm_msg, cx);
                        }
                        return;
                    }
                    if self.focused_id == "confirm:cancel" {
                        if !from_space {
                            self.dismiss_top_overlay(cx);
                        }
                        return;
                    }
                    for opt in &spec.options {
                        match opt {
                            ConfirmOption::Toggle { id, on_toggle, .. }
                                if self.focused_id == *id =>
                            {
                                self.dispatch_shell_or_app(on_toggle.clone(), cx);
                                return;
                            }
                            ConfirmOption::Choice { id, choices, .. } => {
                                for (choice_lbl, msg) in choices {
                                    if self.focused_id == format!("{id}:{choice_lbl}") {
                                        self.dispatch_shell_or_app(msg.clone(), cx);
                                        return;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    return;
                }
                ActiveOverlaySpec::Drawer(spec) => {
                    if self.focused_id == "drawer:close" {
                        if !from_space {
                            self.dismiss_top_overlay(cx);
                        }
                        return;
                    }
                    if self.focused_id == "drawer:act:yank" {
                        if !from_space {
                            self.yank_payload(&spec.yank_payload, cx);
                        }
                        return;
                    }
                    if self.focused_id == "drawer:act:primary" {
                        if !from_space && let Some((_, msg)) = spec.primary_action {
                            self.dispatch_shell_or_app(msg, cx);
                        }
                        return;
                    }
                    for (tid, _, msg) in &spec.tabs {
                        if self.focused_id == format!("drawer:tab:{tid}") {
                            self.dispatch_shell_or_app(msg.clone(), cx);
                            return;
                        }
                    }
                    if let Some(idx_str) = self.focused_id.strip_prefix("drawer:field:")
                        && let Ok(idx) = idx_str.parse::<usize>()
                        && let Some(field) = spec.fields.get(idx)
                    {
                        self.yank_payload(&YankPayload::inline(field.value.clone()), cx);
                    }
                    return;
                }
                ActiveOverlaySpec::Help { .. } => {
                    if self.focused_id == "help:close" {
                        if !from_space {
                            self.dismiss_top_overlay(cx);
                        }
                        return;
                    }
                    if let Some(tab) = self.focused_id.strip_prefix("help:tab:") {
                        let tab = tab.to_owned();
                        if let Some(top) = self.overlays.top_mut()
                            && let ActiveOverlaySpec::Help { active_tab } = &mut top.spec.spec
                        {
                            *active_tab = tab;
                        }
                        cx.notify();
                    }
                    return;
                }
                ActiveOverlaySpec::CustomModal(_) => {
                    if self.focused_id == "custom:close" {
                        if !from_space {
                            self.dismiss_top_overlay(cx);
                        }
                        return;
                    }
                    if let Some(ctrl) = self.focused_control().cloned() {
                        if matches!(ctrl.kind, TargetKind::VimField { .. }) {
                            self.enter_vim_field(None, cx);
                        } else if let (Some(tid), Some(col_key)) =
                            (ctrl.table_id, ctrl.table_col_key)
                        {
                            self.cycle_table_sort(tid, col_key, cx);
                        } else if let Some(msg) = ctrl.on_activate {
                            self.dispatch_app_msg(msg, cx);
                        }
                    }
                    return;
                }
                ActiveOverlaySpec::Picker(_) => return,
            }
        }

        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        // Toolbar chrome controls
        if let Some(slug) = ctrl.id.as_str().strip_prefix("nav:screen:") {
            self.run_shell_command(&format!("screen:{slug}"), cx);
            return;
        }
        match ctrl.id.as_str() {
            "nav:btn:palette" => {
                self.open_command_palette(cx);
                return;
            }
            "nav:btn:theme" => {
                self.run_shell_command("toggle-theme", cx);
                return;
            }
            "nav:btn:help" => {
                self.open_help_overlay(cx);
                return;
            }
            _ => {}
        }
        // Table column header sort toggle
        if let (Some(tid), Some(col_key)) = (ctrl.table_id, ctrl.table_col_key) {
            self.cycle_table_sort(tid, col_key, cx);
            return;
        }
        // VimField: enter VimEdit mode
        if matches!(ctrl.kind, TargetKind::VimField { .. }) {
            self.enter_vim_field(None, cx);
            return;
        }
        // Inline table cell edit when in cell mode on an editable row
        if self.cell_col.is_some() && ctrl.table_inline_edit.is_some() {
            self.enter_inline_cell_edit(cx);
            return;
        }
        if let Some(msg) = ctrl.on_activate {
            self.dispatch_app_msg(msg, cx);
        }
    }

    fn cycle_table_sort(&mut self, table_id: &'static str, col_key: &str, cx: &mut Context<Self>) {
        let next = TableSort::cycle(self.table_sorts.get(table_id), col_key);
        match next {
            Some(ts) => {
                self.status_msg =
                    format!("Sorted {table_id} by {} {}", ts.column, ts.dir.indicator());
                self.table_sorts.insert(table_id, ts);
            }
            None => {
                self.table_sorts.remove(table_id);
                self.status_msg = format!("Cleared sort on {table_id}");
            }
        }
        cx.notify();
    }

    fn content_offsets(handle: &ScrollHandle) -> (f32, f32) {
        (
            (-f32::from(handle.offset().y)).max(0.0),
            f32::from(handle.max_offset().y).abs(),
        )
    }

    fn active_scroll_id(&self) -> Option<String> {
        if let Some(ctrl) = self.focused_control() {
            if let TargetKind::ScrollRegion { scroll_id } = &ctrl.kind {
                return Some(scroll_id.clone());
            }
            if let Some(scroll_id) = ctrl
                .scroll_clip
                .as_deref()
                .and_then(content_scroll_id_from_clip)
            {
                return Some(scroll_id.to_owned());
            }
        }
        let target_pane = if self.overlays.is_empty() {
            self.active_pane
        } else {
            PaneId::Overlay
        };
        self.active_content_scrolls
            .iter()
            .find(|(_, pane)| *pane == target_pane)
            .map(|(id, _)| id.clone())
    }

    fn track_focus_after_content_scroll(
        &mut self,
        clip_id: &str,
        old_off_px: f32,
        new_off_px: f32,
        prefer_top: bool,
    ) {
        let clip_key = content_clip_id(clip_id);
        let Some(ctrl) = self.focused_control() else {
            return;
        };
        if ctrl.scroll_clip.as_deref() != Some(clip_key.as_str()) {
            return;
        }
        let Some(clip_rect) = self.bounds_book.get_clip(&clip_key) else {
            return;
        };
        let shift = new_off_px - old_off_px;
        let is_in_view =
            |y: f32, h: f32| (y + h) > clip_rect.y + 1.0 && y < clip_rect.bottom() - 1.0;
        if let Some(cur_rect) = self.bounds_book.get(&self.focused_id) {
            let proj_y = cur_rect.y - shift;
            if is_in_view(proj_y, cur_rect.h) {
                return;
            }
        }
        let mut best: Option<(f32, String)> = None;
        for c in &self.controls {
            if c.scroll_clip.as_deref() != Some(clip_key.as_str()) {
                continue;
            }
            let Some(r) = self.bounds_book.get(c.id.as_str()) else {
                continue;
            };
            let proj_y = r.y - shift;
            if !is_in_view(proj_y, r.h) {
                continue;
            }
            let score = if prefer_top {
                (proj_y - clip_rect.y).abs()
            } else {
                (clip_rect.bottom() - (proj_y + r.h)).abs()
            };
            if best.as_ref().is_none_or(|(b, _)| score < *b) {
                best = Some((score, c.id.as_str().to_owned()));
            }
        }
        if let Some((_, next_id)) = best {
            self.set_focus_id_no_reveal(next_id);
        }
    }

    pub fn scroll_content_by(&mut self, scroll_id: &str, delta_px: f32, cx: &mut Context<Self>) {
        let Some(handle) = self.content_scrolls.get(scroll_id) else {
            return;
        };
        let (old_off_px, max_off) = Self::content_offsets(handle);
        let new_off_px = (old_off_px + delta_px).clamp(0.0, max_off);
        handle.set_offset(point(handle.offset().x, px(-new_off_px)));
        self.track_focus_after_content_scroll(
            scroll_id,
            old_off_px,
            new_off_px,
            new_off_px >= old_off_px,
        );
        cx.notify();
    }

    fn scroll_content_to(
        &mut self,
        scroll_id: &str,
        target_offset_px: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.content_scrolls.get(scroll_id) else {
            return;
        };
        let (old_off_px, max_off) = Self::content_offsets(handle);
        let clamped_off_px = target_offset_px.clamp(0.0, max_off);
        handle.set_offset(point(handle.offset().x, px(-clamped_off_px)));
        self.track_focus_after_content_scroll(
            scroll_id,
            old_off_px,
            clamped_off_px,
            clamped_off_px <= SCROLL_EDGE_EPS_PX,
        );
        cx.notify();
    }

    fn page_scroll_or_move(
        &mut self,
        scrollable_scroll_id: Option<&str>,
        fraction: f32,
        dir: Dir2D,
        rows: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = scrollable_scroll_id {
            self.scroll_content_page(id, fraction, cx);
        } else {
            self.move_directional(dir, rows, cx);
        }
    }

    fn scroll_content_page(&mut self, clip_id: &str, fraction: f32, cx: &mut Context<Self>) {
        let step = self
            .bounds_book
            .get_clip(&content_clip_id(clip_id))
            .map(|r| (r.h * fraction.abs()).max(80.0))
            .unwrap_or(200.0);
        self.scroll_content_by(clip_id, fraction.signum() * step, cx);
    }

    fn capture_scroll_clip(&self, id: &str, window: &Window, cx: &mut App) -> Option<String> {
        // Handles outlive their panes. Only a clip in the current frame can be a target.
        if !self.active_content_scrolls.iter().any(|(key, _)| key == id) {
            return None;
        }
        let handle = self.content_scrolls.get(id)?.clone();
        let overflows = |h: &ScrollHandle| {
            h.bounds().size.height > px(0.0) && Self::content_offsets(h).1 > SCROLL_EDGE_EPS_PX
        };
        let shown = overflows(&handle);
        // GPUI measures overflow during layout, after render builds the bar.
        // Redraw only when the measurement changes the advertised capability.
        window.defer(cx, move |window, _| {
            if shown != overflows(&handle) {
                window.refresh();
            }
        });
        shown.then(|| id.to_owned())
    }

    fn scroll_region_or_move(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        if !dir.is_horizontal()
            && let Some(TargetKind::ScrollRegion { scroll_id }) =
                self.focused_control().map(|c| c.kind.clone())
            && let Some(handle) = self.content_scrolls.get(&scroll_id)
        {
            let (off_px, max_off) = Self::content_offsets(handle);
            let can_scroll = match dir {
                Dir2D::Down => off_px + SCROLL_EDGE_EPS_PX < max_off,
                Dir2D::Up => off_px > SCROLL_EDGE_EPS_PX,
                _ => false,
            };
            if can_scroll {
                let sign = if dir == Dir2D::Down { 1.0 } else { -1.0 };
                self.scroll_content_by(&scroll_id, sign * 48.0 * (count.max(1) as f32), cx);
                return;
            }
        }
        self.move_directional(dir, count, cx);
    }

    fn try_enter_vim_field_by_id(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.vim_fields.contains_key(id) {
            return false;
        }
        let Some(ctrl) = self.controls.iter().find(|c| c.id.as_str() == id).cloned() else {
            return false;
        };
        self.focused_id = id.to_owned();
        self.active_pane = ctrl.pane;
        self.active_region = ctrl.region;
        self.enter_vim_field(None, cx);
        true
    }

    fn enter_vim_field(&mut self, enter_cmd: Option<&str>, cx: &mut Context<Self>) {
        let Some(ent) = self.vim_fields.get(&self.focused_id).cloned() else {
            return;
        };
        let sub = ent.update(cx, |s, _| {
            s.enter_edit(enter_cmd);
            s.submode()
        });
        self.mode = ModalMode::VimEdit { submode: sub };
        cx.notify();
    }

    fn enter_inline_cell_edit(&mut self, cx: &mut Context<Self>) {
        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        let (Some(tid), Some(row_key), Some((initial_val, _))) =
            (ctrl.table_id, ctrl.table_row_key, ctrl.table_inline_edit)
        else {
            return;
        };
        self.editing_cell = Some((tid, row_key));
        let sub = self.cell_editor.update(cx, |st, _| {
            st.set_value(&initial_val);
            st.enter_edit(None);
            st.submode()
        });
        self.mode = ModalMode::VimEdit { submode: sub };
        self.status_msg = "Editing cell inline (VimEngine · RET commit · Esc exit)".into();
        cx.notify();
    }

    fn finish_inline_cell_edit(&mut self, commit: bool, cx: &mut Context<Self>) {
        let val = self.cell_editor.read(cx).display_value();
        self.cell_editor.update(cx, |s, _| s.exit_edit());
        let editing = self.editing_cell.take();
        if commit
            && let Some((tid, row_key)) = editing
            && let Some(ctrl) = self
                .controls
                .iter()
                .find(|c| {
                    c.table_id == Some(tid) && c.table_row_key.as_deref() == Some(row_key.as_str())
                })
                .cloned()
            && let Some((_, on_commit)) = ctrl.table_inline_edit
        {
            self.dispatch_app_msg(on_commit(val), cx);
        }
    }

    fn toggle_mark_or_control(&mut self, cx: &mut Context<Self>) {
        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        if let (Some(tid), Some(row_key)) = (ctrl.table_id, ctrl.table_row_key) {
            let valid: Vec<String> = self
                .table_row_order
                .get(tid)
                .map(|v| v.iter().map(|(k, _)| k.clone()).collect())
                .unwrap_or_default();
            let sel = self.table_selections.entry(tid).or_default();
            sel.toggle(&row_key, &valid);
            self.status_msg = format!("Selected {} row(s) in {tid}", sel.len());
            cx.notify();
            return;
        }
        if matches!(ctrl.kind, TargetKind::Toggle | TargetKind::Choice) {
            self.activate_focused(true, cx);
        }
    }

    fn yank_focused_or_selection(&mut self, cx: &mut Context<Self>) {
        // 1. Visual range yank (in view order)
        if matches!(self.mode, ModalMode::UiVisual { .. }) {
            let vkeys = self.current_visual_keys();
            if let Some(tid) = self.active_table_id() {
                if let Some(hook) = self.table_yank_hooks.get(tid).cloned()
                    && let Some(composed) = hook(&vkeys)
                {
                    self.yank_payload(&composed, cx);
                } else if let Some(order) = self.table_row_order.get(tid) {
                    let payloads: Vec<YankPayload> = order
                        .iter()
                        .filter(|(k, _)| vkeys.contains(k))
                        .map(|(_, p)| p.clone())
                        .collect();
                    if !payloads.is_empty() {
                        let composed = YankPayload::compose_lines(&payloads);
                        self.yank_payload(&composed, cx);
                    }
                }
            }
            self.mode = self.rest_mode();
            cx.notify();
            return;
        }
        // 2. Cell mode inline yank
        if let Some(col_idx) = self.cell_col
            && let Some(ctrl) = self.focused_control().cloned()
            && let Some(cell_val) = ctrl.table_cell_yanks.get(col_idx)
        {
            self.yank_payload(&YankPayload::inline(cell_val.clone()), cx);
            return;
        }
        // 3. Persistent SelectionSet yank (strictly in sorted + filtered view order!)
        if let Some(ctrl) = self.focused_control()
            && let Some(tid) = ctrl.table_id
            && let Some(sel) = self.table_selections.get(tid)
            && !sel.is_empty()
            && let Some(order) = self.table_row_order.get(tid)
        {
            let keys: Vec<String> = order
                .iter()
                .filter(|(k, _)| sel.contains(k))
                .map(|(k, _)| k.clone())
                .collect();
            if !keys.is_empty() {
                if let Some(hook) = self.table_yank_hooks.get(tid).cloned()
                    && let Some(composed) = hook(&keys)
                {
                    self.yank_payload(&composed, cx);
                    return;
                }
                let payloads: Vec<YankPayload> = order
                    .iter()
                    .filter(|(k, _)| sel.contains(k))
                    .map(|(_, p)| p.clone())
                    .collect();
                let composed = YankPayload::compose_lines(&payloads);
                self.yank_payload(&composed, cx);
                return;
            }
        }
        // 4. Single focused control canonical yank
        if let Some(ctrl) = self.focused_control().cloned()
            && let Some(p) = ctrl.yank.as_payload()
        {
            self.yank_payload(p, cx);
        }
    }

    fn jump_search(
        &mut self,
        query: &str,
        forward: bool,
        from_current: bool,
        cx: &mut Context<Self>,
    ) {
        let needle = query.trim();
        if needle.is_empty() {
            return;
        }
        // Search over ALL logical targets (including off-screen scrolled rows!)
        let matches: Vec<String> = self
            .controls
            .iter()
            .filter(|c| self.overlays.is_empty() || c.pane == PaneId::Overlay)
            .filter(|c| sable_match(&c.search_haystack, needle).is_some())
            .map(|c| c.id.as_str().to_owned())
            .collect();
        if matches.is_empty() {
            self.status_msg = format!("No match for /{needle}");
            return;
        }
        let target = if !from_current {
            if forward {
                matches[0].clone()
            } else {
                matches[matches.len() - 1].clone()
            }
        } else if let Some(pos) = matches.iter().position(|id| id == &self.focused_id) {
            if forward {
                matches[(pos + 1) % matches.len()].clone()
            } else {
                matches[(pos + matches.len() - 1) % matches.len()].clone()
            }
        } else {
            matches[0].clone()
        };
        self.set_focus_id(target.clone(), cx);
        self.status_msg = format!("/{needle} -> {target} ({} matches)", matches.len());
    }

    fn handle_picker_key(&mut self, ks: &Keystroke, cx: &mut Context<Self>) {
        let raw = ks.key.as_str();
        let Some(top) = self.overlays.top_mut() else {
            return;
        };
        let ActiveOverlaySpec::Picker(ref spec) = top.spec.spec else {
            return;
        };
        let filtered = spec.filter(&top.spec.picker_query);
        let len = filtered.len();
        match raw {
            "escape" => {
                self.dismiss_top_overlay(cx);
                return;
            }
            "down" | "tab" if !(raw == "tab" && ks.modifiers.shift) => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + 1) % len;
                }
            }
            "up" | "tab" => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + len - 1) % len;
                }
            }
            "n" | "j" if ks.modifiers.control => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + 1) % len;
                }
            }
            "p" | "k" if ks.modifiers.control => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + len - 1) % len;
                }
            }
            "backspace" => {
                top.spec.picker_query.pop();
                top.spec.picker_selected = 0;
            }
            "enter" | "return" => {
                if let Some((entry, _)) =
                    filtered.get(top.spec.picker_selected.min(len.saturating_sub(1)))
                {
                    let msg = entry.on_pick.clone();
                    self.accept_top_overlay(msg, cx);
                    return;
                }
            }
            _ => {
                if let Some(ch) = Self::printable_char(ks) {
                    top.spec.picker_query.push(ch);
                    top.spec.picker_selected = 0;
                }
            }
        }
        cx.notify();
    }

    fn handle_resize_key(
        &mut self,
        horizontal_slot: Option<SplitSlot>,
        ks: &Keystroke,
        cx: &mut Context<Self>,
    ) {
        let raw = ks.key.as_str();
        let ch = Self::printable_char(ks);
        let visible = self.visible_split_slots();
        match (raw, ch) {
            ("escape" | "enter" | "return", _) | (_, Some('q')) => {
                self.mode = self.rest_mode();
                self.status_msg = "Exited RESIZE mode".into();
            }
            ("tab", _) => {
                let next = SplitLayout::cycle_horizontal(horizontal_slot, &visible);
                self.mode = ModalMode::Resize {
                    horizontal_slot: next,
                };
            }
            (_, Some('=')) => {
                self.splits.reset_all();
                self.status_msg = "Equalized all H/V splits".into();
            }
            ("left", _) | (_, Some('<' | 'h')) => {
                if let Some((slot, px_v)) = self.splits.resize_axis(
                    SplitAxis::Horizontal,
                    -1,
                    self.active_pane,
                    horizontal_slot,
                    &visible,
                ) {
                    self.mode = ModalMode::Resize {
                        horizontal_slot: Some(slot),
                    };
                    self.status_msg = format!("RESIZE {} -> {px_v:.0}px", slot.label());
                }
            }
            ("right", _) | (_, Some('>' | 'l')) => {
                if let Some((slot, px_v)) = self.splits.resize_axis(
                    SplitAxis::Horizontal,
                    1,
                    self.active_pane,
                    horizontal_slot,
                    &visible,
                ) {
                    self.mode = ModalMode::Resize {
                        horizontal_slot: Some(slot),
                    };
                    self.status_msg = format!("RESIZE {} -> {px_v:.0}px", slot.label());
                }
            }
            ("up", _) | (_, Some('k')) => {
                if let Some((slot, px_v)) = self.splits.resize_axis(
                    SplitAxis::Vertical,
                    1,
                    self.active_pane,
                    horizontal_slot,
                    &visible,
                ) {
                    self.status_msg = format!("RESIZE {} -> {px_v:.0}px", slot.label());
                }
            }
            ("down", _) | (_, Some('j')) => {
                if let Some((slot, px_v)) = self.splits.resize_axis(
                    SplitAxis::Vertical,
                    -1,
                    self.active_pane,
                    horizontal_slot,
                    &visible,
                ) {
                    self.status_msg = format!("RESIZE {} -> {px_v:.0}px", slot.label());
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn execute_ex_command(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        let cmd = line.trim();
        if cmd.is_empty() {
            return;
        }
        if let Some(rest) = cmd.strip_prefix("filter") {
            let q = rest.trim();
            if let Some(tid) = self.active_table_id() {
                if q.is_empty() || q == "clear" {
                    self.table_filters.remove(tid);
                    self.status_msg = format!("Cleared :filter on {tid}");
                } else {
                    self.table_filters.insert(tid, q.to_owned());
                    self.status_msg = format!("Filtered {tid} by `{q}`");
                }
            }
            cx.notify();
            return;
        }
        if let Some(name) = cmd.strip_prefix("theme ").map(str::trim)
            && !name.is_empty()
        {
            self.status_msg = if cx.select_theme(name) {
                theme_status(cx)
            } else {
                format!("Unknown theme `{name}`")
            };
            cx.notify();
            return;
        }
        if let Some(rest) = cmd.strip_prefix("sort") {
            let col = rest.trim();
            if let Some(tid) = self.active_table_id() {
                if col.is_empty() || col == "none" {
                    self.table_sorts.remove(tid);
                } else {
                    self.cycle_table_sort(tid, col, cx);
                }
            }
            return;
        }
        // Check app-registered Ex commands first
        for ex in self.app.ex_commands() {
            if let Some(msg) = (ex.on_run)(cmd) {
                self.dispatch_app_msg(msg, cx);
                return;
            }
        }
        match cmd {
            "q" | "quit" => {
                if !self.dismiss_top_overlay(cx) {
                    window.remove_window();
                }
            }
            "resize" => self.enter_resize_mode(cx),
            "equalize" | "reset-splits" => self.run_shell_command("win-equalize", cx),
            "zoom" => self.run_shell_command("win-zoom", cx),
            "bottom" | "split bottom" => self.run_shell_command("win-toggle-bottom", cx),
            "aside" | "split aside" => self.run_shell_command("win-toggle-aside", cx),
            "sidebar" | "split sidebar" => self.run_shell_command("win-toggle-sidebar", cx),
            "theme" => self.run_shell_command("toggle-theme", cx),
            "dark" => {
                cx.set_theme_mode(ThemeMode::Dark);
                self.status_msg = theme_status(cx);
            }
            "light" => {
                cx.set_theme_mode(ThemeMode::Light);
                self.status_msg = theme_status(cx);
            }
            "noh" | "clear" => self.run_shell_command("search-clear", cx),
            "capture" => self.run_shell_command("capture-resume", cx),
            "help" | "?" => self.open_help_overlay(cx),
            other => {
                if let Some(sc) = self.screens.iter().find(|s| s.slug == other) {
                    let sid = sc.id;
                    self.switch_screen(sid, cx);
                } else {
                    self.status_msg = format!("Unknown command :{other}");
                }
            }
        }
    }

    fn handle_leader_key(&mut self, mut path: Vec<String>, key: &str, cx: &mut Context<Self>) {
        if path.is_empty() && key == "m" {
            self.mode = ModalMode::UiNormal {
                count: None,
                pending: Some(PendingUiChord::LocalLeader(Vec::new())),
                drilled_in: false,
            };
            cx.notify();
            return;
        }
        if path.is_empty() && key == "tab" {
            self.mode = self.rest_mode();
            self.switch_screen(self.previous_screen, cx);
            return;
        }
        if path.is_empty()
            && let Ok(num) = key.parse::<usize>()
            && num >= 1
            && num <= self.screens.len()
        {
            self.mode = self.rest_mode();
            let sid = self.screens[num - 1].id;
            self.switch_screen(sid, cx);
            return;
        }
        path.push(key.to_owned());
        let joined = path.join(" ");
        let bindings = universal_leader_bindings();
        if let Some(exact) = bindings
            .iter()
            .find(|b| b.leader.as_deref() == Some(joined.as_str()))
        {
            let id = exact.id.clone();
            if ShellCmd::from_id(&id).is_some_and(|c| c.is_ux_toggle() && !self.show_ux_toggles) {
                self.mode = self.rest_mode();
                self.status_msg = format!("SPC {joined} is undefined");
                cx.notify();
                return;
            }
            self.mode = self.rest_mode();
            self.run_shell_command(&id, cx);
            return;
        }
        let prefix = format!("{joined} ");
        if bindings
            .iter()
            .any(|b| b.leader.as_deref().is_some_and(|l| l.starts_with(&prefix)))
        {
            self.mode = ModalMode::UiNormal {
                count: None,
                pending: Some(PendingUiChord::Leader(path)),
                drilled_in: false,
            };
        } else {
            self.mode = self.rest_mode();
            self.status_msg = format!("SPC {joined} is undefined");
        }
        cx.notify();
    }

    pub fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Consume all keystrokes by default; only Insert-submode printable keys
        // explicitly re-enable propagation so GPUI dispatches them through the
        // paint-phase EntityInputHandler.
        cx.stop_propagation();
        let ks = &event.keystroke;
        let raw = ks.key.as_str();

        // 1. Hint mode (works inside every overlay too!)
        if let ModalMode::Hint(mut sess) = self.mode.clone() {
            match raw {
                "escape" => {
                    self.mode = self.rest_mode();
                    self.status_msg = "Cancelled hints".into();
                }
                "backspace" => {
                    sess.backspace();
                    self.mode = ModalMode::Hint(sess);
                }
                _ => {
                    if let Some(ch) = Self::printable_char(ks) {
                        match sess.step_char(ch.to_ascii_lowercase()) {
                            HintStepOutcome::Resolved { id, action } => {
                                self.mode = ModalMode::Hint(sess);
                                self.execute_hint_action(&id, action, cx);
                            }
                            HintStepOutcome::Narrowed { remaining } => {
                                self.mode = ModalMode::Hint(sess);
                                self.status_msg = format!("{remaining} matching hint(s)");
                            }
                            HintStepOutcome::InvalidKey => {
                                self.mode = ModalMode::Hint(sess);
                            }
                            HintStepOutcome::Cancelled => {
                                self.mode = self.rest_mode();
                            }
                        }
                    }
                }
            }
            cx.notify();
            return;
        }

        // 2. Resize mode
        if let ModalMode::Resize { horizontal_slot } = self.mode {
            self.handle_resize_key(horizontal_slot, ks, cx);
            return;
        }

        // 3. Ex-Command mode (:)
        if let ModalMode::Command {
            mut line,
            mut selected,
        } = self.mode.clone()
        {
            let completions = complete_ex_commands(&line, &self.app_ex_entries(cx));
            match raw {
                "escape" => self.mode = self.rest_mode(),
                "tab" | "down" => {
                    if !completions.is_empty() {
                        let delta: isize = if raw == "tab" && ks.modifiers.shift {
                            -1
                        } else {
                            1
                        };
                        selected = (selected as isize + delta)
                            .rem_euclid(completions.len() as isize)
                            as usize;
                        self.mode = ModalMode::Command { line, selected };
                    }
                }
                "up" => {
                    if !completions.is_empty() {
                        selected = (selected + completions.len() - 1) % completions.len();
                        self.mode = ModalMode::Command { line, selected };
                    }
                }
                "n" if ks.modifiers.control => {
                    if !completions.is_empty() {
                        selected = (selected + 1) % completions.len();
                        self.mode = ModalMode::Command { line, selected };
                    }
                }
                "p" if ks.modifiers.control => {
                    if !completions.is_empty() {
                        selected = (selected + completions.len() - 1) % completions.len();
                        self.mode = ModalMode::Command { line, selected };
                    }
                }
                "enter" | "return" => {
                    let chosen = if line.contains(' ')
                        || completions.iter().any(|c| c.command.trim() == line.trim())
                    {
                        line
                    } else if let Some(hit) = completions.get(selected) {
                        hit.command.clone()
                    } else {
                        line
                    };
                    if chosen.ends_with(' ') {
                        self.mode = ModalMode::Command {
                            line: chosen,
                            selected: 0,
                        };
                    } else {
                        self.mode = self.rest_mode();
                        self.execute_ex_command(&chosen, window, cx);
                    }
                }
                "backspace" => {
                    if line.pop().is_none() {
                        self.mode = self.rest_mode();
                    } else {
                        self.mode = ModalMode::Command { line, selected: 0 };
                    }
                }
                _ => {
                    if let Some(ch) = Self::printable_char(ks) {
                        line.push(ch);
                        self.mode = ModalMode::Command { line, selected: 0 };
                    }
                }
            }
            cx.notify();
            return;
        }

        // 4. Search mode (/ or ?)
        if let ModalMode::Search {
            mut query,
            backward,
        } = self.mode.clone()
        {
            match raw {
                "escape" => {
                    self.mode = self.rest_mode();
                    if let Some(orig) = self.search_origin_focus.take() {
                        self.restore_focus(orig);
                    }
                }
                "enter" | "return" => {
                    self.last_search = query.clone();
                    self.mode = self.rest_mode();
                    self.search_origin_focus = None;
                    self.jump_search(&query, !backward, false, cx);
                }
                "backspace" => {
                    if query.pop().is_none() {
                        self.mode = self.rest_mode();
                    } else {
                        self.mode = ModalMode::Search { query, backward };
                    }
                }
                _ => {
                    if let Some(ch) = Self::printable_char(ks) {
                        query.push(ch);
                        self.mode = ModalMode::Search {
                            query: query.clone(),
                            backward,
                        };
                        self.jump_search(&query, !backward, false, cx);
                    }
                }
            }
            cx.notify();
            return;
        }

        // 5. Embedded VimEdit (SOLE paint-phase IME text path in Insert submode; runs BEFORE
        // overlay isolation so VimField inputs inside CustomModal receive 'q' and all text!)
        if matches!(self.mode, ModalMode::VimEdit { .. }) {
            if let Some(entity) = self.active_vim_entity() {
                let coupling = self.ux.field_coupling;
                let is_inline_cell = self.editing_cell.is_some();
                let outcome = entity.update(cx, |st, _| st.handle_keystroke_with_ime(ks, coupling));
                match outcome {
                    Some(VimKeyOutcome::PropagateForIme) => {
                        cx.propagate();
                        return;
                    }
                    Some(VimKeyOutcome::Handled) => {
                        let sub = entity.read(cx).submode();
                        self.mode = ModalMode::VimEdit { submode: sub };
                    }
                    Some(VimKeyOutcome::ExitToUiNormal) => {
                        if is_inline_cell {
                            self.finish_inline_cell_edit(true, cx);
                        } else if let Some(ctrl) = self.focused_control().cloned()
                            && let Some(on_c) = ctrl.on_vim_commit
                        {
                            let val = entity.read(cx).display_value();
                            self.dispatch_app_msg(on_c(val), cx);
                        }
                        self.mode = self.rest_mode();
                    }
                    Some(VimKeyOutcome::SubmitAndExit(val)) => {
                        if is_inline_cell {
                            self.finish_inline_cell_edit(true, cx);
                        } else if let Some(ctrl) = self.focused_control().cloned()
                            && let Some(on_c) = ctrl.on_vim_commit
                        {
                            self.dispatch_app_msg(on_c(val), cx);
                        }
                        self.mode = self.rest_mode();
                    }
                    Some(VimKeyOutcome::SpillVertical(dir)) => {
                        if is_inline_cell {
                            self.finish_inline_cell_edit(true, cx);
                        } else if let Some(ctrl) = self.focused_control().cloned()
                            && let Some(on_c) = ctrl.on_vim_commit
                        {
                            let val = entity.read(cx).display_value();
                            self.dispatch_app_msg(on_c(val), cx);
                        }
                        self.mode = self.rest_mode();
                        self.move_directional(dir, 1, cx);
                    }
                    None => {}
                }
                cx.notify();
                return;
            }
            self.mode = self.rest_mode();
        }

        // 6. Active modal overlay isolation (single LayerStack!)
        if let Some(top) = self.overlays.top() {
            match &top.spec.spec {
                ActiveOverlaySpec::Picker(_) => {
                    self.handle_picker_key(ks, cx);
                    return;
                }
                ActiveOverlaySpec::Confirm(_)
                | ActiveOverlaySpec::Drawer(_)
                | ActiveOverlaySpec::CustomModal(_)
                | ActiveOverlaySpec::Help { .. } => {
                    let ch = Self::printable_char(ks);
                    match (raw, ch) {
                        ("escape", _) | (_, Some('q')) => {
                            self.dismiss_top_overlay(cx);
                        }
                        ("enter" | "return", _) => self.activate_focused(false, cx),
                        ("space", _) | (_, Some(' ')) => {
                            // Space activates ONLY Toggle/Choice options, NEVER destructive Confirm!
                            if let Some(ctrl) = self.focused_control()
                                && matches!(ctrl.kind, TargetKind::Toggle | TargetKind::Choice)
                            {
                                self.activate_focused(true, cx);
                            }
                        }
                        (_, Some(c @ ('i' | 'a' | 'A')))
                            if self.focused_control().is_some_and(|ctrl| {
                                matches!(ctrl.kind, TargetKind::VimField { .. })
                            }) =>
                        {
                            let s = c.to_string();
                            self.enter_vim_field(Some(&s), cx);
                        }
                        ("tab", _) => {
                            let dir = if ks.modifiers.shift {
                                Dir2D::Up
                            } else {
                                Dir2D::Down
                            };
                            self.move_directional(dir, 1, cx);
                        }
                        ("left", _) | (_, Some('h')) => self.move_directional(Dir2D::Left, 1, cx),
                        ("down", _) | (_, Some('j')) => self.move_directional(Dir2D::Down, 1, cx),
                        ("up", _) | (_, Some('k')) => self.move_directional(Dir2D::Up, 1, cx),
                        ("right", _) | (_, Some('l')) => self.move_directional(Dir2D::Right, 1, cx),
                        (_, Some('/')) => {
                            self.search_origin_focus = Some(self.snapshot_focus());
                            self.mode = ModalMode::Search {
                                query: String::new(),
                                backward: false,
                            };
                        }
                        (_, Some('n')) => {
                            let q = self.last_search.clone();
                            if !q.is_empty() {
                                self.jump_search(&q, true, true, cx);
                            }
                        }
                        (_, Some('N')) => {
                            let q = self.last_search.clone();
                            if !q.is_empty() {
                                self.jump_search(&q, false, true, cx);
                            }
                        }
                        (_, Some('f')) => {
                            let act = self.ux.hint_semantics.primary_action(false);
                            self.start_hints(act, cx);
                        }
                        (_, Some('F')) => {
                            let act = self.ux.hint_semantics.primary_action(true);
                            self.start_hints(act, cx);
                        }
                        (_, Some('y' | 'Y')) => self.yank_focused_or_selection(cx),
                        _ => {}
                    }
                    cx.notify();
                    return;
                }
            }
        }

        // 6b. Capture mode (declared by app; runs after overlays, before universal grammar)
        if matches!(self.mode, ModalMode::Capture) {
            if let Some(spec) = self.app.capture(self.screen) {
                if raw == "escape" {
                    self.capture_suspended = true;
                    self.mode = ModalMode::quiescent();
                    self.status_msg.clear();
                    cx.notify();
                    return;
                }
                let ch = Self::printable_char(ks);
                if let Some(id) = spec.scroll_target_id()
                    && self.capture_scroll_target.as_deref() == Some(id)
                {
                    match (raw, ks.modifiers.control, ch) {
                        ("d", true, _) => return self.scroll_content_page(id, 0.5, cx),
                        ("u", true, _) => return self.scroll_content_page(id, -0.5, cx),
                        (_, _, Some('J')) => return self.scroll_content_by(id, 64.0, cx),
                        (_, _, Some('K')) => return self.scroll_content_by(id, -64.0, cx),
                        _ => {}
                    }
                }
                let cap_key = match (raw, ch) {
                    ("enter" | "return", _) => Some(CaptureKey::Enter),
                    ("backspace", _) => Some(CaptureKey::Backspace),
                    _ if !ks.modifiers.control && !ks.modifiers.alt && !ks.modifiers.platform => {
                        ch.map(CaptureKey::Char)
                    }
                    _ => None,
                };
                if let Some(ck) = cap_key
                    && let Some(binding) = spec.lookup(ck)
                {
                    let msg = binding.msg.clone();
                    self.dispatch_app_msg(msg, cx);
                }
                return;
            }
            self.mode = ModalMode::quiescent();
        }

        // 7. Visual mode on tables
        if let ModalMode::UiVisual { anchor } = self.mode {
            let ch = Self::printable_char(ks);
            match (raw, ch) {
                ("escape", _) | (_, Some('v' | 'V')) => {
                    self.mode = self.rest_mode();
                }
                ("enter" | "return", _) => {
                    let vkeys = self.current_visual_keys();
                    if let Some(tid) = self.active_table_id() {
                        let valid: Vec<String> = self
                            .table_row_order
                            .get(tid)
                            .map(|v| v.iter().map(|(k, _)| k.clone()).collect())
                            .unwrap_or_default();
                        let sel = self.table_selections.entry(tid).or_default();
                        for k in &vkeys {
                            if !sel.contains(k) {
                                sel.toggle(k, &valid);
                            }
                        }
                        self.status_msg = format!("Kept {} row(s) selected", sel.len());
                    }
                    self.mode = self.rest_mode();
                }
                ("down", _) | (_, Some('j')) => {
                    self.move_directional(Dir2D::Down, 1, cx);
                    let n = self.current_visual_keys().len();
                    self.status_msg =
                        format!("VISUAL · {n} row(s) — RET keep · y yank · d archive · Esc cancel");
                }
                ("up", _) | (_, Some('k')) => {
                    self.move_directional(Dir2D::Up, 1, cx);
                    let n = self.current_visual_keys().len();
                    self.status_msg =
                        format!("VISUAL · {n} row(s) — RET keep · y yank · d archive · Esc cancel");
                }
                ("d", _) if ks.modifiers.control => {
                    self.move_directional(Dir2D::Down, 6, cx);
                    let n = self.current_visual_keys().len();
                    self.status_msg =
                        format!("VISUAL · {n} row(s) — RET keep · y yank · d archive · Esc cancel");
                }
                ("u", _) if ks.modifiers.control => {
                    self.move_directional(Dir2D::Up, 6, cx);
                    let n = self.current_visual_keys().len();
                    self.status_msg =
                        format!("VISUAL · {n} row(s) — RET keep · y yank · d archive · Esc cancel");
                }
                (_, Some('G')) => {
                    if let Some(tid) = self.active_table_id()
                        && let Some(last) = self
                            .controls
                            .iter()
                            .rfind(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                    {
                        self.set_focus_id(last.id.as_str().to_owned(), cx);
                    }
                    let n = self.current_visual_keys().len();
                    self.status_msg =
                        format!("VISUAL · {n} row(s) — RET keep · y yank · d archive · Esc cancel");
                }
                (_, Some('y')) => self.yank_focused_or_selection(cx),
                (_, Some('d')) => {
                    let vkeys = self.current_visual_keys();
                    if let Some(tid) = self.active_table_id()
                        && !vkeys.is_empty()
                        && let Some(msg) = self.app.on_delete_selected(tid, &vkeys)
                    {
                        self.dispatch_app_msg(msg, cx);
                    }
                    self.mode = self.rest_mode();
                }
                _ => {
                    self.mode = ModalMode::UiVisual { anchor };
                }
            }
            cx.notify();
            return;
        }

        // 8. UiNormal + pending chords (SPC, ,, ;, z, g, y, d)
        let (count, pending) = match self.mode.clone() {
            ModalMode::UiNormal { count, pending, .. } => (count, pending),
            _ => (None, None),
        };
        let ch = Self::printable_char(ks);

        if let Some(chord) = pending {
            match chord {
                PendingUiChord::Leader(path) => {
                    if raw == "escape" {
                        self.mode = self.rest_mode();
                    } else {
                        let tok = if raw == "space" {
                            "space".to_owned()
                        } else if raw == "tab" {
                            "tab".to_owned()
                        } else if let Some(c) = ch {
                            c.to_string()
                        } else {
                            raw.to_owned()
                        };
                        self.handle_leader_key(path, &tok, cx);
                    }
                }
                PendingUiChord::LocalLeader(_) => {
                    self.mode = self.rest_mode();
                    if let Some(c) = ch {
                        match c {
                            '?' => self.open_help_overlay(cx),
                            'q' => {}
                            ' ' => {
                                self.mode = ModalMode::UiNormal {
                                    count: None,
                                    pending: Some(PendingUiChord::Leader(Vec::new())),
                                    drilled_in: false,
                                };
                            }
                            ':' => {
                                self.mode = ModalMode::Command {
                                    line: String::new(),
                                    selected: 0,
                                }
                            }
                            '/' => {
                                self.search_origin_focus = Some(self.snapshot_focus());
                                self.mode = ModalMode::Search {
                                    query: String::new(),
                                    backward: false,
                                };
                            }
                            other => {
                                let km = self.app.local_keymap(self.screen);
                                if let Some(b) = km.lookup(other) {
                                    self.dispatch_app_msg(b.msg.clone(), cx);
                                } else {
                                    self.status_msg = format!(", {other} is undefined");
                                }
                            }
                        }
                    }
                }
                PendingUiChord::HintVerb => {
                    self.mode = self.rest_mode();
                    match ch {
                        Some('y') => self.start_hints(HintAction::Yank, cx),
                        Some('x') => self.start_hints(HintAction::ToggleMark, cx),
                        Some('d') => self.start_hints(HintAction::Delete, cx),
                        Some('i') => self.start_hints(HintAction::Inspect, cx),
                        Some('r') => self.start_hints(HintAction::RapidActivate, cx),
                        _ => {}
                    }
                }
                PendingUiChord::GotoG => {
                    self.mode = self.rest_mode();
                    match ch {
                        Some('g') => {
                            let on_table = self
                                .focused_control()
                                .is_some_and(|c| c.table_row_key.is_some());
                            if on_table
                                && let Some(tid) = self.active_table_id()
                                && let Some(first) = self
                                    .controls
                                    .iter()
                                    .find(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                            {
                                self.set_focus_id(first.id.as_str().to_owned(), cx);
                            } else if let Some(id) = self.active_scroll_id() {
                                self.scroll_content_to(&id, 0.0, cx);
                            } else if let Some(tid) = self.active_table_id()
                                && let Some(first) = self
                                    .controls
                                    .iter()
                                    .find(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                            {
                                self.set_focus_id(first.id.as_str().to_owned(), cx);
                            }
                        }
                        Some('t') => self.run_shell_command("view-next", cx),
                        Some('T') => self.run_shell_command("view-prev", cx),
                        _ => {}
                    }
                }
                PendingUiChord::ScrollOrFoldZ => {
                    self.mode = self.rest_mode();
                    let align = match ch {
                        Some('z') => Some(ScrollAlign::Center),
                        Some('t') => Some(ScrollAlign::Top),
                        Some('b') => Some(ScrollAlign::Bottom),
                        _ => None,
                    };
                    if let Some(al) = align
                        && let Some(ctrl) = self.focused_control()
                        && let (Some(tid), Some(clip_id)) =
                            (ctrl.table_id, ctrl.scroll_clip.as_deref())
                        && let (Some(handle), Some(rect), Some(clip)) = (
                            self.table_scrolls.get(tid),
                            self.bounds_book.get(ctrl.id.as_str()),
                            self.bounds_book.get_clip(clip_id),
                        )
                    {
                        let next_y = compute_align_offset_y(
                            al,
                            rect.y,
                            rect.h,
                            clip.y,
                            clip.h,
                            f32::from(handle.offset().y),
                            f32::from(handle.max_offset().y).abs(),
                        );
                        handle.set_offset(point(handle.offset().x, px(next_y)));
                    } else if matches!(ch, Some('a' | 'o' | 'c')) {
                        self.activate_focused(false, cx);
                    }
                }
                PendingUiChord::Yank => {
                    self.mode = self.rest_mode();
                    if ch == Some('y') {
                        self.yank_focused_or_selection(cx);
                    }
                }
                PendingUiChord::Delete => {
                    self.mode = self.rest_mode();
                    if ch == Some('d')
                        && let Some(ctrl) = self.focused_control().cloned()
                    {
                        if let Some(del) = ctrl.on_row_delete {
                            self.dispatch_app_msg(del, cx);
                        } else if let Some(tid) = ctrl.table_id {
                            let keys: Vec<String> = self
                                .table_selections
                                .get(tid)
                                .map(|s| s.sorted_ids())
                                .filter(|v| !v.is_empty())
                                .or_else(|| ctrl.table_row_key.map(|k| vec![k]))
                                .unwrap_or_default();
                            if !keys.is_empty()
                                && let Some(msg) = self.app.on_delete_selected(tid, &keys)
                            {
                                if let Some(sel) = self.table_selections.get_mut(tid) {
                                    sel.clear();
                                }
                                self.dispatch_app_msg(msg, cx);
                            }
                        } else if let Some(msg) = self.app.on_delete_control(ctrl.id.as_str()) {
                            self.dispatch_app_msg(msg, cx);
                        }
                    }
                }
                _ => self.mode = self.rest_mode(),
            }
            cx.notify();
            return;
        }

        // Top-level UiNormal bindings
        if ks.modifiers.control {
            let on_table = self
                .focused_control()
                .is_some_and(|c| c.table_row_key.is_some());
            let scrollable_id = (!on_table)
                .then(|| self.active_scroll_id())
                .flatten()
                .filter(|id| {
                    self.content_scrolls
                        .get(id)
                        .is_some_and(|h| Self::content_offsets(h).1 > SCROLL_EDGE_EPS_PX)
                });
            match raw {
                "h" => self.move_pane(Some(Dir2D::Left), cx),
                "j" => self.move_pane(Some(Dir2D::Down), cx),
                "k" => self.move_pane(Some(Dir2D::Up), cx),
                "l" => self.move_pane(Some(Dir2D::Right), cx),
                "d" => self.page_scroll_or_move(scrollable_id.as_deref(), 0.5, Dir2D::Down, 6, cx),
                "u" => self.page_scroll_or_move(scrollable_id.as_deref(), -0.5, Dir2D::Up, 6, cx),
                "f" => self.page_scroll_or_move(scrollable_id.as_deref(), 0.9, Dir2D::Down, 12, cx),
                "b" => self.page_scroll_or_move(scrollable_id.as_deref(), -0.9, Dir2D::Up, 12, cx),
                "p" => self.open_command_palette(cx),
                _ => {}
            }
            cx.notify();
            return;
        }

        match (raw, ch) {
            ("f1", _) => self.run_shell_command("ux-field", cx),
            ("f2", _) => self.run_shell_command("ux-nav", cx),
            ("f3", _) => self.run_shell_command("ux-hint", cx),
            ("escape", _) => {
                if self.cell_col.is_some() {
                    self.cell_col = None;
                } else {
                    for sel in self.table_selections.values_mut() {
                        sel.clear();
                    }
                }
                self.mode = self.rest_mode();
            }
            ("space", _) | (_, Some(' ')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::Leader(Vec::new())),
                    drilled_in: false,
                };
            }
            (_, Some(',')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::LocalLeader(Vec::new())),
                    drilled_in: false,
                };
            }
            (_, Some(';')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::HintVerb),
                    drilled_in: false,
                };
            }
            (_, Some('g')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::GotoG),
                    drilled_in: false,
                };
            }
            (_, Some('z')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::ScrollOrFoldZ),
                    drilled_in: false,
                };
            }
            (_, Some('y')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::Yank),
                    drilled_in: false,
                };
            }
            (_, Some('d')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::Delete),
                    drilled_in: false,
                };
            }
            (_, Some('G')) => {
                let on_table = self
                    .focused_control()
                    .is_some_and(|c| c.table_row_key.is_some());
                if on_table
                    && let Some(tid) = self.active_table_id()
                    && let Some(last) = self
                        .controls
                        .iter()
                        .rfind(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                {
                    self.set_focus_id(last.id.as_str().to_owned(), cx);
                } else if let Some(id) = self.active_scroll_id() {
                    self.scroll_content_to(&id, f32::MAX, cx);
                } else if let Some(tid) = self.active_table_id()
                    && let Some(last) = self
                        .controls
                        .iter()
                        .rfind(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                {
                    self.set_focus_id(last.id.as_str().to_owned(), cx);
                }
            }
            (_, Some(d @ '1'..='9')) => {
                let digit = (d as u8 - b'0') as usize;
                let next_count = count
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(digit)
                    .min(99);
                self.mode = ModalMode::UiNormal {
                    count: Some(next_count),
                    pending: None,
                    drilled_in: false,
                };
            }
            ("left", _) | (_, Some('h')) => {
                self.mode = self.rest_mode();
                self.move_directional(Dir2D::Left, count.unwrap_or(1), cx);
            }
            ("down", _) | (_, Some('j')) => {
                self.mode = self.rest_mode();
                self.scroll_region_or_move(Dir2D::Down, count.unwrap_or(1), cx);
            }
            ("up", _) | (_, Some('k')) => {
                self.mode = self.rest_mode();
                self.scroll_region_or_move(Dir2D::Up, count.unwrap_or(1), cx);
            }
            ("right", _) | (_, Some('l')) => {
                self.mode = self.rest_mode();
                self.move_directional(Dir2D::Right, count.unwrap_or(1), cx);
            }
            (_, Some('J')) => {
                if let Some(ctrl) = self.focused_control().cloned()
                    && let Some((_, down_msg)) = ctrl.on_row_move
                {
                    self.dispatch_app_msg(down_msg, cx);
                } else if let Some(id) = self.active_scroll_id() {
                    self.scroll_content_by(&id, 64.0, cx);
                }
            }
            (_, Some('K')) => {
                if let Some(ctrl) = self.focused_control().cloned() {
                    if let Some((up_msg, _)) = ctrl.on_row_move {
                        self.dispatch_app_msg(up_msg, cx);
                    } else if matches!(ctrl.kind, TargetKind::CollectionRow { .. })
                        && let Some(act) = ctrl.on_activate
                    {
                        self.dispatch_app_msg(act, cx);
                    } else if let Some(id) = self.active_scroll_id() {
                        self.scroll_content_by(&id, -64.0, cx);
                    }
                } else if let Some(id) = self.active_scroll_id() {
                    self.scroll_content_by(&id, -64.0, cx);
                }
            }
            (_, Some('u')) => {
                if let Some(msg) = self.app.on_undo() {
                    self.dispatch_app_msg(msg, cx);
                }
            }
            ("enter" | "return", _) => self.activate_focused(false, cx),
            (_, Some('f')) => {
                let act = self.ux.hint_semantics.primary_action(false);
                self.start_hints(act, cx);
            }
            (_, Some('F')) => {
                let act = self.ux.hint_semantics.primary_action(true);
                self.start_hints(act, cx);
            }
            (_, Some('x')) => self.toggle_mark_or_control(cx),
            (_, Some('V' | 'v')) => {
                if let Some(ctrl) = self.focused_control()
                    && let TargetKind::CollectionRow { index } = ctrl.kind
                {
                    self.mode = ModalMode::UiVisual { anchor: index };
                    self.status_msg = "VISUAL · 1 row(s) — j/k/G extend · RET keep · y yank · d archive · Esc cancel".into();
                }
            }
            (_, Some('c')) => {
                if let Some(ctrl) = self.focused_control()
                    && ctrl.table_row_key.is_some()
                {
                    self.cell_col = if self.cell_col.is_some() {
                        None
                    } else {
                        Some(0)
                    };
                }
            }
            (_, Some(c @ ('e' | 'i' | 'a' | 'A' | 'I' | 'o' | 'O'))) => {
                if let Some(ctrl) = self.focused_control() {
                    if matches!(ctrl.kind, TargetKind::VimField { .. }) {
                        let cmd = match c {
                            'e' => None,
                            'i' => Some("i"),
                            'a' => Some("a"),
                            'A' => Some("A"),
                            'I' => Some("I"),
                            'o' => Some("o"),
                            'O' => Some("O"),
                            _ => None,
                        };
                        self.enter_vim_field(cmd, cx);
                    } else if matches!(c, 'e' | 'i')
                        && self.cell_col.is_some()
                        && ctrl.table_inline_edit.is_some()
                    {
                        self.enter_inline_cell_edit(cx);
                    }
                }
            }
            (_, Some('s')) => {
                if let Some(col_idx) = self.cell_col
                    && let Some(tid) = self.active_table_id()
                {
                    let col_key = self
                        .controls
                        .iter()
                        .filter(|c| c.table_id == Some(tid) && c.table_col_key.is_some())
                        .nth(col_idx)
                        .and_then(|c| c.table_col_key);
                    if let Some(ck) = col_key {
                        self.cycle_table_sort(tid, ck, cx);
                    }
                }
            }
            (_, Some('/')) => {
                self.search_origin_focus = Some(self.snapshot_focus());
                self.mode = ModalMode::Search {
                    query: String::new(),
                    backward: false,
                };
            }
            (_, Some('?')) => self.open_help_overlay(cx),
            (_, Some(':')) => {
                self.mode = ModalMode::Command {
                    line: String::new(),
                    selected: 0,
                };
            }
            (_, Some('n')) => {
                let q = self.last_search.clone();
                self.jump_search(&q, true, true, cx);
            }
            (_, Some('N')) => {
                let q = self.last_search.clone();
                self.jump_search(&q, false, true, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Checks focus, overlay, split, bounds, and frame-error invariants across every layer.
    pub fn check_invariants(&self, window: Option<&Window>, _cx: &App) -> Result<(), Vec<String>> {
        let mut errs = self.runtime_invariant_errors.clone();

        // 1. Focus exists in active layer controls
        if !self.controls.is_empty()
            && !self
                .controls
                .iter()
                .any(|c| c.id.as_str() == self.focused_id)
        {
            errs.push(format!(
                "[FOCUS-MISSING] focused_id `{}` missing from registered controls",
                self.focused_id
            ));
        }
        // 2. Unique OverlayId stack
        let mut ov_ids = HashSet::new();
        for o in self.overlays.frames() {
            if !ov_ids.insert(o.id.clone()) {
                errs.push(format!(
                    "[OVERLAY-DUP] duplicate overlay `{}`",
                    o.id.as_str()
                ));
            }
        }
        // 3. Unified SplitLayout bounds & Resize/Overlay disjointness
        if !self.splits.invariants_ok() {
            errs.push(format!(
                "[SPLIT-BOUNDS] SplitLayout out of bounds: {:?}",
                self.splits
            ));
        }
        if matches!(self.mode, ModalMode::Resize { .. }) && !self.overlays.is_empty() {
            errs.push("[RESIZE-OVERLAY] ModalMode::Resize active while overlay is open".into());
        }
        // 4. Every target on the active layer has current-epoch bounds and the shell holds focus.
        if let Some(win) = window {
            if !self.focus_handle.is_focused(win) {
                errs.push("[FOCUS-HANDLE-LOST] ModalShell lost GPUI FocusHandle ownership".into());
            }
            let missing = self.missing_current_epoch_bounds();
            if !missing.is_empty() {
                errs.push(format!(
                    "[GHOST-TARGET] ghost targets without current-epoch BoundsBook rect: {missing:?}"
                ));
            }
            if !self.focused_id.is_empty()
                && let Some(ctrl) = self.focused_control()
                && let Some(clip_id) = ctrl.scroll_clip.as_deref()
                && !self.bounds_book.is_visible(&self.focused_id)
            {
                let any_visible_in_clip = ctrl.table_id.is_some()
                    || self.controls.iter().any(|c| {
                        c.scroll_clip.as_deref() == Some(clip_id)
                            && self.bounds_book.is_visible(c.id.as_str())
                    });
                if any_visible_in_clip {
                    errs.push(format!(
                        "[FOCUS-CLIPPED] focused target `{}` is clipped outside its scroll viewport",
                        self.focused_id
                    ));
                }
            }
            let overlay_active = !self.overlays.is_empty();
            for (clip_id, pane) in &self.active_content_scrolls {
                let pane = *pane;
                if overlay_active != (pane == PaneId::Overlay) {
                    continue;
                }
                let container = self
                    .bounds_book
                    .get(pane.region_target_id())
                    .unwrap_or_else(|| self.bounds_book.viewport());
                if container.h <= 0.0 {
                    continue;
                }
                match self.bounds_book.get_clip(&content_clip_id(clip_id)) {
                    None => errs.push(format!(
                        "[SCROLL-UNBOUNDED] content scroll clip `{clip_id}` has no rendered bounds — mount the returned SableElement inside SableElement::padded_fill and SableElement::fill_stack"
                    )),
                    Some(clip)
                        if clip.h > container.h + 2.0
                            || clip.bottom() > container.bottom() + 2.0 =>
                    {
                        errs.push(format!(
                            "[SCROLL-UNBOUNDED] content scroll clip `{clip_id}` overflows its pane ({:.0}px > {:.0}px) — wrap pane ancestors in SableElement::padded_fill and SableElement::fill_stack",
                            clip.h, container.h
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
        // 5. Zero FrameErrors
        for fe in &self.frame_errors {
            errs.push(fe.to_string());
        }

        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    fn missing_current_epoch_bounds(&self) -> Vec<String> {
        let mut missing = Vec::new();
        if !self.focused_id.is_empty() {
            let ok = self
                .bounds_book
                .get_current_epoch(&self.focused_id)
                .is_some_and(|r| r.w > 0.0 && r.h > 0.0);
            if !ok {
                missing.push(self.focused_id.clone());
            }
        }
        // Full-layer check on EVERY layer (base AND overlay): all non-clipped controls + non-virtualized rows!
        let active_layer_only = !self.overlays.is_empty();
        for ctrl in &self.controls {
            if active_layer_only && ctrl.pane != PaneId::Overlay {
                continue;
            }
            if !active_layer_only && ctrl.pane == PaneId::Overlay {
                continue;
            }
            let ok = self
                .bounds_book
                .get_current_epoch(ctrl.id.as_str())
                .is_some_and(|r| r.w > 0.0 && r.h > 0.0);
            if !ok && !missing.contains(&ctrl.id.as_str().to_owned()) {
                missing.push(ctrl.id.as_str().to_owned());
            }
        }
        missing
    }

    fn compute_content_scroll_status(&self) -> BTreeMap<String, ContentScrollInfo> {
        let mut out = BTreeMap::new();
        for (id, _) in &self.active_content_scrolls {
            if let Some(sh) = self.content_scrolls.get(id) {
                let (offset_px, max_offset_px) = Self::content_offsets(sh);
                out.insert(
                    id.clone(),
                    ContentScrollInfo {
                        offset_px,
                        max_offset_px,
                    },
                );
            }
        }
        out
    }

    fn compute_table_scroll_status(&self) -> BTreeMap<String, TableScrollInfo> {
        let mut out = BTreeMap::new();
        for (&tid, rows) in &self.table_row_order {
            let total_rows = rows.len();
            let mut first_vis: Option<usize> = None;
            let mut last_vis: Option<usize> = None;
            let mut visible_rows = 0usize;
            for (i, (key, _)) in rows.iter().enumerate() {
                let row_id = format!("{tid}:row:{key}");
                if self.bounds_book.is_visible(&row_id) {
                    visible_rows += 1;
                    if first_vis.is_none() {
                        first_vis = Some(i);
                    }
                    last_vis = Some(i);
                }
            }
            let remaining_above = first_vis.unwrap_or(0);
            let remaining_below = match last_vis {
                Some(last) => total_rows.saturating_sub(last + 1),
                None => 0,
            };
            out.insert(
                tid.to_owned(),
                TableScrollInfo {
                    total_rows,
                    visible_rows,
                    remaining_above,
                    remaining_below,
                },
            );
        }
        out
    }

    pub fn observe(&self, window: Option<&Window>, cx: &App) -> ShellObservation {
        let inv = self.check_invariants(window, cx);
        let (invariants_ok, invariant_errors) = match inv {
            Ok(()) => (true, Vec::new()),
            Err(e) => (false, e),
        };
        let mode_kind = match &self.mode {
            ModalMode::UiNormal { .. } => "UiNormal",
            ModalMode::UiVisual { .. } => "UiVisual",
            ModalMode::Hint(_) => "Hint",
            ModalMode::Search { .. } => "Search",
            ModalMode::Command { .. } => "Command",
            ModalMode::Resize { .. } => "Resize",
            ModalMode::VimEdit { .. } => "VimEdit",
            ModalMode::Capture => "Capture",
        }
        .to_owned();
        let active_hints: HashMap<String, String> = self
            .mode
            .hint_session()
            .map(|s| {
                s.items
                    .iter()
                    .map(|h| (h.id.clone(), h.label.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let active_layer_only = !self.overlays.is_empty();
        let active_ids: Vec<String> = self
            .controls
            .iter()
            .filter(|c| {
                if active_layer_only {
                    c.pane == PaneId::Overlay
                } else {
                    c.pane != PaneId::Overlay
                }
            })
            .map(|c| c.id.as_str().to_owned())
            .collect();
        let visible_targets: Vec<String> = self
            .bounds_book
            .visible_pairs(&active_ids)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let visible_target_count = visible_targets.len();
        let selection_counts: BTreeMap<String, usize> = self
            .table_selections
            .iter()
            .map(|(&k, v)| (k.to_owned(), v.len()))
            .collect();
        let non_yankable_actions: Vec<String> = self
            .controls
            .iter()
            .filter(|c| c.yank.is_action_no_yank())
            .map(|c| c.id.as_str().to_owned())
            .collect();
        let mode_badge = if let ModalMode::Hint(s) = &self.mode {
            s.action.badge_label().to_owned()
        } else if let Some(ov) = self.overlays.top() {
            format!("OVERLAY·{}", ov.spec.spec.label().to_uppercase())
        } else if self.editing_cell.is_some() {
            match self.mode {
                ModalMode::VimEdit {
                    submode: EmbeddedVimSubmode::Insert,
                } => "CELL·INSERT".into(),
                _ => "CELL·VIM".into(),
            }
        } else {
            self.mode.badge_text().to_owned()
        };

        ShellObservation {
            screen_id: self.screen.to_string(),
            mode_kind,
            mode_badge,
            active_pane: self.active_pane,
            focused_id: self.focused_id.clone(),
            editing_cell_row: self.editing_cell.as_ref().map(|(_, rk)| rk.clone()),
            focused_bounds: self.bounds_book.get_current_epoch(&self.focused_id),
            gpui_shell_focused: window.is_none_or(|w| self.focus_handle.is_focused(w)),
            bounds_missing_targets: if window.is_some() {
                self.missing_current_epoch_bounds()
            } else {
                Vec::new()
            },
            frame_errors: self.frame_errors.iter().map(ToString::to_string).collect(),
            overlay_stack: self
                .overlays
                .frames()
                .iter()
                .map(|o| o.id.as_str().to_owned())
                .collect(),
            visual_range: self.last_rendered_visual_ids.clone(),
            selection_counts,
            table_scroll_status: self.compute_table_scroll_status(),
            content_scroll: self.compute_content_scroll_status(),
            non_yankable_actions,
            splits: self.splits.clone(),
            sidebar_visible: !self.zoom_main
                && self.current_screen_spec().has_sidebar
                && self.show_sidebar,
            aside_visible: !self.zoom_main && self.show_aside,
            bottom_split_visible: !self.zoom_main && self.is_bottom_visible(),
            theme: cx.theme().name.to_string(),
            active_hints_count: active_hints.len(),
            active_hints,
            visible_targets,
            visible_target_count,
            total_target_count: self.controls.len(),
            subscriptions: {
                let mut keys: Vec<String> = self.subscriptions.keys().cloned().collect();
                keys.sort();
                keys
            },
            capture: if matches!(self.mode, ModalMode::Capture) {
                self.app
                    .capture(self.screen)
                    .map(|spec| CaptureObservation {
                        id: spec.id().to_owned(),
                        legend: spec.legend(),
                        scroll_target: self.capture_scroll_target.clone(),
                    })
            } else {
                None
            },
            capture_suspended: self.capture_suspended,
            status_msg: self.displayed_status().to_owned(),
            invariants_ok,
            invariant_errors,
            app: self.app.observe(),
        }
    }

    fn normal_hints_available(&self) -> bool {
        self.overlays.is_empty() && self.mode.is_quiescent()
    }

    fn displayed_status(&self) -> &str {
        if self.status_msg.is_empty() && self.normal_hints_available() {
            "sable ready · h/j/k/l · f hints · V+RET select · SPC w r resize · SPC SPC palette"
        } else {
            &self.status_msg
        }
    }

    fn render_capture_bar(&self, spec: &CaptureSpec<A::Msg>, cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        let mut items = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(12.0));
        for (k, lbl) in spec.legend() {
            items = items.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .child(SableKbd::new(k))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.fg)
                            .whitespace_nowrap()
                            .child(lbl),
                    ),
            );
        }
        let scroll_hint = if self.capture_scroll_target.is_some() {
            "J/K · C-d/u scroll · Esc normal"
        } else {
            "Esc normal"
        };
        div()
            .w_full()
            .flex_shrink_0()
            .px(px(12.0))
            .py(px(6.0))
            .bg(colors.surface)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(items)
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(colors.fg_muted)
                    .whitespace_nowrap()
                    .child(scroll_hint),
            )
            .into_any_element()
    }

    fn render_split_divider(&self, axis: SplitAxis, slot: SplitSlot, cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        let resizing = match self.mode {
            ModalMode::Resize { horizontal_slot } => match axis {
                SplitAxis::Horizontal => horizontal_slot == Some(slot),
                SplitAxis::Vertical => slot == SplitSlot::Bottom,
            },
            _ => false,
        };
        let bg = if resizing {
            colors.accent
        } else {
            colors.border.alpha(0.35)
        };
        match axis {
            SplitAxis::Horizontal => div()
                .w(px(if resizing { 3.0 } else { 1.0 }))
                .h_full()
                .flex_shrink_0()
                .bg(bg)
                .into_any_element(),
            SplitAxis::Vertical => div()
                .h(px(if resizing { 3.0 } else { 1.0 }))
                .w_full()
                .flex_shrink_0()
                .bg(bg)
                .into_any_element(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_overlay(
        &mut self,
        ov: &sable_core::shell::LayerFrame<OverlayId, ActiveOverlayBody<A::Msg>>,
        view: &Entity<Self>,
        overlay_vim_fields: &mut Vec<(String, String, bool)>,
        overlay_tables: &mut Vec<&'static str>,
        overlay_content_scrolls: &mut Vec<(String, PaneId)>,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let colors = &theme.colors;
        let book = self.bounds_book.clone();
        let focused_id = self.focused_id.clone();

        let mut reg_chrome = |id: &str, label: &str, kind: TargetKind, yank: YankSpec| {
            self.controls.push(RegisteredControl {
                id: ControlId::new(id),
                pane: PaneId::Overlay,
                region: "region:overlay".into(),
                scroll_clip: None,
                label: label.to_owned(),
                search_haystack: label.to_lowercase(),
                yank,
                kind,
                on_activate: None,
                on_vim_commit: None,
                on_row_move: None,
                on_row_delete: None,
                table_id: None,
                table_row_key: None,
                table_cell_yanks: Vec::new(),
                table_col_key: None,
                table_inline_edit: None,
            });
        };

        match &ov.spec.spec {
            ActiveOverlaySpec::Confirm(spec) => {
                let mut opts_col = div().w_full().flex().flex_col().gap(px(10.0));
                for opt in &spec.options {
                    match opt {
                        ConfirmOption::Toggle {
                            id,
                            label,
                            checked,
                            on_toggle,
                        } => {
                            reg_chrome(
                                id,
                                label,
                                TargetKind::Toggle,
                                YankSpec::payload(YankPayload::inline(format!(
                                    "{label}={checked}"
                                ))),
                            );
                            let v = view.clone();
                            let m = on_toggle.clone();
                            let sw = SableSwitch::new(
                                SharedString::from(id.clone()),
                                label.clone(),
                                *checked,
                            )
                            .on_change(move |_, _, cx| {
                                v.update(cx, |s, cx| s.dispatch_shell_or_app(m.clone(), cx))
                            });
                            opts_col = opts_col.child(probe_target(
                                &book,
                                id.clone(),
                                focused_id == *id,
                                false,
                                cx,
                                sw,
                            ));
                        }
                        ConfirmOption::Choice {
                            id,
                            label,
                            selected,
                            choices,
                        } => {
                            let mut strip = div()
                                .rounded(px(6.0))
                                .bg(colors.bg_deep)
                                .p(px(2.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0));
                            for (choice_lbl, msg) in choices {
                                let opt_id = format!("{id}:{choice_lbl}");
                                reg_chrome(
                                    &opt_id,
                                    &format!("{label} {choice_lbl}"),
                                    TargetKind::Choice,
                                    YankSpec::payload(YankPayload::inline(choice_lbl.clone())),
                                );
                                let is_sel = choice_lbl == selected;
                                let v = view.clone();
                                let m = msg.clone();
                                let oid = opt_id.clone();
                                let mut pill = div()
                                    .id(SharedString::from(format!("sable-dlg-ch-{opt_id}")))
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .on_click(move |_, _, cx| {
                                        v.update(cx, |s, cx| {
                                            s.focused_id = oid.clone();
                                            s.dispatch_shell_or_app(m.clone(), cx);
                                        });
                                    })
                                    .child(choice_lbl.clone());
                                if is_sel {
                                    pill = pill
                                        .bg(colors.accent.alpha(0.22))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.fg_strong);
                                } else {
                                    pill = pill.text_color(colors.fg_muted);
                                }
                                strip = strip.child(probe_target(
                                    &book,
                                    opt_id.clone(),
                                    focused_id == opt_id,
                                    false,
                                    cx,
                                    pill,
                                ));
                            }
                            opts_col = opts_col.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(colors.fg_muted)
                                            .child(label.clone()),
                                    )
                                    .child(div().flex().flex_row().items_center().child(strip)),
                            );
                        }
                    }
                }
                reg_chrome(
                    "confirm:cancel",
                    &spec.cancel_label,
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                reg_chrome(
                    "confirm:accept",
                    &spec.confirm_label,
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let v_no = view.clone();
                let cancel_btn = probe_target(
                    &book,
                    "confirm:cancel",
                    focused_id == "confirm:cancel",
                    false,
                    cx,
                    SableButton::new("sable-confirm-cancel", spec.cancel_label.clone())
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| {
                            v_no.update(cx, |s, cx| {
                                s.dismiss_top_overlay(cx);
                            });
                        }),
                );
                let v_ok = view.clone();
                let cmsg = spec.confirm_msg.clone();
                let ok_btn = probe_target(
                    &book,
                    "confirm:accept",
                    focused_id == "confirm:accept",
                    false,
                    cx,
                    SableButton::new("sable-confirm-ok", spec.confirm_label.clone())
                        .style(ButtonStyle::Primary)
                        .prefix("✓")
                        .on_click(move |_, _, cx| {
                            v_ok.update(cx, |s, cx| s.accept_top_overlay(cmsg.clone(), cx));
                        }),
                );
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px(520.0))
                        .bg(colors.surface_raised)
                        .border_1()
                        .border_color(colors.accent)
                        .rounded(px(8.0))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(15.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg_strong)
                                .child(spec.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.fg_muted)
                                .child(spec.summary.clone()),
                        )
                        .child(opts_col)
                        .child(
                            div()
                                .pt(px(10.0))
                                .border_t_1()
                                .border_color(colors.border)
                                .flex()
                                .flex_row()
                                .justify_end()
                                .gap(px(8.0))
                                .child(cancel_btn)
                                .child(ok_btn),
                        ),
                );
                deferred(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.scrim)
                        .occlude()
                        .child(panel),
                )
                .with_priority(70)
                .into_any_element()
            }
            ActiveOverlaySpec::Drawer(spec) => {
                let mut tabs = SableCluster::new();
                for (tid, lbl, msg) in &spec.tabs {
                    let full_id = format!("drawer:tab:{tid}");
                    reg_chrome(
                        &full_id,
                        lbl,
                        TargetKind::Choice,
                        YankSpec::navigation_only(),
                    );
                    let v = view.clone();
                    let m = msg.clone();
                    let btn = if spec.active_tab == *tid {
                        SableButton::new(SharedString::from(full_id.clone()), lbl.clone())
                            .style(ButtonStyle::Primary)
                    } else {
                        SableButton::new(SharedString::from(full_id.clone()), lbl.clone())
                            .style(ButtonStyle::Ghost)
                    }
                    .on_click(move |_, _, cx| {
                        v.update(cx, |s, cx| s.dispatch_shell_or_app(m.clone(), cx))
                    });
                    tabs = tabs.child(probe_target(
                        &book,
                        full_id.clone(),
                        focused_id == full_id,
                        false,
                        cx,
                        btn,
                    ));
                }
                reg_chrome(
                    "drawer:act:yank",
                    "Yank Details",
                    TargetKind::Action,
                    YankSpec::payload(spec.yank_payload.clone()),
                );
                let v_yk = view.clone();
                let yp = spec.yank_payload.clone();
                let yank_btn = probe_target(
                    &book,
                    "drawer:act:yank",
                    focused_id == "drawer:act:yank",
                    false,
                    cx,
                    SableButton::new("sable-drw-yank", "Yank Details")
                        .style(ButtonStyle::Secondary)
                        .prefix("⎘")
                        .on_click(move |_, _, cx| v_yk.update(cx, |s, cx| s.yank_payload(&yp, cx))),
                );
                let mut actions = SableCluster::new().child(yank_btn);
                if let Some((plbl, pmsg)) = &spec.primary_action {
                    reg_chrome(
                        "drawer:act:primary",
                        plbl,
                        TargetKind::Action,
                        YankSpec::navigation_only(),
                    );
                    let v_p = view.clone();
                    let pm = pmsg.clone();
                    actions = actions.child(probe_target(
                        &book,
                        "drawer:act:primary",
                        focused_id == "drawer:act:primary",
                        false,
                        cx,
                        SableButton::new("sable-drw-prim", plbl.clone())
                            .style(ButtonStyle::Primary)
                            .prefix("✓")
                            .on_click(move |_, _, cx| {
                                v_p.update(cx, |s, cx| s.dispatch_shell_or_app(pm.clone(), cx))
                            }),
                    ));
                }
                reg_chrome(
                    "drawer:close",
                    "Close (Esc)",
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let v_cl = view.clone();
                let close_btn = probe_target(
                    &book,
                    "drawer:close",
                    focused_id == "drawer:close",
                    false,
                    cx,
                    SableButton::new("sable-drw-close", "Close (Esc)")
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| {
                            v_cl.update(cx, |s, cx| {
                                s.dismiss_top_overlay(cx);
                            });
                        }),
                );
                let body_el = if let Some(bt) = &spec.body_text {
                    SableElement::diff(bt).into_any()
                } else {
                    let mut rows = div().w_full().flex().flex_col().gap(px(6.0));
                    for (idx, f) in spec.fields.iter().enumerate() {
                        let fid = format!("drawer:field:{idx}");
                        reg_chrome(
                            &fid,
                            &format!("{}: {}", f.key, f.value),
                            TargetKind::Action,
                            YankSpec::payload(YankPayload::inline(f.value.clone())),
                        );
                        rows = rows.child(probe_target(
                            &book,
                            fid.clone(),
                            focused_id == fid,
                            false,
                            cx,
                            div()
                                .w_full()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(4.0))
                                .bg(colors.bg)
                                .border_1()
                                .border_color(colors.border)
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(colors.fg_muted)
                                        .child(f.key.clone()),
                                )
                                .child(SableCode::plain(f.value.clone())),
                        ));
                    }
                    rows.into_any_element()
                };
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px(520.0))
                        .h_full()
                        .bg(colors.surface_raised)
                        .border_l_2()
                        .border_color(colors.accent)
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(14.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.fg_strong)
                                        .child(spec.title.clone()),
                                )
                                .child(div().flex_shrink_0().child(close_btn)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .pb(px(8.0))
                                .border_b_1()
                                .border_color(colors.border)
                                .child(tabs)
                                .child(actions),
                        )
                        .child(
                            div()
                                .id("sable-drw-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(body_el),
                        ),
                );
                deferred(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .bg(colors.scrim)
                        .occlude()
                        .child(panel),
                )
                .with_priority(70)
                .into_any_element()
            }
            ActiveOverlaySpec::Picker(spec) => {
                reg_chrome(
                    "picker:input",
                    &spec.title,
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let filtered = spec.filter(&ov.spec.picker_query);
                let sel = if filtered.is_empty() {
                    0
                } else {
                    ov.spec.picker_selected.min(filtered.len() - 1)
                };
                let input_box = probe_target(
                    &book,
                    "picker:input",
                    focused_id == "picker:input",
                    false,
                    cx,
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(5.0))
                        .bg(colors.bg_deep)
                        .border_1()
                        .border_color(colors.accent)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(colors.accent)
                                .child("⌕"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .font_family(theme.metrics.font_mono.clone())
                                .text_size(px(12.5))
                                .text_color(if ov.spec.picker_query.is_empty() {
                                    colors.fg_muted
                                } else {
                                    colors.fg_strong
                                })
                                .child(if ov.spec.picker_query.is_empty() {
                                    spec.placeholder.clone()
                                } else {
                                    ov.spec.picker_query.clone()
                                }),
                        )
                        .child(div().w(px(7.0)).h(px(14.0)).bg(colors.accent)),
                );
                let mut list = div().w_full().flex().flex_col().gap(px(2.0));
                for (idx, (entry, _)) in filtered.iter().enumerate() {
                    let is_sel = idx == sel;
                    let label_indices =
                        sable_match(&entry.label, ov.spec.picker_query.trim()).unwrap_or_default();
                    let segs = highlight_segments(&entry.label, &label_indices);
                    let mut lbl = div().flex().flex_row().items_center().text_size(px(12.5));
                    for (s, m) in segs {
                        lbl = lbl.child(
                            div()
                                .text_color(if m { colors.accent } else { colors.fg_strong })
                                .font_weight(if m {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .child(s.to_owned()),
                        );
                    }
                    let v_p = view.clone();
                    let pick_msg = entry.on_pick.clone();
                    let mut right = div().flex().flex_row().items_center().gap(px(6.0));
                    if spec.active_key.as_deref() == Some(entry.key.as_str()) {
                        right = right.child(SableBadge::new("ACTIVE", SableTone::Success));
                    }
                    if let Some(k) = &entry.keys_hint {
                        right = right.child(SableKbd::new(k.clone()));
                    }
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("sable-pick-{idx}")))
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(4.0))
                            .bg(if is_sel {
                                colors.accent.alpha(0.20)
                            } else {
                                colors.surface_raised
                            })
                            .border_l_2()
                            .border_color(if is_sel {
                                colors.accent
                            } else {
                                colors.surface_raised
                            })
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .on_click(move |_, _, cx| {
                                v_p.update(cx, |s, cx| s.accept_top_overlay(pick_msg.clone(), cx))
                            })
                            .child(lbl)
                            .child(right),
                    );
                }
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px(560.0))
                        .mt(px(72.0))
                        .bg(colors.surface_raised)
                        .border_1()
                        .border_color(colors.accent)
                        .rounded(px(8.0))
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg_strong)
                                .child(spec.title.clone()),
                        )
                        .child(input_box)
                        .child(
                            div()
                                .id("sable-pick-scroll")
                                .max_h(px(320.0))
                                .overflow_y_scroll()
                                .child(list),
                        ),
                );
                deferred(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .bg(colors.scrim)
                        .occlude()
                        .child(panel),
                )
                .with_priority(75)
                .into_any_element()
            }
            ActiveOverlaySpec::CustomModal(spec) => {
                reg_chrome(
                    "custom:close",
                    "Close",
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let v_cl = view.clone();
                let close_btn = probe_target(
                    &book,
                    "custom:close",
                    focused_id == "custom:close",
                    false,
                    cx,
                    SableButton::new("sable-custom-close", "Close (Esc)")
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| {
                            v_cl.update(cx, |s, cx| s.dismiss_top_overlay(cx));
                        }),
                );

                // Build a real UiFrame scoped to PaneId::Overlay so app controls get hints, focus, vim/table state, and bounds checks!
                let mut modal_controls: Vec<RegisteredControl<A::Msg>> = Vec::new();
                let mut modal_errors: Vec<FrameError> = Vec::new();
                let mut modal_order: HashMap<&'static str, Vec<(String, YankPayload)>> =
                    HashMap::new();
                let mut modal_yank_hooks: HashMap<&'static str, YankSelectionHook> = HashMap::new();
                let active_search = match &self.mode {
                    ModalMode::Search { query, .. } => query.clone(),
                    _ => self.last_search.clone(),
                };

                let weak_d = view.downgrade();
                let dispatcher: MsgDispatcher<A::Msg> = Rc::new(move |msg, _win, cx| {
                    let _ = weak_d.update(cx, |this, cx| this.dispatch_app_msg(msg, cx));
                });
                let weak_f = view.downgrade();
                let set_focus: FocusCallback = Rc::new(move |id, cx| {
                    let _ = weak_f.update(cx, |this, cx| this.set_focus_id(id, cx));
                });
                let weak_s = view.downgrade();
                let cycle_sort: SortCallback = Rc::new(move |tid, col, cx| {
                    let _ = weak_s.update(cx, |this, cx| this.cycle_table_sort(tid, col, cx));
                });
                let weak_v = view.downgrade();
                let on_vim_click: VimClickCallback = Rc::new(move |id, pos, cx| {
                    let _ = weak_v.update(cx, |shell, cx| {
                        shell.exit_any_vim_edit(cx);
                        let coupling = shell.ux.field_coupling;
                        if let Some(v_ent) = shell.vim_fields.get(&id).cloned() {
                            let sub = v_ent.update(cx, |s, _| {
                                s.click_at(pos, coupling);
                                s.submode()
                            });
                            shell.mode = ModalMode::VimEdit { submode: sub };
                        }
                        shell.set_focus_id(id, cx);
                    });
                });

                let body_el = {
                    let env = ShellRenderEnv {
                        bounds_book: self.bounds_book.clone(),
                        focus_handle: self.focus_handle.clone(),
                        focused_id: self.focused_id.clone(),
                        search_query: active_search,
                        cell_col: self.cell_col,
                        editing_cell: None,
                        mode: self.mode.clone(),
                        dispatcher,
                        set_focus,
                        cycle_sort,
                        on_vim_click,
                        table_selections: &self.table_selections,
                        table_sorts: &self.table_sorts,
                        table_filters: &self.table_filters,
                        table_scrolls: &self.table_scrolls,
                        content_scrolls: &mut self.content_scrolls,
                        vim_fields: &self.vim_fields,
                        cell_editor: self.cell_editor.clone(),
                        visual_ids: HashSet::new(),
                        unnamed_register: read_unnamed_register(&self.register_store)
                            .unwrap_or_default(),
                        app_cx: cx,
                    };
                    let mut ui = UiFrame::with_gpui(
                        PaneId::Overlay,
                        &mut modal_controls,
                        &mut modal_errors,
                        overlay_vim_fields,
                        overlay_tables,
                        overlay_content_scrolls,
                        &mut modal_order,
                        &mut modal_yank_hooks,
                        env,
                    );
                    (spec.render_body)(&mut ui)
                };
                self.controls.extend(modal_controls);
                self.frame_errors.extend(modal_errors);
                self.table_row_order.extend(modal_order);
                self.table_yank_hooks.extend(modal_yank_hooks);

                let v_bg = view.clone();
                let mut hdr_left = div().flex().flex_col().gap(px(2.0)).child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.fg_strong)
                        .child(spec.title.clone()),
                );
                if let Some(sub) = &spec.subtitle {
                    hdr_left = hdr_left.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(colors.fg_muted)
                            .child(sub.clone()),
                    );
                }
                let card = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .id("sable-custom-card")
                        .w(px(spec.width_px))
                        .max_h(px(640.0))
                        .p(px(16.0))
                        .rounded(px(8.0))
                        .bg(colors.overlay)
                        .text_color(colors.fg)
                        .border_1()
                        .border_color(colors.accent)
                        .shadow(overlay_shadow(colors.shadow_overlay))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(hdr_left)
                                .child(close_btn),
                        )
                        .child(
                            div()
                                .id("sable-custom-body")
                                .w_full()
                                .max_h(px(520.0))
                                .overflow_y_scroll()
                                .child(body_el.into_any()),
                        ),
                );
                deferred(
                    div()
                        .id("sable-custom-scrim")
                        .absolute()
                        .inset_0()
                        .bg(colors.scrim)
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            v_bg.update(cx, |s, cx| s.dismiss_top_overlay(cx));
                        })
                        .child(card),
                )
                .with_priority(74)
                .into_any_element()
            }
            ActiveOverlaySpec::Help { active_tab } => {
                let mut tabs = SableCluster::new();
                for (tid, lbl) in [
                    ("nav", "Navigation & Selection"),
                    ("edit", "Leader (SPC)"),
                    ("local", "Screen Local (,)"),
                ] {
                    let full_id = format!("help:tab:{tid}");
                    reg_chrome(
                        &full_id,
                        lbl,
                        TargetKind::Choice,
                        YankSpec::navigation_only(),
                    );
                    let v = view.clone();
                    let t_owned = tid.to_owned();
                    let btn = if active_tab == tid {
                        SableButton::new(SharedString::from(full_id.clone()), lbl)
                            .style(ButtonStyle::Primary)
                    } else {
                        SableButton::new(SharedString::from(full_id.clone()), lbl)
                            .style(ButtonStyle::Ghost)
                    }
                    .on_click(move |_, _, cx| {
                        v.update(cx, |s, cx| {
                            if let Some(top) = s.overlays.top_mut()
                                && let ActiveOverlaySpec::Help { active_tab } = &mut top.spec.spec
                            {
                                *active_tab = t_owned.clone();
                            }
                            cx.notify();
                        });
                    });
                    tabs = tabs.child(probe_target(
                        &book,
                        full_id.clone(),
                        focused_id == full_id,
                        false,
                        cx,
                        btn,
                    ));
                }
                reg_chrome(
                    "help:close",
                    "Close",
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let v_cl = view.clone();
                let close_btn = probe_target(
                    &book,
                    "help:close",
                    focused_id == "help:close",
                    false,
                    cx,
                    SableButton::new("sable-hlp-close", "Close (Esc)")
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| {
                            v_cl.update(cx, |s, cx| {
                                s.dismiss_top_overlay(cx);
                            });
                        }),
                );
                let mut list = div()
                    .id("sable-help-scroll")
                    .w_full()
                    .max_h(px(420.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.0));
                let rows: Vec<(String, String)> = if active_tab == "local" {
                    let mut out: Vec<(String, String)> = self
                        .app
                        .local_keymap(self.screen)
                        .entries()
                        .iter()
                        .map(|b| (format!(", {}", b.key), b.label.to_owned()))
                        .collect();
                    for ex in self.app.ex_commands() {
                        out.push((format!(":{}", ex.command), ex.description.to_owned()));
                    }
                    out
                } else if active_tab == "edit" {
                    ShellCmd::ALL
                        .iter()
                        .filter(|c| self.show_ux_toggles || !c.is_ux_toggle())
                        .map(|c| (format!("SPC {}", c.leader()), c.label().to_owned()))
                        .collect()
                } else {
                    vec![
                        (
                            "h / j / k / l".into(),
                            "2D spatial navigation (or C-h/j/k/l across panes)".into(),
                        ),
                        (
                            "f / F / ;y / ;x".into(),
                            "2D spatial hints: activate / focus / remote yank / toggle".into(),
                        ),
                        (
                            "V + j/k/G + RET".into(),
                            "Visual range selection (y yank · d archive · RET keep)".into(),
                        ),
                        (
                            "x / yy / dd / u".into(),
                            "Mark or toggle / canonical yank / archive / undo".into(),
                        ),
                        (
                            "c + h/l + e".into(),
                            "Cell mode, column focus, inline Vim cell edit (s sort)".into(),
                        ),
                        (
                            "i/a/A / e / RET".into(),
                            "Enter Vim field edit (Esc -> Normal, RET commit)".into(),
                        ),
                        (
                            "/  n/N  :".into(),
                            "Live search across all rows / next-prev / Ex commands".into(),
                        ),
                        (
                            "zz / zt / zb / za".into(),
                            "Center/top/bottom row in viewport / toggle tree fold".into(),
                        ),
                        (
                            "SPC 1..3 / SPC w r".into(),
                            "Switch screens / H & V split resize mode".into(),
                        ),
                        (
                            "C-d/u · C-f/b · J/K · gg/G".into(),
                            "Scroll active pane content (j/k on focused scroll region)".into(),
                        ),
                        (
                            "Esc / SPC c (:capture)".into(),
                            "Suspend capture to Normal mode / resume capture mode".into(),
                        ),
                        (
                            "SPC SPC / , / ?".into(),
                            "Command Palette / Screen LocalLeader / This Help".into(),
                        ),
                    ]
                };
                for (k, d) in rows {
                    list = list.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .py(px(4.0))
                            .border_b_1()
                            .border_color(colors.border)
                            .child(SableKbd::new(k))
                            .child(div().text_size(px(12.0)).text_color(colors.fg).child(d)),
                    );
                }
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px(620.0))
                        .bg(colors.surface_raised)
                        .text_color(colors.fg)
                        .border_1()
                        .border_color(colors.accent)
                        .rounded(px(8.0))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(15.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.fg_strong)
                                        .child("Sable Modal Keymap Reference"),
                                )
                                .child(close_btn),
                        )
                        .child(tabs)
                        .child(list),
                );
                deferred(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(colors.scrim)
                        .occlude()
                        .child(panel),
                )
                .with_priority(70)
                .into_any_element()
            }
        }
    }
}

type MsgDispatcher<Msg> = Rc<dyn Fn(Msg, &mut Window, &mut App)>;
type FocusCallback = Rc<dyn Fn(String, &mut App)>;
type SortCallback = Rc<dyn Fn(&'static str, &'static str, &mut App)>;
type VimClickCallback = Rc<dyn Fn(String, gpui::Point<gpui::Pixels>, &mut App)>;

impl<A: ModalApp> Render for ModalShell<A> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Epoch-stamped BoundsBook: advance frame epoch & evict stale prior-frame rects!
        self.bounds_book.begin_frame();
        self.bounds_book.record_viewport(window.viewport_size());
        if !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }

        let view = cx.entity();
        let weak_disp = view.downgrade();
        let dispatcher: MsgDispatcher<A::Msg> = Rc::new(move |msg, _, cx| {
            if let Some(ent) = weak_disp.upgrade() {
                ent.update(cx, |shell, cx| shell.dispatch_app_msg(msg, cx));
            }
        });
        let weak_foc = view.downgrade();
        let set_focus: FocusCallback = Rc::new(move |id, cx| {
            if let Some(ent) = weak_foc.upgrade() {
                ent.update(cx, |shell, cx| shell.set_focus_id(id, cx));
            }
        });
        let weak_sort = view.downgrade();
        let cycle_sort: SortCallback = Rc::new(move |tid, col, cx| {
            if let Some(ent) = weak_sort.upgrade() {
                ent.update(cx, |shell, cx| shell.cycle_table_sort(tid, col, cx));
            }
        });
        let weak_vim = view.downgrade();
        let on_vim_click: VimClickCallback = Rc::new(move |id, pos, cx| {
            if let Some(ent) = weak_vim.upgrade() {
                ent.update(cx, |shell, cx| {
                    shell.exit_any_vim_edit(cx);
                    let coupling = shell.ux.field_coupling;
                    if let Some(v_ent) = shell.vim_fields.get(&id).cloned() {
                        let sub = v_ent.update(cx, |s, _| {
                            s.click_at(pos, coupling);
                            s.submode()
                        });
                        shell.focused_id = id;
                        shell.mode = ModalMode::VimEdit { submode: sub };
                        cx.notify();
                    }
                });
            }
        });

        // Compute visual range BEFORE clearing controls so rendered highlight matches live UiVisual state!
        let visual_vec = self.current_visual_keys();
        self.last_rendered_visual_ids = visual_vec.clone();
        let visual_ids: HashSet<String> = visual_vec.into_iter().collect();
        self.controls.clear();
        self.frame_errors.clear();
        let search_query = match &self.mode {
            ModalMode::Search { query, .. } => query.clone(),
            _ => self.last_search.clone(),
        };

        // Render toolbar chrome controls (only on base layer when no overlay masks them)
        let mut toolbar = SableToolbar::new();
        let mut toolbar_controls: Vec<RegisteredControl<A::Msg>> = Vec::new();
        let overlay_open = !self.overlays.is_empty();
        for (idx, sc) in self.screens.iter().enumerate() {
            let tid = format!("nav:screen:{}", sc.slug);
            let lbl = format!("{} · {}", idx + 1, sc.title);
            let v = view.clone();
            let sid = sc.id;
            let btn = if sc.id == self.screen {
                SableButton::new(SharedString::from(tid.clone()), lbl.clone())
                    .style(ButtonStyle::Primary)
            } else {
                SableButton::new(SharedString::from(tid.clone()), lbl.clone())
                    .style(ButtonStyle::Ghost)
            }
            .on_click(move |_, _, cx| v.update(cx, |s, cx| s.switch_screen(sid, cx)));
            toolbar = toolbar.child(probe_target(
                &self.bounds_book,
                tid.clone(),
                !overlay_open && self.focused_id == tid,
                false,
                cx,
                btn,
            ));
            if !overlay_open {
                toolbar_controls.push(RegisteredControl {
                    id: ControlId::new(tid),
                    pane: PaneId::Toolbar,
                    region: "region:toolbar".into(),
                    scroll_clip: None,
                    label: lbl.clone(),
                    search_haystack: lbl.to_lowercase(),
                    yank: YankSpec::navigation_only(),
                    kind: TargetKind::Action,
                    on_activate: None,
                    on_vim_commit: None,
                    on_row_move: None,
                    on_row_delete: None,
                    table_id: None,
                    table_row_key: None,
                    table_cell_yanks: Vec::new(),
                    table_col_key: None,
                    table_inline_edit: None,
                });
            }
        }
        let v_pal = view.clone();
        let v_thm = view.clone();
        let v_hlp = view.clone();
        let colors_tb = cx.theme().colors.clone();
        toolbar = toolbar.child(div().flex_1());
        if self.show_ux_toggles {
            let ux_f1 = format!("F1 Field: {}", self.ux.field_coupling.short());
            let ux_f2 = format!("F2 Nav: {}", self.ux.nav_topology.short());
            let ux_f3 = format!("F3 Hints: {}", self.ux.hint_semantics.short());
            toolbar = toolbar.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .mr(px(10.0))
                    .text_size(px(11.0))
                    .text_color(colors_tb.fg_muted)
                    .child(ux_f1)
                    .child(ux_f2)
                    .child(ux_f3),
            );
        }
        toolbar = toolbar
            .child(probe_target(
                &self.bounds_book,
                "nav:btn:palette",
                !overlay_open && self.focused_id == "nav:btn:palette",
                false,
                cx,
                SableButton::new("sable-tb-pal", "SPC SPC")
                    .style(ButtonStyle::Secondary)
                    .prefix("⌕")
                    .on_click(move |_, _, cx| v_pal.update(cx, |s, cx| s.open_command_palette(cx))),
            ))
            .child(probe_target(
                &self.bounds_book,
                "nav:btn:theme",
                !overlay_open && self.focused_id == "nav:btn:theme",
                false,
                cx,
                SableButton::new("sable-tb-thm", "Theme")
                    .style(ButtonStyle::Ghost)
                    .on_click(move |_, _, cx| {
                        v_thm.update(cx, |s, cx| s.run_shell_command("toggle-theme", cx))
                    }),
            ))
            .child(probe_target(
                &self.bounds_book,
                "nav:btn:help",
                !overlay_open && self.focused_id == "nav:btn:help",
                false,
                cx,
                SableButton::new("sable-tb-hlp", "?")
                    .style(ButtonStyle::Ghost)
                    .on_click(move |_, _, cx| v_hlp.update(cx, |s, cx| s.open_help_overlay(cx))),
            ));
        if !overlay_open {
            for (id, lbl) in [
                ("nav:btn:palette", "Command Palette"),
                ("nav:btn:theme", "Theme"),
                ("nav:btn:help", "Help"),
            ] {
                toolbar_controls.push(RegisteredControl {
                    id: ControlId::new(id),
                    pane: PaneId::Toolbar,
                    region: "region:toolbar".into(),
                    scroll_clip: None,
                    label: lbl.into(),
                    search_haystack: lbl.to_lowercase(),
                    yank: YankSpec::navigation_only(),
                    kind: TargetKind::Action,
                    on_activate: None,
                    on_vim_commit: None,
                    on_row_move: None,
                    on_row_delete: None,
                    table_id: None,
                    table_row_key: None,
                    table_cell_yanks: Vec::new(),
                    table_col_key: None,
                    table_inline_edit: None,
                });
            }
        }

        // Render app panes via disjointly borrowed UiFrame (never holds &mut self.app!)
        let mut requested_vim_fields: Vec<(String, String, bool)> = Vec::new();
        let mut requested_tables: Vec<&'static str> = Vec::new();
        let mut requested_content_scrolls: Vec<(String, PaneId)> = Vec::new();
        let mut new_table_order: HashMap<&'static str, Vec<(String, YankPayload)>> = HashMap::new();
        let mut new_table_yank_hooks: HashMap<&'static str, YankSelectionHook> = HashMap::new();
        let mut base_controls: Vec<RegisteredControl<A::Msg>> = toolbar_controls;
        let mut frame_errors: Vec<FrameError> = Vec::new();

        let show_sb =
            !self.zoom_main && self.current_screen_spec().has_sidebar && self.show_sidebar;
        let show_aside = !self.zoom_main && self.show_aside;
        let show_bottom = !self.zoom_main && self.is_bottom_visible();
        let screen = self.screen;

        let (sb_el, main_el, bot_el, aside_el) = {
            let env = ShellRenderEnv {
                bounds_book: self.bounds_book.clone(),
                focus_handle: self.focus_handle.clone(),
                focused_id: if overlay_open {
                    String::new()
                } else {
                    self.focused_id.clone()
                },
                search_query,
                cell_col: self.cell_col,
                editing_cell: self.editing_cell.clone(),
                mode: self.mode.clone(),
                dispatcher,
                set_focus,
                cycle_sort,
                on_vim_click,
                table_selections: &self.table_selections,
                table_sorts: &self.table_sorts,
                table_filters: &self.table_filters,
                table_scrolls: &self.table_scrolls,
                content_scrolls: &mut self.content_scrolls,
                vim_fields: &self.vim_fields,
                cell_editor: self.cell_editor.clone(),
                visual_ids,
                unnamed_register: read_unnamed_register(&self.register_store).unwrap_or_default(),
                app_cx: cx,
            };
            let mut ui = UiFrame::with_gpui(
                PaneId::Main,
                &mut base_controls,
                &mut frame_errors,
                &mut requested_vim_fields,
                &mut requested_tables,
                &mut requested_content_scrolls,
                &mut new_table_order,
                &mut new_table_yank_hooks,
                env,
            );
            let sb = if show_sb {
                ui.in_pane_opt(PaneId::Sidebar, |ui| {
                    self.app.view_pane(screen, PaneId::Sidebar, ui)
                })
            } else {
                None
            };
            let main = ui.in_pane(PaneId::Main, |ui| {
                self.app
                    .view_pane(screen, PaneId::Main, ui)
                    .unwrap_or_else(|| self.app.view(screen, ui))
            });
            let bot = if show_bottom {
                ui.in_pane_opt(PaneId::Bottom, |ui| {
                    self.app.view_pane(screen, PaneId::Bottom, ui)
                })
            } else {
                None
            };
            let aside = if show_aside {
                ui.in_pane_opt(PaneId::Inspector, |ui| {
                    self.app.view_pane(screen, PaneId::Inspector, ui)
                })
            } else {
                None
            };
            (sb, main, bot, aside)
        };

        // Lazily initialize any newly requested VimInputState or table ScrollHandle
        let mut need_refresh = false;
        let active_vim_id =
            matches!(self.mode, ModalMode::VimEdit { .. }).then(|| self.focused_id.clone());
        for (fid, val, multi) in requested_vim_fields {
            if let Some(ent) = self.vim_fields.get(&fid).cloned() {
                if active_vim_id.as_deref() != Some(fid.as_str()) {
                    let cur = ent.read(cx).display_value();
                    if cur != val {
                        ent.update(cx, |s, _| s.set_value(&val));
                        need_refresh = true;
                    }
                }
            } else {
                let reg = self.register_store.clone();
                let ent = cx.new(|_| {
                    if multi {
                        VimInputState::multiline(val, 4, reg)
                    } else {
                        VimInputState::single_line(val, reg)
                    }
                });
                self.vim_fields.insert(fid, ent);
                need_refresh = true;
            }
        }
        for tid in requested_tables {
            self.table_scrolls.entry(tid).or_default();
            self.table_selections.entry(tid).or_default();
        }
        self.table_row_order = new_table_order;
        self.table_yank_hooks = new_table_yank_hooks;
        self.frame_errors = frame_errors;
        if !overlay_open {
            self.controls = base_controls;
        }

        // Compose unified H/V SplitLayout workspace with tonal pane elevation
        let pane_bg = cx.theme().colors.bg;
        let pane_sunken = cx.theme().colors.bg_sunken;
        let mut center_col = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(pane_bg)
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(main_el.into_any()),
            );
        if let Some(b_el) = bot_el {
            center_col = center_col
                .child(self.render_split_divider(SplitAxis::Vertical, SplitSlot::Bottom, cx))
                .child(
                    pane_slot(pane_sunken)
                        .w_full()
                        .h(px(self.splits.size(SplitSlot::Bottom)))
                        .child(b_el.into_any()),
                );
        }
        let mut row = div()
            .size_full()
            .flex()
            .flex_row()
            .min_w_0()
            .min_h_0()
            .overflow_hidden();
        if let Some(s_el) = sb_el {
            row = row
                .child(
                    pane_slot(pane_sunken)
                        .w(px(self.splits.size(SplitSlot::Sidebar)))
                        .h_full()
                        .child(s_el.into_any()),
                )
                .child(self.render_split_divider(SplitAxis::Horizontal, SplitSlot::Sidebar, cx));
        }
        row = row.child(center_col);
        if let Some(a_el) = aside_el {
            row = row
                .child(self.render_split_divider(SplitAxis::Horizontal, SplitSlot::Aside, cx))
                .child(
                    pane_slot(pane_sunken)
                        .w(px(self.splits.size(SplitSlot::Aside)))
                        .h_full()
                        .child(a_el.into_any()),
                );
        }

        // Render overlays (registering active overlay controls in self.controls)
        let overlays_snap = self.overlays.frames().to_vec();
        let mut overlay_els: Vec<AnyElement> = Vec::new();
        let mut overlay_vim_fields: Vec<(String, String, bool)> = Vec::new();
        let mut overlay_tables: Vec<&'static str> = Vec::new();
        let mut overlay_content_scrolls: Vec<(String, PaneId)> = Vec::new();
        for (idx, ov) in overlays_snap.iter().enumerate() {
            if idx + 1 == overlays_snap.len() {
                self.controls.clear();
                overlay_content_scrolls.clear();
            }
            overlay_els.push(self.render_overlay(
                ov,
                &view,
                &mut overlay_vim_fields,
                &mut overlay_tables,
                &mut overlay_content_scrolls,
                cx,
            ));
        }
        for (fid, val, multi) in overlay_vim_fields {
            if let Some(ent) = self.vim_fields.get(&fid).cloned() {
                if active_vim_id.as_deref() != Some(fid.as_str()) {
                    let cur = ent.read(cx).display_value();
                    if cur != val {
                        ent.update(cx, |s, _| s.set_value(&val));
                        need_refresh = true;
                    }
                }
            } else {
                let reg = self.register_store.clone();
                let ent = cx.new(|_| {
                    if multi {
                        VimInputState::multiline(val, 4, reg)
                    } else {
                        VimInputState::single_line(val, reg)
                    }
                });
                self.vim_fields.insert(fid, ent);
                need_refresh = true;
            }
        }
        for tid in overlay_tables {
            self.table_scrolls.entry(tid).or_default();
            self.table_selections.entry(tid).or_default();
        }
        for (id, pane) in overlay_content_scrolls {
            if let Some((_, existing_pane)) = requested_content_scrolls
                .iter_mut()
                .find(|(existing, _)| existing == &id)
            {
                *existing_pane = pane;
            } else {
                requested_content_scrolls.push((id, pane));
            }
        }
        self.active_content_scrolls = requested_content_scrolls;

        if let Some(pending_id) = self.pending_vim_field.take()
            && self.try_enter_vim_field_by_id(&pending_id, cx)
        {
            need_refresh = true;
        }

        // Ensure focused_id points to a valid control in active layer
        if !self
            .controls
            .iter()
            .any(|c| c.id.as_str() == self.focused_id)
            && let Some(first) = self
                .app
                .default_focus(self.screen)
                .filter(|_| !overlay_open)
                .and_then(|pref| self.controls.iter().find(|c| c.id.as_str() == pref))
                .or_else(|| {
                    self.controls
                        .iter()
                        .find(|c| c.pane == PaneId::Main || c.pane == PaneId::Overlay)
                })
                .or_else(|| self.controls.first())
        {
            self.focused_id = first.id.as_str().to_owned();
            self.active_pane = first.pane;
            self.active_region = first.region.clone();
            need_refresh = true;
        }
        if need_refresh {
            window.refresh();
        }

        let reg0 = read_unnamed_register(&self.register_store).unwrap_or_default();
        let reg_preview = if reg0.is_empty() {
            "\"0: (empty)".to_owned()
        } else {
            format!(
                "\"0: {}",
                reg0.lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(24)
                    .collect::<String>()
            )
        };
        let mode_badge = if let ModalMode::Hint(s) = &self.mode {
            s.action.badge_label().to_owned()
        } else if let Some(ov) = self.overlays.top() {
            format!("OVERLAY·{}", ov.spec.spec.label().to_uppercase())
        } else {
            self.mode.badge_text().to_owned()
        };
        let capture_cue =
            if self.normal_hints_available() && self.capture_suspended && self.has_capture() {
                "SPC c capture · "
            } else {
                ""
            };
        let statusbar = SableStatusbar::new(
            mode_badge,
            self.displayed_status().to_owned(),
            format!("{capture_cue}{reg_preview} · {}", self.active_pane.label()),
        );

        let mut shell = SableAppShell::new()
            .toolbar(toolbar)
            .statusbar(statusbar)
            .child(row);
        if matches!(self.mode, ModalMode::Capture)
            && let Some(spec) = self.app.capture(self.screen)
        {
            self.capture_scroll_target = spec
                .scroll_target_id()
                .and_then(|id| self.capture_scroll_clip(id, window, cx));
            shell = shell.capture_bar(self.render_capture_bar(&spec, cx));
        } else {
            self.capture_scroll_target = None;
        }
        let v_key = view.clone();
        let root_fg = cx.theme().colors.fg;
        let mut root = div()
            .id("sable-modal-shell-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .text_color(root_fg)
            .on_key_down(move |ev, win, cx| {
                v_key.update(cx, |this, cx| this.on_key_down(ev, win, cx));
            })
            .child(shell);

        for ov_el in overlay_els {
            root = root.child(ov_el);
        }
        if let ModalMode::Command { line, selected } = &self.mode {
            let colors = &cx.theme().colors;
            let mono = cx.theme().metrics.font_mono.clone();
            let completions = complete_ex_commands(line, &self.app_ex_entries(cx));
            let sel = (*selected).min(completions.len().saturating_sub(1));
            let mut popup = div()
                .w_full()
                .rounded(px(6.0))
                .bg(colors.overlay)
                .text_color(colors.fg)
                .border_1()
                .border_color(colors.accent)
                .shadow(overlay_shadow(colors.shadow_overlay))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0));
            for (idx, comp) in completions.iter().enumerate() {
                let is_sel = idx == sel;
                popup = popup.child(
                    div()
                        .w_full()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(if is_sel {
                            colors.accent.alpha(0.22)
                        } else {
                            gpui::transparent_black()
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(12.0))
                                .text_color(if is_sel { colors.fg_strong } else { colors.fg })
                                .child(format!(":{}", comp.command)),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(colors.fg_muted)
                                .child(comp.description.clone()),
                        ),
                );
            }
            popup = popup.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(colors.bg_deep)
                    .font_family(mono)
                    .text_size(px(12.5))
                    .text_color(colors.fg_strong)
                    .child(format!(":{line}█")),
            );
            root = root.child(
                deferred(
                    div()
                        .absolute()
                        .bottom(px(28.0))
                        .left(px(12.0))
                        .right(px(12.0))
                        .child(popup),
                )
                .with_priority(68),
            );
        }
        if let ModalMode::Search { query, backward } = &self.mode {
            let colors = &cx.theme().colors;
            let mono = cx.theme().metrics.font_mono.clone();
            let prefix = if *backward { '?' } else { '/' };
            root = root.child(
                deferred(
                    div()
                        .absolute()
                        .bottom(px(28.0))
                        .left(px(12.0))
                        .right(px(12.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(colors.overlay)
                        .text_color(colors.fg_strong)
                        .border_1()
                        .border_color(colors.accent)
                        .shadow(overlay_shadow(colors.shadow_overlay))
                        .font_family(mono)
                        .text_size(px(12.5))
                        .child(format!("{prefix}{query}█")),
                )
                .with_priority(68),
            );
        }
        if let ModalMode::Hint(session) = &self.mode {
            root = root.child(HintOverlay::new(session.clone(), self.bounds_book.clone()));
        }
        if let ModalMode::Resize { horizontal_slot } = self.mode {
            let colors = &cx.theme().colors;
            let h_info = horizontal_slot.map_or_else(
                || "H: none".into(),
                |s| format!("H: {} {:.0}px", s.label(), self.splits.size(s)),
            );
            let v_info = if self.is_bottom_visible() {
                format!("V: Bottom {:.0}px", self.splits.size(SplitSlot::Bottom))
            } else {
                "V: hidden".into()
            };
            root = root.child(
                deferred(
                    div()
                        .absolute()
                        .bottom(px(34.0))
                        .left(px(16.0))
                        .right(px(16.0))
                        .px(px(12.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(colors.surface_raised)
                        .border_2()
                        .border_color(colors.accent)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(SableBadge::new("RESIZE MODE", SableTone::Accent))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.fg_strong)
                                        .child(format!("{h_info} | {v_info}")),
                                ),
                        )
                        .child(div().text_size(px(11.0)).text_color(colors.fg_muted).child(
                            "</>, h/l width · j/k height · Tab cycle · = equalize · Esc done",
                        )),
                )
                .with_priority(65),
            );
        }
        if let ModalMode::UiNormal {
            pending: Some(chord),
            ..
        } = &self.mode
        {
            match chord {
                PendingUiChord::Leader(prefix) => {
                    let hidden_leaders: Vec<&'static str> = ShellCmd::ALL
                        .iter()
                        .copied()
                        .filter(|c| !self.is_shell_cmd_visible(*c))
                        .map(ShellCmd::leader)
                        .collect();
                    let entries: Vec<WhichKeyEntry> = which_key_for_leader(prefix)
                        .into_iter()
                        .filter(|e| {
                            let full = if prefix.is_empty() {
                                e.key.clone()
                            } else {
                                format!("{} {}", prefix.join(" "), e.key)
                            };
                            !hidden_leaders.iter().any(|h| *h == full)
                        })
                        .collect();
                    let lbl = if prefix.is_empty() {
                        "SPC".into()
                    } else {
                        format!("SPC {}", prefix.join(" "))
                    };
                    root = root.child(
                        div()
                            .absolute()
                            .bottom(px(26.0))
                            .left_0()
                            .right_0()
                            .child(SableWhichKey::new(lbl, entries)),
                    );
                }
                PendingUiChord::LocalLeader(_) => {
                    let entries: Vec<WhichKeyEntry> = self
                        .app
                        .local_keymap(self.screen)
                        .entries()
                        .iter()
                        .map(|b| WhichKeyEntry {
                            key: b.key.to_string(),
                            label: b.label.to_owned(),
                            group: false,
                        })
                        .collect();
                    root = root.child(
                        div()
                            .absolute()
                            .bottom(px(26.0))
                            .left_0()
                            .right_0()
                            .child(SableWhichKey::new(",", entries)),
                    );
                }
                PendingUiChord::HintVerb => {
                    root = root.child(
                        div()
                            .absolute()
                            .bottom(px(26.0))
                            .left_0()
                            .right_0()
                            .child(SableWhichKey::new(";", hint_verb_entries())),
                    );
                }
                PendingUiChord::ScrollOrFoldZ => {
                    root = root.child(
                        div()
                            .absolute()
                            .bottom(px(26.0))
                            .left_0()
                            .right_0()
                            .child(SableWhichKey::new("z", z_chord_entries())),
                    );
                }
                _ => {}
            }
        }
        root
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum ShellControlRequest {
    State,
    Digest { budget: Option<usize> },
    Keys { seq: String },
    WaitFrame,
    Quit,
}

#[derive(Debug, Serialize)]
struct ShellControlResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<ShellObservation>,
}

/// Generic `--control-sock` Unix-socket server for ANY `ModalShell<A: ModalApp>`.
pub fn spawn_shell_control_server<A: ModalApp>(
    sock_path: PathBuf,
    view: Entity<ModalShell<A>>,
    window_handle: AnyWindowHandle,
    cx: &mut App,
) -> std::io::Result<()> {
    if sock_path.exists() {
        let _ = std::fs::remove_file(&sock_path);
    }
    let listener = UnixListener::bind(&sock_path)?;
    let (req_tx, req_rx) =
        async_channel::unbounded::<(ShellControlRequest, mpsc::SyncSender<ShellControlResponse>)>();

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let Ok(mut writer) = stream.try_clone() else {
                continue;
            };
            let reader = BufReader::new(stream);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let resp = match serde_json::from_str::<ShellControlRequest>(trimmed) {
                    Ok(req) => {
                        let (tx, rx) = mpsc::sync_channel(1);
                        if req_tx.send_blocking((req, tx)).is_err() {
                            ShellControlResponse {
                                ok: false,
                                error: Some("shell closed".into()),
                                digest: None,
                                state: None,
                            }
                        } else {
                            rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| {
                                ShellControlResponse {
                                    ok: false,
                                    error: Some("control request timed out".into()),
                                    digest: None,
                                    state: None,
                                }
                            })
                        }
                    }
                    Err(e) => ShellControlResponse {
                        ok: false,
                        error: Some(format!("invalid json: {e}")),
                        digest: None,
                        state: None,
                    },
                };
                if let Ok(encoded) = serde_json::to_string(&resp) {
                    let _ = writeln!(writer, "{encoded}");
                    let _ = writer.flush();
                }
            }
        }
    });

    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok((req, reply_tx)) = req_rx.recv().await {
            let resp = handle_shell_control(req, &view, window_handle, cx).await;
            let _ = reply_tx.send(resp);
        }
        let _ = std::fs::remove_file(&sock_path);
    })
    .detach();
    Ok(())
}

async fn wait_shell_frame(window_handle: AnyWindowHandle, cx: &mut AsyncApp) {
    let (tx, rx) = async_channel::bounded::<()>(1);
    if cx
        .update_window(window_handle, |_, w, _| {
            w.on_next_frame(move |_, _| {
                let _ = tx.try_send(());
            });
            w.refresh();
        })
        .is_err()
    {
        return;
    }
    for _ in 0..25 {
        if rx.try_recv().is_ok() {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

async fn handle_shell_control<A: ModalApp>(
    req: ShellControlRequest,
    view: &Entity<ModalShell<A>>,
    window_handle: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> ShellControlResponse {
    let obs_now = |cx: &mut AsyncApp| {
        cx.update_window(window_handle, |_, w, cx| view.read(cx).observe(Some(w), cx))
            .map_err(|e| format!("{e}"))
    };
    match req {
        ShellControlRequest::State => match obs_now(cx) {
            Ok(s) => ShellControlResponse {
                ok: true,
                error: None,
                digest: None,
                state: Some(s),
            },
            Err(e) => ShellControlResponse {
                ok: false,
                error: Some(e),
                digest: None,
                state: None,
            },
        },
        ShellControlRequest::Digest { budget } => match obs_now(cx) {
            Ok(s) => ShellControlResponse {
                ok: true,
                error: None,
                digest: Some(format_bounded_digest(&s, budget.unwrap_or(2000))),
                state: None,
            },
            Err(e) => ShellControlResponse {
                ok: false,
                error: Some(e),
                digest: None,
                state: None,
            },
        },
        ShellControlRequest::WaitFrame => {
            wait_shell_frame(window_handle, cx).await;
            match obs_now(cx) {
                Ok(s) => ShellControlResponse {
                    ok: true,
                    error: None,
                    digest: None,
                    state: Some(s),
                },
                Err(e) => ShellControlResponse {
                    ok: false,
                    error: Some(e),
                    digest: None,
                    state: None,
                },
            }
        }
        ShellControlRequest::Keys { seq } => {
            let keys = match parse_key_sequence(&seq) {
                Ok(k) => k,
                Err(e) => {
                    return ShellControlResponse {
                        ok: false,
                        error: Some(e),
                        digest: None,
                        state: None,
                    };
                }
            };
            for ks in keys {
                if let Err(e) = cx.update_window(window_handle, |_, w, cx| {
                    w.dispatch_keystroke(ks, cx);
                }) {
                    return ShellControlResponse {
                        ok: false,
                        error: Some(format!("{e}")),
                        digest: None,
                        state: None,
                    };
                }
                wait_shell_frame(window_handle, cx).await;
            }
            wait_shell_frame(window_handle, cx).await;
            match obs_now(cx) {
                Ok(s) => ShellControlResponse {
                    ok: true,
                    error: None,
                    digest: None,
                    state: Some(s),
                },
                Err(e) => ShellControlResponse {
                    ok: false,
                    error: Some(e),
                    digest: None,
                    state: None,
                },
            }
        }
        ShellControlRequest::Quit => {
            let _ = cx.update_window(window_handle, |_, w, _| w.remove_window());
            ShellControlResponse {
                ok: true,
                error: None,
                digest: None,
                state: None,
            }
        }
    }
}

/// Window, theme and control-socket boot configuration parsed from CLI flags for `sable::run_app`.
#[derive(Clone, Debug)]
pub struct BootOptions {
    pub app_id: String,
    /// The themes the app starts with. Register an app's own themes here before `run_app`.
    pub themes: ThemeSet,
    /// Directories of theme files loaded over `themes` at launch.
    pub theme_dirs: Vec<PathBuf>,
    /// The mode set at launch, after `theme_dirs` load.
    pub theme_mode: Option<ThemeMode>,
    /// The theme shown at launch, selected after `theme_mode` applies.
    pub theme: Option<String>,
    pub no_focus: bool,
    pub show_ux_toggles: bool,
    pub control_sock: Option<PathBuf>,
    pub initial_screen_slug: Option<String>,
    pub width_px: f32,
    pub height_px: f32,
}

impl BootOptions {
    /// Reads `--dark`, `--light`, `--theme=<name>`, `--theme-dir=<path>`, `--no-focus`,
    /// `--control-sock=<path>` and `--screen=<slug>`. The last `--dark` or `--light` sets the
    /// mode, and the last `--theme` overrides it with that theme's appearance. Theme files load
    /// from `$XDG_CONFIG_HOME/sable/themes`, then `$XDG_CONFIG_HOME/<app_id>/themes`, then each
    /// `--theme-dir`.
    pub fn from_args(app_id: impl Into<String>) -> Self {
        let app_id: String = app_id.into();
        let args: Vec<String> = std::env::args().collect();
        let theme_mode = args.iter().rev().find_map(|a| match a.as_str() {
            "--dark" => Some(ThemeMode::Dark),
            "--light" => Some(ThemeMode::Light),
            _ => None,
        });
        let theme = args
            .iter()
            .rev()
            .find_map(|a| a.strip_prefix("--theme="))
            .map(str::to_owned);
        let theme_dirs = config_home()
            .map(|config| theme_dirs_under(&config, &app_id))
            .unwrap_or_default()
            .into_iter()
            .chain(
                args.iter()
                    .filter_map(|a| a.strip_prefix("--theme-dir="))
                    .map(PathBuf::from),
            )
            .collect();
        let no_focus = args.iter().any(|a| a == "--no-focus");
        let show_ux_toggles = args.iter().any(|a| a == "--ux-toggles");
        let control_sock = args
            .iter()
            .find_map(|a| a.strip_prefix("--control-sock="))
            .map(PathBuf::from);
        let initial_screen_slug = args
            .iter()
            .find_map(|a| a.strip_prefix("--screen="))
            .map(str::to_owned);
        Self {
            app_id,
            themes: ThemeSet::builtin(),
            theme_dirs,
            theme_mode,
            theme,
            no_focus,
            show_ux_toggles,
            control_sock,
            initial_screen_slug,
            width_px: 1240.0,
            height_px: 800.0,
        }
    }

    /// Loads `theme_dirs` over `themes`, then applies `theme_mode` and `theme`, with a warning
    /// for each theme file skipped and for a `theme` no file defines.
    pub fn load_themes(&self) -> (ThemeSet, Vec<String>) {
        let mut set = self.themes.clone();
        let mut warnings: Vec<String> = self
            .theme_dirs
            .iter()
            .flat_map(|dir| load_theme_dir(&mut set, dir))
            .map(|(path, e)| format!("skipped theme file {}: {e}", path.display()))
            .collect();
        if let Some(mode) = self.theme_mode {
            set.set_mode(mode);
        }
        if let Some(name) = &self.theme
            && set.select(name).is_none()
        {
            warnings.push(format!("no theme named `{name}`"));
        }
        (set, warnings)
    }
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

fn theme_dirs_under(config: &Path, app_id: &str) -> Vec<PathBuf> {
    let shared = config.join("sable").join("themes");
    let own = config.join(app_id).join("themes");
    if own == shared {
        vec![shared]
    } else {
        vec![shared, own]
    }
}

fn theme_status(cx: &App) -> String {
    format!("Theme -> {}", cx.theme().name)
}

/// Launches any `ModalApp + Default` inside `ModalShell<A>` with zero direct `gpui` dependency
/// required in the application crate.
#[cfg(feature = "platform")]
pub fn run_app<A: ModalApp + Default + 'static>(opts: BootOptions) {
    run_app_with(A::default(), opts);
}

/// Launches a pre-constructed `ModalApp` value inside `ModalShell<A>` so applications can pass
/// CLI-resolved configuration without requiring `Default`.
#[cfg(feature = "platform")]
pub fn run_app_with<A: ModalApp + 'static>(app: A, opts: BootOptions) {
    use gpui::{Bounds, QuitMode, TaskExt as _, WindowBounds, WindowOptions, size};
    use gpui_platform::application;

    let (themes, warnings) = opts.load_themes();
    for warning in warnings {
        eprintln!("sable: {warning}");
    }
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            crate::theme::install(cx, themes);
            let bounds = Bounds::centered(None, size(px(opts.width_px), px(opts.height_px)), cx);
            let win_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some(opts.app_id.clone()),
                focus: !opts.no_focus,
                ..Default::default()
            };
            let sock = opts.control_sock.clone();
            let slug = opts.initial_screen_slug.clone();
            let show_ux_toggles = opts.show_ux_toggles;

            cx.open_window(win_opts, move |window, cx| {
                let view = cx.new(|cx| {
                    let mut shell = ModalShell::new(app, Some(window), cx);
                    shell.set_show_ux_toggles(show_ux_toggles);
                    if let Some(ref wanted) = slug
                        && let Some(spec) = shell
                            .app
                            .screens()
                            .into_iter()
                            .find(|s| s.slug.eq_ignore_ascii_case(wanted))
                    {
                        shell.switch_screen(spec.id, cx);
                    }
                    shell
                });
                if let Some(sock_path) = sock.clone()
                    && let Err(err) = spawn_shell_control_server(
                        sock_path,
                        view.clone(),
                        window.window_handle(),
                        cx,
                    )
                {
                    eprintln!("failed to start sable control server: {err}");
                }
                view
            })
            .detach_and_log_err(cx);
            if !opts.no_focus {
                cx.activate(true);
            }
        });
}
