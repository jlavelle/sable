//! Generic `ModalShell<A: ModalApp>` runtime: single `FocusHandle`, sole paint-phase IME
//! Insert text path, epoch-stamped `BoundsBook`, unified `LayerStack` holding
//! `OverlaySpec<ShellOrAppMsg<A::Msg>>` with exactly-once terminal `Msg`, unified H/V
//! `SplitLayout` + `RESIZE` mode, full-layer bounds and frame-error checks, and generic
//! `--control-sock` automation server.

use std::{
    any::Any,
    cell::Cell,
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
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

use crate::scale::{self, logical, px, stroke};
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, AsyncApp, ClipboardEntry, ClipboardItem,
    Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, Keystroke, ParentElement, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Task, WeakEntity, Window, deferred, div, point,
    prelude::FluentBuilder as _,
};
use sable_core::{
    core::{
        BindingSpec, DEFAULT_HINT_KEYS, Dir2D, EmbeddedVimSubmode, HintAction, HintSession,
        HintStepOutcome, ModalMode, PendingUiChord, Rect2D, SearchMatch, ShellCmd, UxConfig,
        WhichKeyEntry, hint_verb_entries, leader_entries, sable_match, spatial_neighbor_in_pane,
        spatial_neighbor_with_want, universal_leader_bindings, universal_leader_groups,
        z_chord_entries,
    },
    history::{Change, ChangeScope, Entry, History, Place},
    shell::{
        FocusSnapshot, LayerStack, PaneId, RowPart, ScrollAlign, SelectionSet, SplitAxis,
        SplitLayout, SplitSlot, TableSort, complete_ex_commands, compute_align_offset_y,
        compute_reveal_offset_y, is_rect_visible_in_clip,
    },
    toast::{MAX_VISIBLE_TOASTS, ToastCard, ToastTone, select_visible_toasts},
    yank::SableTone,
};
use serde::{Deserialize, Serialize};
use vim_engine_rs::registers::{SharedRegisterStore, memory_register_store};

use crate::{
    driver::parse_key_sequence,
    framework::{
        ButtonStyle, CaptureKey, CaptureObservation, CaptureSpec, ClipboardImage, CommandBar,
        ConfirmOption, ConfirmSpec, ContentScrollInfo, ControlId, CustomModalSpec, DrawerSpec,
        Fold, FrameError, GroupOption, LeaderBinding, LocalBinding, ModalApp, MountedScroll,
        OverlayId, OverlaySpec, PickerEntry, PickerSpec, RegisteredControl, SCROLL_EDGE_EPS_PX,
        SableElement, ScreenSpec, ShellCtx, ShellEffect, ShellObservation, ShellOrAppMsg,
        ShellRenderEnv, TableScrollInfo, UiFrame, YankPayload, YankSelectionHook, YankSpec,
        content_clip_id, content_scroll_id_from_clip, format_bounded_digest, names_row,
    },
    primitives::{
        SableAppShell, SableBadge, SableButton, SableCluster, SableCode, SableKbd, SableStatusbar,
        SableSwitch, SableToolbar, SableWhichKey,
    },
    scroll_bar::ScrollBar,
    target::{BoundsBook, HintOverlay, TargetKind, probe_named_region, probe_only, probe_target},
    theme::{ThemeExt as _, ThemeMode, ThemeSet, load_theme_dir, overlay_shadow},
    vim_input::{VimInputState, VimKeyOutcome, read_unnamed_register, yank_into_shared_store},
};

#[path = "command_menu.rs"]
mod command_menu;
#[path = "feedback.rs"]
mod feedback;
#[cfg(test)]
#[path = "search_tests.rs"]
mod search_tests;

#[path = "values.rs"]
mod values;
use values::{Editable, Repeat, Restored};

#[path = "waiting_key.rs"]
mod waiting_key;
use waiting_key::{PALETTE, WaitingKey};

#[path = "selection.rs"]
pub(crate) mod selection;
use selection::{SidewaysBar, ZoomHold};

const CONFIRM_SUMMARY: &str = "confirm:summary";
/// After this long without a key, the user has seen what changed.
const TYPING_PAUSE: Duration = Duration::from_millis(700);
const TARGET_CHANGED: &str = "Target changed · command cancelled";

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
    CommandMenu { bar: String, initial: String },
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
            Self::CommandMenu { .. } => "Menu",
            Self::Help { .. } => "Help",
        }
    }
}

type VimFields = HashMap<String, Entity<VimInputState>>;

type ShellPick<Msg> = PickerEntry<ShellOrAppMsg<Msg>>;

impl<Msg> PickerSpec<ShellOrAppMsg<Msg>> {
    fn overlay_matches(&self, query: &str) -> Vec<(&ShellPick<Msg>, Vec<usize>)> {
        if !matches!(self.on_dismiss, ShellOrAppMsg::ShellCommand(_)) {
            return self.filter(query);
        }
        // Match IDs and shortcuts independently of the label. Joining
        // "win-equalize" to "Equalize H & V splits" also matched "queue".
        self.filter_with_alias(query, |entry, q| {
            if let Some(slug) = entry.key.strip_prefix("screen:") {
                return sable_match(slug, q).or_else(|| sable_match(&entry.label, q));
            }
            let keys = ["local:", "leader:"]
                .iter()
                .find_map(|kind| entry.key.strip_prefix(kind));
            sable_match(keys.unwrap_or(&entry.key), q)
        })
    }
}

#[derive(Clone, Debug)]
struct ActiveOverlayBody<Msg: Clone + 'static> {
    spec: ActiveOverlaySpec<Msg>,
    opening: bool,
    vim_fields: VimFields,
    picker_query: String,
    picker_selected: usize,
    // The highlighted item left the list. Nothing is chosen until the
    // reader moves, so an Enter on its way cannot pick a neighbor.
    picker_lost: bool,
    // The action to return to when the layer above closes, and its label.
    covered_action: Option<(ControlId, String)>,
    replaced_below: bool,
    unread_change: bool,
    // Undo in a dialog must not reach past it to the page underneath.
    scope: ChangeScope,
    last_field: String,
    panel_scroll: ScrollHandle,
}

struct RangeEnds {
    table: &'static str,
    anchor: String,
    cursor: String,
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

enum FormStep {
    Tab {
        origin: String,
        index: usize,
        backwards: bool,
    },
    Submit,
    /// Take the change of a field back, or make it again, once the row with
    /// the field is drawn.
    Restore {
        control: String,
        again: bool,
    },
    Type,
    Visit(FieldVisit),
}

#[derive(Clone, Copy)]
struct FieldVisit {
    backwards: bool,
    is_problem: bool,
}

struct PendingFocus {
    layer: Option<OverlayId>,
    id: String,
    column: Option<(PaneId, String)>,
}

struct PendingField {
    id: String,
    layer: Option<OverlayId>,
    click: Option<gpui::Point<gpui::Pixels>>,
    insert: bool,
}

// A requested result can move when text rewraps. Once the user changes
// position, preserve that new reading position instead.
struct RegionReveal {
    id: Rc<str>,
    align: ScrollAlign,
    exact: bool,
    position: Option<RevealPosition>,
}

struct RevealPosition {
    area: String,
    offset: f32,
    focus: String,
}

#[derive(PartialEq)]
enum SectionKey {
    Table(&'static str),
    Area(usize),
    Loose(usize),
}

#[derive(PartialEq)]
enum PressTarget {
    Surface(&'static str, Option<OverlayId>, Option<ControlId>),
    KeyPanel,
    Expired,
}

struct BoundHint<M> {
    label: String,
    action: Option<M>,
}

pub struct ModalShell<A: ModalApp> {
    pub app: A,
    focus_handle: FocusHandle,
    pub ux: UxConfig,
    pub mode: ModalMode,
    command_navigated: bool,
    pending_local: Option<Vec<LocalBinding<ShellOrAppMsg<A::Msg>>>>,
    pending_leader: Vec<LeaderBinding<ShellOrAppMsg<A::Msg>>>,
    waiting_key: Option<WaitingKey<A::Screen, A::Msg>>,
    /// What the waiting key was pressed on is gone, so the next key is taken.
    key_lost: bool,
    /// Ends the claim of an interrupted gesture on the next key.
    gesture_pause: Option<Task<()>>,
    hints: HashMap<(String, Option<String>), BoundHint<A::Msg>>,
    interrupted_hint: Option<HintSession<String>>,
    pub screen: A::Screen,
    pub previous_screen: A::Screen,
    screens: Vec<ScreenSpec<A::Screen>>,
    screen_focus: HashMap<A::Screen, FocusSnapshot>,
    pub active_pane: PaneId,
    pub focused_id: String,
    pub want_x: Option<f32>,
    pub want_y: Option<f32>,
    pub active_region: String,
    last_columns: HashMap<A::Screen, HashMap<PaneId, String>>,
    pane_focus: HashMap<A::Screen, HashMap<PaneId, String>>,
    // The pane a pane key left, and the key that leads back to it.
    pane_origin: Option<(Dir2D, PaneId)>,
    replaced_action: Option<(ControlId, String)>,
    // An update replaced the dialog. An Enter already on its way was meant
    // for the old one and must not drop a draft or change the new record.
    unread_change: bool,
    delivering: bool,
    part: RowPart,
    pub editing_cell: Option<(&'static str, String)>,
    overlays: LayerStack<OverlayId, ActiveOverlayBody<A::Msg>>,
    pub splits: SplitLayout,
    pub maximized: bool,
    pub show_sidebar: bool,
    pub show_aside: bool,
    show_bottom: HashMap<A::Screen, bool>,
    pub register_store: SharedRegisterStore,
    pub bounds_book: BoundsBook,
    controls: Vec<RegisteredControl<A::Msg>>,
    command_bars: Vec<CommandBar<A::Msg>>,
    last_rendered_visual_ids: Vec<String>,
    range_table: Option<&'static str>,
    last_focused_index: std::cell::Cell<usize>,
    last_caret_line: std::cell::Cell<Option<f32>>,
    frame_errors: Vec<FrameError>,
    runtime_invariant_errors: Vec<String>,
    table_selections: HashMap<&'static str, SelectionSet>,
    history: History,
    dialogs_opened: u64,
    last_range: Option<RangeEnds>,
    range_prefix: Option<char>,
    last_change: Option<Repeat>,
    /// `cc` opened the editor, so `.` can type the same text elsewhere.
    retyping: bool,
    /// A value sent to the app since the last layout.
    unsettled: Option<(Place, String)>,
    table_sorts: HashMap<&'static str, TableSort>,
    table_filters: HashMap<&'static str, String>,
    // Keep commands with a table across overlay dismissal or zero rows,
    // until a row appears or the user chooses another target.
    return_table: Option<&'static str>,
    table_scrolls: HashMap<&'static str, ScrollHandle>,
    content_scrolls: HashMap<String, ScrollHandle>,
    logs: HashMap<String, crate::framework::LogState>,
    display_scale: f32,
    active_content_scrolls: Vec<MountedScroll>,
    explicit_end: Option<String>,
    table_row_order: HashMap<&'static str, Rc<[String]>>,
    table_yank_hooks: HashMap<&'static str, YankSelectionHook>,
    vim_fields: VimFields,
    pending_vim_field: Option<PendingField>,
    // The field the app last reopened and the draft it held on entry.
    correction: Option<(String, String)>,
    empty_filter_escape: Option<&'static str>,
    search_match: SearchMatch,
    pending_focus: Option<PendingFocus>,
    filter_origin: Option<(&'static str, String)>,
    refiltered: Option<&'static str>,
    restored_row: Option<String>,
    restored_rows: Vec<String>,
    current_rows: HashMap<&'static str, String>,
    // The app removed an editor mid-sentence. Text still arriving was meant
    // for it and must not run as commands.
    lost_typing: Option<Task<()>>,
    /// The field left the view on its own while the user typed in it.
    field_gone: Rc<Cell<bool>>,
    left_field: Option<String>,
    /// A key is being handled, so what it leads to is no surprise.
    in_key: bool,
    /// A command given while typing can take the field away in this frame.
    commanded: bool,
    range_count: Option<usize>,
    /// The range behind a pending `,`, or `None` inside when it broke.
    range_behind: Option<Option<usize>>,
    split_requested: Option<PaneId>,
    search_scroll: Option<(Entity<VimInputState>, usize)>,
    pending_step: Option<FormStep>,
    /// Keys act on the outcome of a step, so they wait for it.
    step_waits: bool,
    waiting_keys: VecDeque<Keystroke>,
    replays_keys: bool,
    last_field: String,
    focus_restored: bool,
    focus_detached: bool,
    region_reveal: Option<RegionReveal>,
    cell_editor: Entity<VimInputState>,
    pub status_msg: String,
    // The status asks for a second click. The next press answers it.
    click_again: bool,
    /// The status is about the zoom, which can change in any mode.
    zoom_status: bool,
    zoom_hold: ZoomHold,
    status_marks: Option<&'static str>,
    status_expiry: Option<Task<()>>,
    feedback: Option<feedback::Feedback>,
    reading: Option<selection::Reading>,
    text_drag: Option<selection::Drag>,
    press_target: PressTarget,
    // Where a press took the pointer out of an editor. Saving the draft can
    // move the button before the release.
    press_left_field: Option<(gpui::Point<gpui::Pixels>, Option<String>)>,
    pressed_action: Option<(ControlId, A::Msg)>,
    // The press saved a field. The button's message has to include it.
    press_saved: bool,
    pending_press: Option<String>,
    cancelled_press: bool,
    // Saving a field can shrink the dialog under a press made inside it.
    press_outside: bool,
    block_repeats: bool,
    /// The key being handled is a repeat of a held one.
    held: bool,
    pub last_search: String,
    /// Where `last_search` was typed. None for a dialog.
    search_screen: Option<A::Screen>,
    search_origin_focus: Option<FocusSnapshot>,
    // A held worker has no entry. Its app wants it, but no thread runs.
    subscriptions: HashMap<String, Option<ActiveSubscription>>,
    hold_workers: bool,
    capture_suspended: bool,
    capture_scroll_target: Option<String>,
    last_capture_id: Option<String>,
    show_ux_toggles: bool,
    /// What the desktop calls the window when the app has no title for it.
    default_title: String,
    title: Option<String>,
    window: Option<gpui::AnyWindowHandle>,
    window_active: bool,
    _activation_sub: Option<gpui::Subscription>,
    opened_urls: Vec<String>,
}

impl<A: ModalApp> Focusable for ModalShell<A> {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn confirm_options<Msg>(spec: &ConfirmSpec<Msg>) -> HashMap<String, GroupOption> {
    let mut found = HashMap::new();
    for option in &spec.options {
        if let ConfirmOption::Choice {
            id,
            selected,
            choices,
            ..
        } = option
        {
            for (label, _) in choices {
                let option = GroupOption {
                    group: id.clone(),
                    selected: label == selected,
                };
                found.insert(format!("{id}:{label}"), option);
            }
        }
    }
    found
}

const FIELD_GONE: &str = "The field you were typing in is gone. Press Esc to go on.";
const PAGE_COMMANDS_WAIT: &str = "Page commands wait until you close this";

impl<A: ModalApp> ModalShell<A> {
    pub fn new(app: A, window: Option<&mut Window>, cx: &mut Context<Self>) -> Self {
        Self::build(app, window, cx, false)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn with_held_workers(app: A, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(app, Some(window), cx, true)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn run_workers(&mut self, cx: &mut Context<Self>) {
        self.hold_workers = false;
        self.subscriptions.retain(|_, worker| worker.is_some());
        self.reconcile_subscriptions(cx);
    }

    fn build(
        app: A,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
        hold_workers: bool,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let own_window = window.as_ref().map(|window| window.window_handle());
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
        let first_slug = screens[0].slug;
        let mut show_bottom = HashMap::new();
        for sc in &screens {
            show_bottom.insert(sc.id, sc.default_bottom_open);
        }
        let register_store = memory_register_store();
        let field_gone = Rc::<Cell<bool>>::default();
        let cell_editor = VimInputState::single_line("", register_store.clone());
        let cell_editor = cx.new(|_| cell_editor.held_by(&field_gone));
        let mut shell = Self {
            app,
            focus_handle,
            ux: UxConfig::default(),
            mode: ModalMode::quiescent(),
            command_navigated: false,
            pending_local: None,
            pending_leader: Vec::new(),
            waiting_key: None,
            key_lost: false,
            gesture_pause: None,
            hints: HashMap::new(),
            interrupted_hint: None,
            screen: first_screen,
            previous_screen: first_screen,
            screens,
            screen_focus: HashMap::new(),
            active_pane: PaneId::Main,
            focused_id: String::new(),
            want_x: None,
            want_y: None,
            active_region: "region:main".into(),
            last_columns: HashMap::new(),
            pane_focus: HashMap::new(),
            pane_origin: None,
            replaced_action: None,
            unread_change: false,
            delivering: false,
            part: RowPart::Whole,
            editing_cell: None,
            overlays: LayerStack::new(),
            splits: SplitLayout::default(),
            maximized: false,
            show_sidebar: true,
            show_aside: true,
            show_bottom,
            register_store,
            bounds_book: BoundsBook::new(),
            controls: Vec::new(),
            command_bars: Vec::new(),
            last_rendered_visual_ids: Vec::new(),
            range_table: None,
            last_caret_line: Default::default(),
            last_focused_index: std::cell::Cell::new(0),
            frame_errors: Vec::new(),
            runtime_invariant_errors: Vec::new(),
            table_selections: HashMap::new(),
            history: History::default(),
            dialogs_opened: 0,
            last_range: None,
            range_prefix: None,
            last_change: None,
            retyping: false,
            unsettled: None,
            table_sorts: HashMap::new(),
            table_filters: HashMap::new(),
            return_table: None,
            table_scrolls: HashMap::new(),
            content_scrolls: HashMap::new(),
            logs: HashMap::new(),
            display_scale: 1.,
            active_content_scrolls: Vec::new(),
            explicit_end: None,
            table_row_order: HashMap::new(),
            table_yank_hooks: HashMap::new(),
            vim_fields: HashMap::new(),
            pending_vim_field: None,
            correction: None,
            empty_filter_escape: None,
            search_match: SearchMatch::default(),
            pending_focus: None,
            filter_origin: None,
            refiltered: None,
            restored_row: None,
            restored_rows: Vec::new(),
            current_rows: HashMap::new(),
            lost_typing: None,
            field_gone,
            left_field: None,
            in_key: false,
            commanded: false,
            range_count: None,
            range_behind: None,
            split_requested: None,
            search_scroll: None,
            pending_step: None,
            step_waits: false,
            waiting_keys: VecDeque::new(),
            replays_keys: false,
            last_field: String::new(),
            focus_restored: false,
            focus_detached: false,
            region_reveal: None,
            cell_editor,
            status_msg: String::new(),
            click_again: false,
            zoom_status: false,
            zoom_hold: ZoomHold::default(),
            status_marks: None,
            status_expiry: None,
            feedback: None,
            reading: None,
            text_drag: None,
            // Some hosts deliver a multi-click count on the first text press.
            // No controls or overlay have been pressed on this screen yet.
            press_target: PressTarget::Surface(first_slug, None, None),
            press_left_field: None,
            pressed_action: None,
            press_saved: false,
            pending_press: None,
            cancelled_press: false,
            press_outside: false,
            block_repeats: false,
            held: false,
            last_search: String::new(),
            search_screen: None,
            search_origin_focus: None,
            subscriptions: HashMap::new(),
            hold_workers,
            capture_suspended: false,
            capture_scroll_target: None,
            last_capture_id: None,
            show_ux_toggles: false,
            default_title: String::new(),
            title: None,
            window: own_window,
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

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn control_stops(&self) -> impl Iterator<Item = &str> {
        self.controls
            .iter()
            .filter(|c| c.row_table().is_none())
            .map(|c| c.id.as_str())
    }

    /// The controls inside rows, each with the ID of its row.
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn controls_in_rows(&self) -> impl Iterator<Item = (String, String)> {
        self.controls.iter().filter_map(|c| {
            let home = c.inside.as_ref()?;
            Some((home.row.to_string(), c.id.as_str().to_owned()))
        })
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn focused_stop_id(&self) -> String {
        self.focused_control().map_or_else(String::new, |c| {
            let first = c
                .row_table()
                .and_then(|table| self.controls.iter().find(|c| c.table_id == Some(table)));
            first.unwrap_or(c).id.as_str().to_owned()
        })
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn shown_placeholder(&self, id: &str, cx: &App) -> Option<String> {
        let field = self.active_fields().get(id)?.read(cx);
        field.shown_placeholder().map(|text| text.to_string())
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn focus_stop_at(&mut self, id: &str, cx: &mut Context<Self>) {
        self.set_focus_id(id.to_owned(), cx);
    }

    pub fn opened_urls(&self) -> &[String] {
        &self.opened_urls
    }

    fn has_capture(&self) -> bool {
        self.app.capture(self.screen).is_some()
    }

    pub(crate) fn has_tabs(&self) -> bool {
        self.screens.len() > 1 || self.app.has_tab()
    }

    fn is_shell_cmd_visible(&self, cmd: ShellCmd) -> bool {
        if cmd.is_ux_toggle() && !self.show_ux_toggles {
            return false;
        }
        if !self.overlays.is_empty() && cmd.acts_on_page() {
            return false;
        }
        if cmd.changes_screen() && !self.has_tabs() {
            return false;
        }
        match cmd {
            ShellCmd::ResumeCapture => self.has_capture(),
            ShellCmd::View2 | ShellCmd::ViewNext | ShellCmd::ViewPrev | ShellCmd::TabLast => {
                self.screens.len() >= 2
            }
            ShellCmd::View3 => self.screens.len() >= 3,
            _ => true,
        }
    }

    pub fn app(&self) -> &A {
        &self.app
    }

    /// Audits active controls for yank policy integrity:
    /// - No control labeled "Yank" or "Copy" may opt out with NavigationOnly.
    /// - Rows and branches must have non-empty payloads. Fields carry their exact value.
    pub fn yank_audit_violations(&self) -> Vec<String> {
        let mut errs = Vec::new();
        for ctrl in self.controls.iter().filter(|ctrl| ctrl.drawn) {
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
                Some(_) => {
                    if ctrl.invalid_yank() {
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

    // Enabling an optional pane only asks the app to provide it. The app
    // can return None, in which case there is no split to resize.
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn overlay_heading(&self) -> Option<String> {
        Some(match &self.overlays.top()?.spec.spec {
            ActiveOverlaySpec::Confirm(spec) => spec.title.clone(),
            ActiveOverlaySpec::Drawer(spec) => spec.title.clone(),
            ActiveOverlaySpec::Picker(spec) => spec.title.clone(),
            ActiveOverlaySpec::CustomModal(spec) => match &spec.subtitle {
                Some(subtitle) => format!("{}\n{subtitle}", spec.title),
                None => spec.title.clone(),
            },
            other => other.label().to_owned(),
        })
    }

    fn pane_mounted(&self, pane: PaneId) -> bool {
        !self.maximized && self.bounds_book.get(pane.region_target_id()).is_some()
    }

    fn split_slots(sidebar: bool, inspector: bool, bottom: bool) -> Vec<SplitSlot> {
        [
            sidebar.then_some(SplitSlot::Sidebar),
            inspector.then_some(SplitSlot::Aside),
            bottom.then_some(SplitSlot::Bottom),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub fn visible_split_slots(&self) -> Vec<SplitSlot> {
        Self::split_slots(
            self.show_sidebar && self.pane_mounted(PaneId::Sidebar),
            self.show_aside && self.pane_mounted(PaneId::Inspector),
            self.is_bottom_visible() && self.pane_mounted(PaneId::Bottom),
        )
    }

    fn snapshot_focus(&self) -> FocusSnapshot {
        FocusSnapshot {
            target_id: self.focused_id.clone(),
            pane: self.active_pane,
            region: self.active_region.clone(),
            want_x: self.want_x,
            want_y: self.want_y,
            part: self.part,
            return_table: self.row_destination(),
            row: self.focused_row().map(|(_, key)| key.to_owned()),
            rows: self
                .focused_row()
                .and_then(|(table, _)| self.table_row_order.get(table))
                .map(|rows| rows.to_vec())
                .unwrap_or_default(),
        }
    }

    /// The row under the focus, or the one around the focused control.
    fn focused_row(&self) -> Option<(&'static str, &str)> {
        let control = self.focused_control()?;
        if let Some(home) = &control.inside {
            let row = &self.controls[self.focused_row_control()?];
            return Some((home.table, row.table_row_key.as_deref()?));
        }
        Some((control.table_id?, control.table_row_key.as_deref()?))
    }

    /// The scroll area behind a clip, of a table or of other content.
    fn clip_scroll(&self, clip: &str) -> Option<&ScrollHandle> {
        clip.strip_prefix("clip:table:").map_or_else(
            || {
                let content = content_scroll_id_from_clip(clip)?;
                self.content_scrolls.get(content)
            },
            |table| self.table_scrolls.get(table),
        )
    }

    fn remember_row(&mut self) {
        // A search preview is not a choice until Enter accepts it.
        if !matches!(self.mode, ModalMode::Search { .. })
            && let Some((table, key)) = self.focused_row()
        {
            let key = key.to_owned();
            self.current_rows.insert(table, key);
        }
    }

    // A toolbar button takes focus from the row it is about to act on.
    fn current_rows(&self) -> HashMap<&'static str, String> {
        let focused = self.focused_row().map(|(t, key)| (t, key.to_owned()));
        self.current_rows
            .clone()
            .into_iter()
            .chain(focused)
            .filter(|(table, key)| {
                self.table_row_order
                    .get(table)
                    .is_some_and(|rows| rows.contains(key))
            })
            .collect()
    }

    /// The focus, and the one that waits below a dialog.
    fn stops(&self) -> [Option<String>; 2] {
        let covered = self.overlays.frames().first().map(|frame| {
            let saved = &frame.saved_focus;
            saved.part.id_in(&saved.target_id)
        });
        [Some(self.focus_stop()), covered]
    }

    fn following(&self) -> HashSet<String> {
        let stops = self.stops();
        let searches = matches!(self.mode, ModalMode::Search { .. });
        let selects = searches || self.reading.is_some() || self.range_anchor().is_some();
        let follows = |(id, log): (&String, &crate::framework::LogState)| {
            let Some(table) = id.strip_prefix("clip:table:") else {
                let mounted = self.active_content_scrolls.iter().any(|s| s.id == *id);
                let handle = self.content_scrolls.get(id).filter(|_| mounted)?;
                return log.follows(None, false, handle).then(|| id.to_owned());
            };
            log.tail.as_ref()?;
            self.table_row_order.get(table)?;
            let stop = stops.iter().flatten();
            let row = stop
                .filter_map(|stop| Some((log.row_key(table, stop)?, stop)))
                .next();
            let in_control = row.is_some_and(|(_, stop)| log.inside.contains_key(stop));
            let handle = self.table_scrolls.get(table)?;
            log.follows(row.map(|(key, _)| key), selects || in_control, handle)
                .then(|| table.to_owned())
        };
        self.logs.iter().filter_map(follows).collect()
    }

    fn tail_of(&mut self, table: &str) -> Option<&mut crate::tail::Tail> {
        self.logs
            .get_mut(&format!("clip:table:{table}"))?
            .tail
            .as_mut()
    }

    fn log_of(&self, table: &str) -> Option<&crate::framework::LogState> {
        self.logs.get(&format!("clip:table:{table}"))
    }

    fn reveal_row(
        &mut self,
        table: &'static str,
        key: String,
        align: ScrollAlign,
        cx: &mut Context<Self>,
    ) {
        // This table can be in a view that is not drawn yet. The frame that
        // shows the row takes the focus along then. Here it moves only for
        // the keys that come before that frame.
        let focused = self.focused_row().filter(|(own, _)| *own == table);
        let is_read = self.reading.is_some() && self.log_of(table).is_some_and(|log| log.is_read);
        if is_read || focused.is_some() && !self.can_focus_control() {
            return;
        }
        let row = format!("{table}:row:{key}");
        if focused.is_some_and(|(_, own)| own != key)
            && self.pending_focus.is_none()
            && self.locate(&row).is_some()
        {
            self.cancel_step();
            self.set_focus_id_no_reveal(row);
        }
        let rows = self.table_row_order.get(table);
        if rows.is_some_and(|rows| rows.contains(&key)) {
            self.current_rows.insert(table, key.clone());
        }
        let handle = self.table_scrolls.entry(table).or_default();
        let log = self.logs.entry(format!("clip:table:{table}")).or_default();
        log.asks_for_end = false;
        log.asks_for_top = false;
        log.yields = false;
        log.window.borrow_mut().ask_for(key, align, handle);
        cx.notify();
    }

    /// Take the focus along to the rows that the app asked for, also the one
    /// that waits below a dialog. Returns whether the focus is on another row
    /// than the one shown, and whether it moved.
    fn bring_focus(&mut self) -> (bool, bool) {
        let brought = |(clip, log): (&String, &mut crate::framework::LogState)| {
            let ended = log.brings.take();
            let key = log.window.borrow_mut().take_new().or(ended)?;
            Some((clip.clone(), key, std::mem::take(&mut log.yields)))
        };
        let brought: Vec<_> = self.logs.iter_mut().filter_map(brought).collect();
        let (mut stays, mut moved) = (false, false);
        for (clip, key, yields) in brought {
            let Some(table) = clip.strip_prefix("clip:table:") else {
                continue;
            };
            let log = &self.logs[&clip];
            let elsewhere = |stop: &str| log.row_key(table, stop).is_some_and(|own| own != key);
            let row = format!("{table}:row:{key}");
            for saved in self.overlays.returns_mut() {
                if elsewhere(&saved.target_id) {
                    saved.target_id.clone_from(&row);
                    saved.part = RowPart::Whole;
                }
            }
            if !elsewhere(&self.focused_id) {
                continue;
            }
            if yields || !self.can_focus_control() {
                // An end stays in view for someone who types above it.
                stays |= yields || self.logs[&clip].window.borrow().is_revealing();
                self.end_reveal(&clip);
            } else {
                self.set_focus_id_no_reveal(row);
                moved = true;
            }
        }
        (stays, moved)
    }

    /// The first row takes the focus from one that the top doesn't show.
    fn focus_top(&mut self, table: &str, takes_focus: bool) -> bool {
        let clip = format!("clip:table:{table}");
        let first = self
            .table_row_order
            .get(table)
            .and_then(|rows| rows.first());
        let (Some(log), Some(first)) = (self.logs.get(&clip), first) else {
            return false;
        };
        let book = &self.bounds_book;
        let handle = &self.table_scrolls[table];
        let moved = book.scrolled_since_paint(&clip, handle);
        let view = book.get_clip(&clip);
        let hidden = |stop: &str| {
            let rect = book.get(stop).map(|rect| Rect2D {
                y: rect.y + moved,
                ..rect
            });
            log.row_key(table, stop).is_some()
                && view.is_some_and(|view| {
                    rect.is_none_or(|rect| !is_rect_visible_in_clip(rect, view))
                })
        };
        let row = format!("{table}:row:{first}");
        for saved in self.overlays.returns_mut() {
            if hidden(&saved.target_id) {
                saved.target_id.clone_from(&row);
                saved.part = RowPart::Whole;
            }
        }
        let moves = takes_focus
            && self.reading.is_none()
            && !matches!(self.mode, ModalMode::VimEdit { .. })
            && !self.mode.in_command()
            && hidden(&self.focused_id);
        if moves {
            self.set_focus_id_no_reveal(self.stop_on_arrival(&row));
        }
        moves
    }

    /// Bring the focus along to the top of the tables that this frame
    /// scrolled there, once it is laid out. Returns whether the focus is in
    /// one of them.
    fn settle_tops(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let focused = self.focused_control().and_then(|c| c.row_table());
        let mut holds_focus = false;
        for (clip, log) in &mut self.logs {
            log.asks_for_end = false;
            let asks = std::mem::take(&mut log.asks_for_top);
            let takes_focus = !std::mem::take(&mut log.yields);
            let table = clip.strip_prefix("clip:table:").filter(|_| asks);
            let Some((&table, _)) =
                table.and_then(|table| self.table_row_order.get_key_value(table))
            else {
                continue;
            };
            holds_focus |= takes_focus && focused == Some(table);
            let entity = cx.entity().downgrade();
            window.defer(cx, move |_, cx| {
                let _ = entity.update(cx, |shell, cx| {
                    if shell.focus_top(table, takes_focus) {
                        cx.notify();
                    }
                });
            });
        }
        holds_focus
    }

    /// The rows that this view shows for the app are the current ones of
    /// their tables.
    fn settle_reveals(&mut self) {
        for (clip, log) in &self.logs {
            let mut window = log.window.borrow_mut();
            let table = clip.strip_prefix("clip:table:");
            let mounted = table.and_then(|table| self.table_row_order.get_key_value(table));
            if let Some(key) = window.settle_reveal()
                && let Some((table, _)) = mounted
            {
                self.current_rows.insert(table, key.to_owned());
            }
        }
    }

    /// The area around a table that shows a row for the app can scroll too.
    fn reveal_rows_around(&self, window: &mut Window, cx: &mut Context<Self>) {
        for (clip, log) in &self.logs {
            let row = log.window.borrow().revealed_row().map(str::to_owned);
            let around = self.bounds_book.clip_parent(clip);
            let table = clip.strip_prefix("clip:table:");
            if let (Some(row), Some(table), true) = (row, table, around.is_some()) {
                let row = format!("{table}:row:{row}");
                let entity = cx.entity().downgrade();
                window.defer(cx, move |_, cx| {
                    let _ = entity.update(cx, |shell, cx| {
                        if let Some(rect) = shell.bounds_book.get(&row) {
                            shell.scroll_clips(around, rect, None);
                            cx.notify();
                        }
                    });
                });
            }
        }
    }

    /// A row that is taller than the view can have its place while the
    /// focused control in it is out of view.
    fn show_control_after_reveal(&self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        window.defer(cx, move |_, cx| {
            let _ = entity.update(cx, |shell, cx| {
                shell.reveal_focused_in_scroll(cx);
                cx.notify();
            });
        });
    }

    fn end_reveal(&self, clip: &str) {
        if let Some(log) = self.logs.get(clip) {
            log.window.borrow_mut().end_reveal();
        }
    }

    /// Where a move to this control from outside its table goes instead: to
    /// the row that the app showed there last.
    fn entry_beside(&self, id: &str) -> Option<String> {
        let table = self.control_named(id)?.row_table()?;
        let own = self.focused_control().and_then(|c| c.row_table());
        let log = self.log_of(table).filter(|_| own != Some(table))?;
        let row = format!("{table}:row:{}", log.window.borrow().entry.as_ref()?);
        self.control_named(&row).map(|row| row.id.to_string())
    }

    fn arrive_at(&mut self, id: &str) {
        // A search preview is not a choice until Enter accepts it.
        if matches!(self.mode, ModalMode::Search { .. }) {
            return;
        }
        let control = self.controls.iter().find(|c| c.id.as_str() == id);
        let place = control.and_then(|c| {
            let table = c.row_table()?;
            let row = match &c.inside {
                Some(home) => home.row.strip_prefix(table)?.strip_prefix(":row:")?,
                None => c.table_row_key.as_ref()?,
            };
            Some((table, row.to_owned()))
        });
        if let Some((table, row)) = place
            && let Some(tail) = self.tail_of(table)
        {
            tail.arrive(&row);
        }
    }

    /// Remember which row of each list has the focus, whoever moved it.
    fn settle_tails(&mut self) {
        if matches!(self.mode, ModalMode::Search { .. }) {
            return;
        }
        let stops = self.stops();
        for (id, log) in &mut self.logs {
            let table = id.strip_prefix("clip:table:");
            let Some(table) = table.filter(|table| {
                let rows = self.table_row_order.get(table);
                log.tail.is_some() && rows.is_some_and(|rows| !rows.is_empty())
            }) else {
                continue;
            };
            let mut rows = stops
                .iter()
                .flatten()
                .filter_map(|stop| log.row_key(table, stop));
            let row = rows.next().map(str::to_owned);
            if let Some(tail) = &mut log.tail {
                tail.settle(row);
            }
        }
    }

    fn way_into(&self, table: &str) -> Option<&RegisteredControl<A::Msg>> {
        let log = self.log_of(table)?;
        let window = log.window.borrow();
        let tail = || log.tail.as_ref()?.way_in();
        let id = format!("{table}:row:{}", window.entry.as_deref().or_else(tail)?);
        self.controls.iter().find(|c| c.id.as_str() == id)
    }

    fn restore_focus(&mut self, snap: FocusSnapshot) {
        // Layout can finish changing underneath an overlay. Reveal the saved
        // row once on return, even if its scroll bounds are now stable.
        self.focus_restored = true;
        self.unread_change = false;
        self.focused_id = snap.target_id;
        if let Some(top) = self.overlays.top_mut() {
            let covered = top.spec.covered_action.take();
            if std::mem::take(&mut top.spec.replaced_below) {
                self.replaced_action = covered;
            }
            self.unread_change = std::mem::take(&mut top.spec.unread_change);
        }
        self.active_pane = snap.pane;
        self.active_region = snap.region;
        self.want_x = snap.want_x;
        self.want_y = snap.want_y;
        self.part = snap.part;
        self.return_table = snap.return_table;
        self.restored_row = snap.row;
        self.restored_rows = snap.rows;
    }

    fn selection_snapshot(&self) -> HashMap<&'static str, crate::framework::TableSelection> {
        use crate::framework::TableSelection;
        self.table_row_order
            .iter()
            .map(|(&table, order)| {
                let selection = self
                    .table_selections
                    .get(table)
                    .map(|marks| TableSelection::project(marks, order))
                    .unwrap_or_default();
                (table, selection)
            })
            .collect()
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
            if self.hold_workers {
                self.subscriptions.insert(key, None);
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
                            shell.deliver_app_msg(msg, cx);
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
            });
            self.subscriptions.insert(
                key,
                Some(ActiveSubscription {
                    _task: task,
                    rx: rx_guard,
                    cancelled,
                }),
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
        if !self.delivering {
            self.history.forget_values();
        }
        self.commanded |= self.in_key && matches!(self.mode, ModalMode::VimEdit { .. });
        self.dispatch_from_value(msg, cx);
    }

    /// A message from a switch or choice, which leaves the fields around it
    /// on the same record.
    fn dispatch_from_value(&mut self, msg: A::Msg, cx: &mut Context<Self>) {
        let could_undo = self.app.on_undo().is_some();
        let could_redo = self.app.on_redo().is_some();
        let scope = self.change_scope();
        if self.replay_app_msg(msg, cx) || !could_undo && self.app.on_undo().is_some() {
            self.history.record(scope, Change::App);
        } else if !could_redo && self.app.on_redo().is_some() {
            self.history.app_can_redo();
        }
    }

    /// Updates the app without adding to the history. True when the app
    /// said that it recorded a change.
    fn replay_app_msg(&mut self, msg: A::Msg, cx: &mut Context<Self>) -> bool {
        let mut ctx = ShellCtx::with_snapshot(
            self.selection_snapshot(),
            self.current_rows(),
            self.following(),
            self.focus_stop(),
            self.window_active,
        );
        self.app.update(msg, &mut ctx);
        self.end_wait_for_key(cx);
        let recorded = ctx.recorded_change();
        for effect in ctx.drain_effects() {
            #[cfg(any(test, feature = "testkit"))]
            crate::key_log::effect(&effect);
            self.apply_effect(effect, cx);
        }
        self.reconcile_subscriptions(cx);
        self.sync_capture_state();
        cx.notify();
        recorded
    }

    // A reply that arrives under a dialog belongs to the page below it.
    fn change_scope(&self) -> ChangeScope {
        match self.overlays.top() {
            Some(top) if !self.delivering => top.spec.scope,
            _ => ChangeScope::Page(self.current_screen_spec().slug),
        }
    }

    fn dialog_scope(&mut self) -> ChangeScope {
        self.dialogs_opened += 1;
        ChangeScope::Dialog(self.dialogs_opened)
    }

    /// True when it changed something.
    fn step_history(&mut self, again: bool, waits: bool, cx: &mut Context<Self>) -> bool {
        if again {
            self.redo(waits, cx)
        } else {
            self.undo(waits, cx)
        }
    }

    /// With `waits`, a field in a row that is not drawn is drawn first.
    fn undo(&mut self, waits: bool, cx: &mut Context<Self>) -> bool {
        let scope = self.change_scope();
        let is_urgent = self.overlays.is_empty() && self.app.undoes_first();
        if let Some(msg) = self.app.on_undo().filter(|_| is_urgent) {
            let change = Change::App;
            let entry = self.history.take_app_undo(scope);
            self.replay_app_msg(msg, cx);
            self.history
                .undone(entry.unwrap_or(Entry { scope, change }));
            return true;
        }
        while let Some(entry) = self.history.take_undo(scope) {
            let applied = match &entry.change {
                Change::Marks {
                    table,
                    added,
                    removed,
                } => self.restore_marks(table, removed, added),
                Change::Value { place, .. } if waits && self.is_out_of_sight(place) => {
                    let control = place.control.clone();
                    self.history.redone(entry);
                    self.await_field(control, false, cx);
                    return false;
                }
                Change::Value {
                    place,
                    before,
                    after,
                } => match self.restore_value(place, after, before, cx) {
                    Restored::Done => true,
                    Restored::AlreadyBack => false,
                    Restored::Refused => return false,
                },
                Change::App => match self.app.on_undo() {
                    Some(msg) => {
                        self.replay_app_msg(msg, cx);
                        true
                    }
                    None => false,
                },
            };
            if applied {
                self.history.undone(entry);
                return true;
            }
        }
        if !self.overlays.is_empty() {
            self.set_status("Nothing to undo in this dialog".into());
        } else if let Some(msg) = self.app.on_undo() {
            self.replay_app_msg(msg, cx);
            let change = Change::App;
            self.history.undone(Entry { scope, change });
            return true;
        } else {
            self.set_status("Nothing to undo".into());
        }
        false
    }

    fn redo(&mut self, waits: bool, cx: &mut Context<Self>) -> bool {
        let scope = self.change_scope();
        while let Some(entry) = self.history.take_redo(scope) {
            let applied = match &entry.change {
                Change::Marks {
                    table,
                    added,
                    removed,
                } => self.restore_marks(table, added, removed),
                Change::Value { place, .. } if waits && self.is_out_of_sight(place) => {
                    let control = place.control.clone();
                    self.history.undone(entry);
                    self.await_field(control, true, cx);
                    return false;
                }
                Change::Value {
                    place,
                    before,
                    after,
                } => match self.restore_value(place, before, after, cx) {
                    Restored::Done => true,
                    Restored::AlreadyBack => false,
                    Restored::Refused => return false,
                },
                Change::App => match self.app.on_redo() {
                    Some(msg) => {
                        self.replay_app_msg(msg, cx);
                        true
                    }
                    None => false,
                },
            };
            if applied {
                self.history.redone(entry);
                return true;
            }
        }
        if !self.overlays.is_empty() {
            self.set_status("Nothing to redo in this dialog".into());
        } else if let Some(msg) = self.app.on_redo().filter(|_| !self.history.superseded()) {
            self.replay_app_msg(msg, cx);
            let change = Change::App;
            self.history.redone(Entry { scope, change });
            return true;
        } else {
            self.set_status("Nothing to redo".into());
        }
        false
    }

    fn await_field(&mut self, control: String, again: bool, cx: &mut Context<Self>) {
        self.wait_for(FormStep::Restore { control, again });
        cx.notify();
    }

    fn restore_marks(&mut self, table: &'static str, mark: &[String], unmark: &[String]) -> bool {
        let marks = self.table_selections.entry(table).or_default();
        let before = marks.sorted_ids();
        for id in unmark {
            marks.set_member(id, false, &[]);
        }
        for id in mark {
            marks.set_member(id, true, mark);
        }
        let changed = marks.sorted_ids() != before;
        if changed {
            self.show_marks(table);
        }
        changed
    }

    fn change_marks(&mut self, table: &'static str, change: impl FnOnce(&mut SelectionSet)) {
        let marks = self.table_selections.entry(table).or_default();
        let before = marks.sorted_ids();
        change(marks);
        let change = Change::marks(table, &before, &marks.sorted_ids());
        if let Some(change) = change {
            self.history.record(self.change_scope(), change);
        }
        self.show_marks(table);
    }

    /// A message that no key or click of the user asked for.
    pub(crate) fn deliver_app_msg(&mut self, msg: A::Msg, cx: &mut Context<Self>) {
        let query = self.query_place();
        self.delivering = true;
        self.dispatch_app_msg(msg, cx);
        self.delivering = false;
        if query.is_some() && query != self.query_place() {
            self.hold_typing(cx);
        }
    }

    // Where letters are going to a query instead of a text field.
    fn query_place(&self) -> Option<(&'static str, Option<OverlayId>)> {
        let top = self.overlays.top();
        let picker = top.is_some_and(|f| matches!(f.spec.spec, ActiveOverlaySpec::Picker(_)));
        let line = matches!(
            self.mode,
            ModalMode::Search { .. } | ModalMode::Command { .. }
        );
        (picker || line).then(|| (self.current_screen_spec().slug, top.map(|f| f.id.clone())))
    }

    fn dispatch_shell_or_app(&mut self, msg: ShellOrAppMsg<A::Msg>, cx: &mut Context<Self>) {
        match msg {
            ShellOrAppMsg::ShellCommand(cmd_id) => self.run_shell_command(&cmd_id, cx),
            ShellOrAppMsg::Expired(reason) => self.set_status(reason),
            ShellOrAppMsg::App(app_msg) => self.dispatch_app_msg(app_msg, cx),
        }
    }

    fn apply_effect(&mut self, effect: ShellEffect<A::Screen, A::Msg>, cx: &mut Context<Self>) {
        let Some(effect) = self.postpone(effect) else {
            return;
        };
        let align_region = matches!(effect, ShellEffect::AlignRegion(..));
        match effect {
            ShellEffect::ScrollToTop(id) => {
                if self.table_scrolls.contains_key(id.as_str()) {
                    self.scroll_table_to_top(&id, cx);
                } else {
                    self.scroll_content_to(&id, 0., cx);
                }
            }
            ShellEffect::ScrollToEnd(id) => self.scroll_to_end(&id, cx),
            ShellEffect::RevealRegion(name, align) | ShellEffect::AlignRegion(name, align) => {
                self.region_reveal = Some(RegionReveal {
                    id: format!("feedback:{name}").into(),
                    align,
                    exact: align_region,
                    position: None,
                });
            }
            ShellEffect::RevealRow(table, key, align) => self.reveal_row(table, key, align, cx),
            ShellEffect::ToggleTheme => {
                cx.toggle_theme();
                self.set_status(theme_status(cx));
            }
            ShellEffect::SwitchScreen(target) => self.switch_screen(target, cx),
            ShellEffect::PushOverlay(id, spec) => {
                self.push_internal_overlay(id, ActiveOverlaySpec::from_app(spec), cx);
            }
            ShellEffect::ReplaceOverlay(id, spec) => {
                let lifted = ActiveOverlaySpec::from_app(spec);
                if let Some(existing) = self.overlays.frames().iter().find(|o| o.id == id).cloned()
                {
                    let query = &existing.spec.picker_query;
                    let mut selected = existing.spec.picker_selected;
                    let mut lost = existing.spec.picker_lost;
                    if let (ActiveOverlaySpec::Picker(old), ActiveOverlaySpec::Picker(new)) =
                        (&existing.spec.spec, &lifted)
                        && !lost
                        && let Some((entry, _)) = old.overlay_matches(query).get(selected)
                    {
                        let now = new.overlay_matches(query);
                        if let Some(at) = now.iter().position(|(e, _)| e.key == entry.key) {
                            selected = at;
                            existing.spec.panel_scroll.scroll_to_item(at);
                        } else {
                            lost = true;
                        }
                    }
                    let drawer_changed = matches!(
                        (&existing.spec.spec, &lifted),
                        (ActiveOverlaySpec::Drawer(old), ActiveOverlaySpec::Drawer(new))
                            if old.title != new.title
                                || old.primary_action.as_ref().map(|(label, _)| label)
                                    != new.primary_action.as_ref().map(|(label, _)| label)
                    );
                    let dialog_changed = self.delivering
                        && matches!(
                            (&existing.spec.spec, &lifted),
                            (ActiveOverlaySpec::CustomModal(old), ActiveOverlaySpec::CustomModal(new))
                                if (&old.title, &old.subtitle) != (&new.title, &new.subtitle)
                        );
                    // Enter was aimed at the decision that was on screen.
                    let decision_changed = matches!(
                        (&existing.spec.spec, &lifted),
                        (ActiveOverlaySpec::Confirm(old), ActiveOverlaySpec::Confirm(new))
                            if (&old.title, &old.summary, &old.confirm_label)
                                != (&new.title, &new.summary, &new.confirm_label)
                    );
                    if decision_changed {
                        self.overlays
                            .retarget_return(&id, "confirm:accept", "confirm:cancel");
                    }
                    if drawer_changed {
                        self.overlays
                            .retarget_return(&id, "drawer:act:primary", "drawer:close");
                    }
                    if dialog_changed && let Some((action, _)) = &existing.spec.covered_action {
                        self.overlays
                            .retarget_return(&id, action.as_str(), "custom:close");
                    }
                    if self.overlays.top().is_some_and(|o| o.id == id) {
                        self.retire_press();
                        if matches!(lifted, ActiveOverlaySpec::CustomModal(_))
                            && let Some(action) = self.focused_action()
                        {
                            if dialog_changed {
                                self.fall_back_to_close(cx);
                            } else if self.delivering {
                                self.replaced_action = Some(action);
                            }
                        }
                        self.unread_change |= dialog_changed;
                        if drawer_changed && self.focused_id == "drawer:act:primary" {
                            self.set_focus_id("drawer:close".into(), cx);
                        }
                        if decision_changed && self.focused_id == "confirm:accept" {
                            self.set_focus_id("confirm:cancel".into(), cx);
                        }
                        // The same tag, title and button ID may now send a
                        // different message. Swallow any unfinished suffix.
                        if let ModalMode::Hint(session) = &mut self.mode {
                            session.items.clear();
                        }
                    }
                    let scope = if dialog_changed {
                        self.dialog_scope()
                    } else {
                        existing.spec.scope
                    };
                    self.overlays.replace(
                        &id,
                        ActiveOverlayBody {
                            spec: lifted,
                            opening: existing.spec.opening,
                            vim_fields: existing.spec.vim_fields,
                            picker_query: existing.spec.picker_query,
                            picker_selected: selected,
                            picker_lost: lost,
                            replaced_below: self.delivering
                                && existing.spec.covered_action.is_some(),
                            unread_change: existing.spec.unread_change || dialog_changed,
                            last_field: existing.spec.last_field,
                            scope,
                            covered_action: existing.spec.covered_action,
                            panel_scroll: existing.spec.panel_scroll,
                        },
                    );
                } else {
                    self.push_internal_overlay(id, lifted, cx);
                }
            }
            ShellEffect::CloseOverlay(id) => {
                if self.overlays.top().is_some_and(|o| o.id == id) {
                    self.retire_layer_input(cx);
                    // Commit while the field still owns focus. Otherwise a
                    // validation redirect can edit a namesake underneath.
                    if matches!(self.mode, ModalMode::VimEdit { .. }) {
                        self.hold_gone_field(cx);
                        self.hold_lost_typing(cx);
                        self.commit_vim_edit(None, cx);
                    }
                }
                // The callback can itself open or close a dialog.
                let was_top = self.overlays.top().is_some_and(|o| o.id == id);
                if let Some(frame) = self.overlays.remove(&id)
                    && was_top
                {
                    if self
                        .pending_vim_field
                        .take_if(|f| f.layer.as_ref() == Some(&id))
                        .is_some()
                    {
                        // The prompt to correct this field also expires.
                        self.set_status(String::new());
                    }
                    self.mode = self.rest_mode();
                    self.restore_focus(frame.saved_focus);
                }
                self.end_wait_for_key(cx);
            }
            ShellEffect::ExpireLocalCommands(reason) => self.expire_local_commands(reason),
            ShellEffect::ClearSearch => {
                let result = format!("/{} · ", self.last_search.trim());
                if self.status_msg.starts_with(&result) {
                    self.set_status(String::new());
                }
                self.last_search.clear();
            }
            ShellEffect::ClearSelection(table_id) => {
                if let Some(sel) = self.table_selections.get_mut(table_id) {
                    sel.clear();
                }
                self.history.forget_marks(table_id);
            }
            ShellEffect::Unmark(table_id, key) => {
                if let Some(marks) = self.table_selections.get_mut(table_id) {
                    marks.set_member(&key, false, &[]);
                }
                self.history.forget_mark(table_id, &key);
            }
            ShellEffect::RecordChange => {}
            ShellEffect::SetTableFilter(table_id, query) => {
                let q = query.trim();
                if !q.is_empty() || self.table_filters.contains_key(table_id) {
                    self.apply_table_filter(table_id, q);
                }
            }
            ShellEffect::FocusControl(id) => self.request_focus(id, None, cx),
            ShellEffect::FocusInColumn(pane, name, id) => {
                self.request_focus(id, Some((pane, name)), cx);
            }
            ShellEffect::TypeInField(id) => {
                self.pending_vim_field = None;
                if id != self.focused_id || !matches!(self.mode, ModalMode::VimEdit { .. }) {
                    self.note_left_field(cx);
                    if matches!(self.mode, ModalMode::VimEdit { .. })
                        && !self.commit_before_move(cx)
                    {
                        return;
                    }
                    self.defer_field(id, None);
                    // Only a status that has been painted has an expiry. It
                    // describes an earlier command, not this update.
                    if self.status_expiry.is_some() {
                        self.set_status(String::new());
                    }
                    if let Some(pending) = &mut self.pending_vim_field {
                        pending.insert = true;
                    }
                } else if !matches!(
                    self.mode,
                    ModalMode::VimEdit {
                        submode: EmbeddedVimSubmode::Insert
                    }
                ) || self
                    .active_vim_entity()
                    .is_some_and(|field| field.read(cx).replacing())
                {
                    self.start_vim_edit(Some(TYPE_AT_END), cx);
                }
            }
            ShellEffect::EnterVimField(id) => {
                self.pending_vim_field = None;
                if id != self.focused_id {
                    self.note_left_field(cx);
                }
                // Even a mounted editor still has the previous view's value.
                // Resolve the target after this update supplies its draft.
                if !matches!(self.mode, ModalMode::VimEdit { .. })
                    || (id != self.focused_id && self.commit_before_move(cx))
                {
                    self.defer_field(id, None);
                }
            }
            ShellEffect::SetBottomVisible(visible) => {
                self.split_requested = visible.then_some(PaneId::Bottom);
                self.show_bottom.insert(self.screen, visible);
                if !visible && self.active_pane == PaneId::Bottom {
                    self.hold_gone_field(cx);
                    self.exit_any_vim_edit(cx);
                    self.focused_id.clear();
                }
            }
            ShellEffect::Yank(payload) => self.yank_payload(&payload, cx),
            ShellEffect::OpenUrl(url) => {
                self.opened_urls.push(url.clone());
                cx.open_url(&url);
            }
            ShellEffect::ActivateWindow => {
                // A window that nobody sees may not draw, so don't wait for
                // its next frame.
                if let Some(window) = self.window {
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, _| window.activate_window());
                    });
                }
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
            ShellEffect::Status(msg) => self.set_status(msg),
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
        // The first focus request for the new layer must work in this
        // update, even if a selection was active on the previous screen.
        self.retire_layer_input(cx);
        self.exit_text(cx);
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
            ActiveOverlaySpec::CommandMenu { initial, .. } => initial.clone(),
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
        let covered = self.focused_action();
        if let Some(below) = self.overlays.top_mut()
            && matches!(below.spec.spec, ActiveOverlaySpec::CustomModal(_))
        {
            below.spec.covered_action = covered;
        }
        let scope = self.dialog_scope();
        let panel_scroll = ScrollHandle::new();
        if picker_selected > 0 {
            panel_scroll.scroll_to_item(picker_selected);
        }
        self.overlays.push(
            id,
            ActiveOverlayBody {
                panel_scroll,
                spec,
                opening: true,
                vim_fields: VimFields::new(),
                picker_query: String::new(),
                picker_selected,
                picker_lost: false,
                covered_action: None,
                replaced_below: false,
                unread_change: false,
                scope,
                last_field: String::new(),
            },
            saved_focus,
            initial_focus.clone(),
        );
        self.mode = self.rest_mode();
        self.remember_row();
        self.active_pane = PaneId::Overlay;
        self.active_region = "region:overlay".into();
        self.focused_id = initial_focus;
        self.unread_change = false;
        self.part = RowPart::Whole;
        self.return_table = None;
        cx.notify();
    }

    /// Dismisses top overlay by user action (Esc / q / Cancel): restores focus and emits
    /// `on_dismiss` ONCE (never also emitting confirm_msg / on_pick).
    fn dismiss_top_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(frame) = self.overlays.pop() else {
            return false;
        };
        self.retire_layer_input(cx);
        self.mode = self.rest_mode();
        self.restore_focus(frame.saved_focus);
        let dismiss_msg = match frame.spec.spec {
            ActiveOverlaySpec::Confirm(c) => Some(c.on_dismiss),
            ActiveOverlaySpec::Drawer(d) => Some(d.on_dismiss),
            ActiveOverlaySpec::Picker(p) => Some(p.on_dismiss),
            ActiveOverlaySpec::CustomModal(cm) => Some(ShellOrAppMsg::App(cm.on_dismiss)),
            ActiveOverlaySpec::Help { .. } | ActiveOverlaySpec::CommandMenu { .. } => None,
        };
        // Restore the shortcuts for the returned focus. A dismissal handler
        // may supply a more specific result, such as keeping an edited draft.
        self.set_status(String::new());
        if let Some(m) = dismiss_msg {
            self.dispatch_shell_or_app(m, cx);
        }
        self.end_wait_for_key(cx);
        cx.notify();
        true
    }

    /// Completes top overlay with an accepting terminal Msg (confirm_msg or on_pick):
    /// pops stack, restores focus, and emits ONLY `terminal_msg` (NEVER `on_dismiss`!).
    fn accept_top_overlay(&mut self, terminal_msg: ShellOrAppMsg<A::Msg>, cx: &mut Context<Self>) {
        let is_palette = self
            .overlays
            .top()
            .is_some_and(|f| f.id.as_str() == PALETTE);
        let from_app = matches!(terminal_msg, ShellOrAppMsg::App(_));
        let refused = is_palette && from_app && self.has_lost_row();
        if let Some(frame) = self.overlays.pop() {
            self.retire_layer_input(cx);
            self.mode = self.rest_mode();
            self.restore_focus(frame.saved_focus);
        }
        self.set_status(String::new());
        if refused {
            self.set_status(TARGET_CHANGED.into());
        } else {
            self.dispatch_shell_or_app(terminal_msg, cx);
        }
        self.end_wait_for_key(cx);
        cx.notify();
    }

    fn yank_payload(&mut self, payload: &YankPayload, cx: &mut App) {
        let clip = payload.as_clipboard_text();
        if clip.is_empty() {
            self.set_status("Value is empty · clipboard unchanged".into());
            return;
        }
        let summary = if clip.trim().is_empty() {
            format!("{} whitespace characters", clip.chars().count())
        } else {
            payload.status_summary()
        };
        yank_into_shared_store(&self.register_store, &clip, payload.is_linewise());
        cx.write_to_clipboard(ClipboardItem::new_string(clip));
        self.set_status(format!("Yanked {summary} into \"0"));
    }

    fn exit_any_vim_edit(&mut self, cx: &mut Context<Self>) {
        // An incoming dialog or screen change can interrupt editing without
        // a key or pointer event. Send the draft to the original field first.
        if matches!(self.mode, ModalMode::VimEdit { .. }) {
            self.hold_lost_typing(cx);
            self.commit_vim_edit(None, cx);
        }
        for ent in self.active_fields().values() {
            ent.update(cx, |s, _| s.exit_edit());
        }
        self.cell_editor.update(cx, |s, _| s.exit_edit());
        self.editing_cell = None;
    }

    fn edited(&self) -> Option<Editable<A::Msg>> {
        if !matches!(self.mode, ModalMode::VimEdit { .. }) {
            return None;
        }
        let ctrl = self.focused_control()?;
        if let Some((table, row)) = &self.editing_cell {
            if ctrl.table_id != Some(*table) || ctrl.table_row_key.as_ref() != Some(row) {
                return None;
            }
            self.editable(ctrl, self.part)
        } else {
            ctrl.field_edit.as_ref()?;
            self.editable(ctrl, RowPart::Whole)
        }
    }

    /// Keep the rest of a sentence from running as commands when its field
    /// leaves the view and nothing that the user pressed made it leave.
    fn hold_gone_field(&mut self, cx: &App) {
        if self.types_unprompted(cx) {
            self.field_gone.set(true);
        }
    }

    /// Whether the user is in the middle of typing, and what happens to the
    /// field now is not their doing.
    fn types_unprompted(&self, cx: &App) -> bool {
        let inserting = matches!(
            self.mode,
            ModalMode::VimEdit {
                submode: EmbeddedVimSubmode::Insert
            }
        );
        let field = self.active_vim_entity().filter(|_| inserting);
        let typed = field.is_some_and(|field| field.read(cx).typed);
        typed && !self.in_key && !self.commanded
    }

    /// The app moves the typing to another field. The next frame shows whether
    /// it took this one away.
    fn note_left_field(&mut self, cx: &App) {
        if self.types_unprompted(cx) {
            self.left_field = Some(self.focused_id.clone());
        }
    }

    fn hold_lost_typing(&mut self, cx: &mut Context<Self>) {
        if self.commanded {
            return;
        }
        if matches!(self.mode, ModalMode::VimEdit { .. }) || self.lost_typing.is_some() {
            self.hold_typing(cx);
        }
    }

    fn hold_typing(&mut self, cx: &mut Context<Self>) {
        let pause = cx.background_executor().timer(TYPING_PAUSE);
        self.lost_typing = Some(cx.spawn(async move |this, cx| {
            pause.await;
            let _ = this.update(cx, |shell, _| shell.lost_typing = None);
        }));
    }

    // Only a pause or a click shows that the user has noticed. Arrows, Ctrl+w
    // and Esc belong to typing as much as letters do.
    fn swallow_lost_typing(&mut self, ks: &Keystroke, cx: &mut Context<Self>) -> bool {
        let writing_note = self.feedback.as_ref().is_some_and(|f| f.active);
        if self.field_gone.get() {
            if writing_note || ks.key == "f8" {
                return false;
            }
            self.block_repeats = true;
            self.lost_typing = None;
            self.field_gone.set(ks.key != "escape");
            return true;
        }
        if self.lost_typing.is_none() {
            return false;
        }
        let function_key = ks
            .key
            .strip_prefix('f')
            .is_some_and(|n| n.parse::<u8>().is_ok());
        if writing_note || function_key || matches!(self.mode, ModalMode::VimEdit { .. }) {
            self.lost_typing = None;
            return false;
        }
        self.hold_lost_typing(cx);
        self.set_status("The screen changed while you typed · Pause to continue".into());
        true
    }

    fn finish_editor(&mut self, value: Option<String>, cx: &mut Context<Self>) -> Option<String> {
        let editor = self.active_vim_entity();
        // A worker or resize can retire an editor while the user types.
        // Never turn the last letter into a navigation command.
        self.block_repeats = true;
        self.mode = self.rest_mode();
        self.editing_cell = None;
        editor.and_then(|entity| {
            entity.update(cx, |field, _| {
                field.exit_edit();
                (!field.superseded()).then(|| value.unwrap_or_else(|| field.display_value()))
            })
        })
    }

    // Deliver the edit before a pointer action replaces the focused id.
    fn commit_vim_edit(&mut self, value: Option<String>, cx: &mut Context<Self>) {
        let target = self.edited();
        if let Some(value) = self.finish_editor(value, cx)
            && let Some(target) = target
        {
            self.note_typed(&target, &value);
            self.store(target, value, cx);
        }
        self.retyping = false;
        cx.notify();
    }

    // A validation callback can deliberately re-enter the field or open
    // a dialog. The gesture which triggered it must not also send the form.
    fn commit_before_move(&mut self, cx: &mut Context<Self>) -> bool {
        let origin = self.focused_id.clone();
        let screen = self.screen;
        let layer = self.overlays.top().map(|f| f.id.clone());
        self.commit_vim_edit(None, cx);
        // Closing the pane that held the field leaves focus empty. Only a
        // different control is a redirect.
        (self.can_focus_control() || matches!(self.mode, ModalMode::Capture))
            && (self.focused_id == origin || self.focused_id.is_empty())
            && self.screen == screen
            && self.overlays.top().map(|f| f.id.clone()) == layer
            && self.pending_focus.is_none()
            && self.pending_vim_field.is_none()
    }

    // Cancel, Close and the backdrop abandon the form, so a correction
    // requested by its last commit has nothing left to correct. A decision
    // opened by that commit still needs an answer.
    fn commit_before_dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let layer = self.overlays.top().map(|f| f.id.clone());
        self.commit_vim_edit(None, cx);
        if self.overlays.top().map(|f| f.id.clone()) != layer {
            return false;
        }
        self.pending_vim_field = None;
        self.pending_focus = None;
        true
    }

    fn dismisses_at(&self, x: f32, y: f32) -> bool {
        self.overlays
            .top()
            .is_some_and(|f| matches!(f.spec.spec, ActiveOverlaySpec::CustomModal(_)))
            && match self.control_at(x, y) {
                Some(control) => control.kind == TargetKind::ModalDismiss,
                None => self.on_backdrop(x, y),
            }
    }

    fn on_backdrop(&self, x: f32, y: f32) -> bool {
        self.bounds_book
            .get("region:overlay")
            .is_some_and(|r| x < r.x || x >= r.right() || y < r.y || y >= r.bottom())
    }

    // Selecting text can overshoot the edge of a dialog. That drag must not
    // discard the form, so both ends of the click have to be outside.
    fn click_backdrop(&mut self, event: &gpui::ClickEvent, cx: &mut Context<Self>) {
        let outside = |p: gpui::Point<gpui::Pixels>| self.on_backdrop(logical(p.x), logical(p.y));
        let dismiss = match event {
            gpui::ClickEvent::Mouse(click) => self.press_outside && outside(click.up.position),
            _ => outside(event.position()),
        };
        if dismiss {
            self.dismiss_top_overlay(cx);
        }
    }

    // Validation can reopen a field in Vim Normal. If the user then
    // changes nothing, Esc must still lead out of the form, even if two
    // fields reopen each other.
    fn leave_field_on_escape(&mut self, cx: &mut Context<Self>) {
        let field = self.focused_id.clone();
        let unchanged = self.correction.take().is_some_and(|(id, draft)| {
            id == field
                && self
                    .active_vim_entity()
                    .is_some_and(|e| e.read(cx).display_value() == draft)
        });
        self.commit_vim_edit(None, cx);
        if unchanged {
            self.pending_vim_field = None;
        }
    }

    fn control_at(&self, x: f32, y: f32) -> Option<&RegisteredControl<A::Msg>> {
        let mut hits = self
            .active_controls()
            .filter(|c| self.bounds_book.covers(c.id.as_str(), x, y));
        let first = hits.next()?;
        // A press on a control in a row belongs to the control.
        let inner = hits
            .find(|c| c.inside.is_some())
            .filter(|_| first.table_row_key.is_some());
        Some(inner.unwrap_or(first))
    }

    // A release, a double-click or a key repeat belongs to the control
    // that received the original press. Shell-owned overlay buttons can
    // have identical IDs and coordinates across unrelated decisions.
    fn retire_press(&mut self) {
        self.block_repeats = true;
        self.press_target = PressTarget::Expired;
        self.pressed_action = None;
        self.cancelled_press = true;
    }

    // A worker can put a dialog under the last letter of a tag. Keep just
    // enough of the old session to recognize the rest of that gesture.
    fn retire_layer_input(&mut self, cx: &mut Context<Self>) {
        self.retire_press();
        if let Some(session) = self
            .mode
            .hint_session()
            .or_else(|| self.reading.as_ref()?.hints.as_ref())
            && (!session.prefix.is_empty() || !session.action.is_persistent())
        {
            self.interrupted_hint = Some(session.clone());
        }
        self.cover_waiting_key(cx);
        if self.key_lost || self.interrupted_hint.is_some() {
            let pause = cx.background_executor().timer(TYPING_PAUSE);
            self.gesture_pause = Some(cx.spawn(async move |this, cx| {
                pause.await;
                let _ = this.update(cx, |shell, _| {
                    shell.key_lost = false;
                    shell.interrupted_hint = None;
                });
            }));
        }
    }

    fn consume_interrupted_tag(&mut self, ks: &Keystroke) -> bool {
        let Some(mut session) = self.interrupted_hint.take() else {
            return false;
        };
        let Some(ch) = Self::printable_char(ks) else {
            return false;
        };
        match session.step_char(ch) {
            HintStepOutcome::Narrowed { .. } => self.interrupted_hint = Some(session),
            HintStepOutcome::Resolved { .. } => {}
            // A mistyped second letter would also have stayed in Hint mode.
            HintStepOutcome::InvalidKey
                if !session.prefix.is_empty() && DEFAULT_HINT_KEYS.contains(ch) => {}
            _ => return false,
        }
        self.block_repeats = true;
        self.set_status("Target changed · tag cancelled".into());
        true
    }

    fn capture_press(
        &mut self,
        event: &gpui::MouseDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lost_typing = None;
        self.field_gone.set(false);
        if event.button != gpui::MouseButton::Left {
            return;
        }
        let (x, y) = (logical(event.position.x), logical(event.position.y));
        if self.point_in_toast(x, y) {
            return;
        }
        // The next editor must never inherit the last key of a pointer's
        // previous target, even if both fields are in the same Vim mode.
        self.cancel_step();
        self.pending_focus = None;
        self.pending_press = None;
        self.press_saved = false;
        self.interrupted_hint = None;
        self.key_lost = false;
        self.block_repeats = true;
        let target = self.control_at(x, y).map(|c| c.id.clone());
        if self.feedback.is_some() {
            self.remember_click(target.as_ref().map(ControlId::as_str));
        }
        self.press_outside = self.on_backdrop(x, y);
        // A worker may start a new request under the same Stop button.
        // Keep the original message until the release, so the application
        // can validate the request ID before acting.
        self.pressed_action = target.as_ref().and_then(|id| {
            self.action_message(id.as_str())
                .map(|msg| (id.clone(), msg))
        });
        // Scrolling and actions independent of the draft leave the
        // editor in place, like a wheel gesture.
        let keep_editing = target.as_ref().is_some_and(|id| {
            self.scroll_button(id.as_str()).is_some() || self.keeps_editing(id.as_str())
        });
        let target = PressTarget::Surface(
            self.current_screen_spec().slug,
            self.overlays.top().map(|f| f.id.clone()),
            target,
        );
        // A command can appear under the pointer between presses or
        // disappear to reveal another command or selectable text.
        if event.click_count <= 1 {
            self.press_target = target;
            self.cancelled_press = false;
        } else if self.press_target != target {
            win.prevent_default();
            cx.stop_propagation();
            return;
        }
        self.region_reveal = None;
        self.cancel_keyboard_gesture(cx);
        self.press_left_field = None;
        if !keep_editing {
            let editing = matches!(self.mode, ModalMode::VimEdit { .. });
            let label = self.control_at(x, y).map(|c| c.label.clone());
            self.leave_field_on_click(event, win, cx);
            if editing && !matches!(self.mode, ModalMode::VimEdit { .. }) {
                self.press_left_field = Some((event.position, label));
                self.press_saved = true;
            }
        }
    }

    fn guard_release(
        &mut self,
        event: &gpui::MouseUpEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == gpui::MouseButton::Left && self.cancelled_press {
            win.prevent_default();
            cx.stop_propagation();
            return;
        }
        let Some((pressed, label)) = self.press_left_field.take() else {
            return;
        };
        let (dx, dy) = (event.position.x - pressed.x, event.position.y - pressed.y);
        let PressTarget::Surface(screen, overlay, Some(id)) = &self.press_target else {
            return;
        };
        if *screen != self.current_screen_spec().slug
            || overlay.as_ref() != self.overlays.top().map(|f| &f.id)
        {
            return;
        }
        let id = id.as_str().to_owned();
        let Some((kind, relabeled)) = self
            .active_controls()
            .find(|c| c.id.as_str() == id)
            .map(|c| (c.kind.clone(), label.as_ref() != Some(&c.label)))
        else {
            return;
        };
        let (x, y) = (logical(event.position.x), logical(event.position.y));
        if event.button == gpui::MouseButton::Left
            && dx.abs().max(dy.abs()) < px(4.)
            && !matches!(
                kind,
                TargetKind::VimField { .. }
                    | TargetKind::ScrollRegion { .. }
                    | TargetKind::SidewaysBar { .. }
            )
            && (relabeled || self.control_at(x, y).is_none_or(|c| c.id.as_str() != id))
        {
            win.prevent_default();
            cx.stop_propagation();
            if matches!(kind, TargetKind::CollectionRow { .. }) {
                self.set_focus_id(id, cx);
            } else {
                self.activate_pressed(id, cx);
            }
        }
    }

    fn cancel_keyboard_gesture(&mut self, cx: &mut Context<Self>) {
        if matches!(self.mode, ModalMode::VimEdit { .. })
            && let Some(field) = self.active_vim_entity()
            && field.read(cx).literal_pending()
        {
            field.update(cx, |f, _| f.cancel_literal());
            cx.notify();
        }
        // Pointer navigation abandons an uncommitted keyboard gesture.
        // Never apply a partial hint or visual range to the next control.
        if matches!(
            self.mode,
            ModalMode::Hint(_)
                | ModalMode::UiVisual { .. }
                | ModalMode::Command { .. }
                | ModalMode::Search { .. }
                | ModalMode::Resize { .. }
                | ModalMode::UiNormal {
                    pending: Some(_),
                    ..
                }
                | ModalMode::UiNormal { count: Some(_), .. }
        ) {
            self.search_origin_focus = None;
            self.set_status(String::new());
            self.mode = self.rest_mode();
            self.abandon_waiting_key();
            cx.notify();
        }
    }

    // A shortcut list describes keyboard actions. Its opaque area consumes
    // the whole click, including the next press if dismissal exposes a control.
    fn key_panel(cx: &Context<Self>) -> gpui::Div {
        div().occlude().on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|s, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                s.press_target = PressTarget::KeyPanel;
                if let Some(reading) = &mut s.reading {
                    reading.help_open = false;
                } else {
                    s.cancel_keyboard_gesture(cx);
                }
                cx.notify();
            }),
        )
    }

    fn leave_field_on_click(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != gpui::MouseButton::Left
            || !matches!(self.mode, ModalMode::VimEdit { .. })
            || self.feedback.as_ref().is_some_and(|f| f.active)
        {
            return;
        }
        let (x, y) = (logical(event.position.x), logical(event.position.y));
        if self
            .bounds_book
            .get(&self.focused_id)
            .is_some_and(|r| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
            && self.bounds_book.point_in_clip(&self.focused_id, x, y)
        {
            return;
        }
        let destination = self
            .control_at(x, y)
            .filter(|c| c.field_edit.is_some())
            .map(|c| c.id.as_str().to_owned());
        let proceed = if self.dismisses_at(x, y) {
            self.commit_before_dismiss(cx)
        } else {
            self.commit_before_move(cx)
        };
        if !proceed || destination.is_some() {
            if proceed && let Some(id) = destination {
                // The commit may remove the clicked field or populate
                // its default. Use the same fresh values as Tab.
                self.defer_field(id, Some(event.position));
            }
            self.pressed_action = None;
            self.press_target = PressTarget::Expired;
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn click_vim_field(
        &mut self,
        id: String,
        pos: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.mode, ModalMode::VimEdit { .. }) {
            self.set_status(String::new());
        }
        if id != self.focused_id
            && matches!(self.mode, ModalMode::VimEdit { .. })
            && !self.commit_before_move(cx)
        {
            return;
        }
        if let Some(field) = self.active_fields().get(&id).cloned() {
            let submode = field.update(cx, |field, _| {
                field.click_at(pos, self.ux.field_coupling);
                field.submode()
            });
            self.set_focus_id(id, cx);
            self.note_field();
            self.mode = ModalMode::VimEdit { submode };
        }
    }

    fn active_fields(&self) -> &VimFields {
        self.overlays
            .top()
            .map_or(&self.vim_fields, |layer| &layer.spec.vim_fields)
    }

    /// Whether a field changed, and whether one is new.
    // Field IDs are local to a form. Sharing a buffer across layers can
    // make the two drafts overwrite each other on every paint.
    fn sync_fields(
        fields: &mut VimFields,
        requested: Vec<(String, String, bool)>,
        registers: &SharedRegisterStore,
        held: &Rc<Cell<bool>>,
        errors: &mut Vec<FrameError>,
        cx: &mut Context<Self>,
    ) -> (bool, bool) {
        let (mut changed, mut mounted) = (false, false);
        for (id, value, multiline) in requested {
            if let Some(field) = fields.get(&id) {
                if field.read(cx).is_multiline() != multiline {
                    if field.update(cx, |s, _| s.change_kind(multiline, &value)) {
                        changed = true;
                    } else {
                        errors.push(FrameError::LinesInSingleLine(id));
                    }
                }
                field.update(cx, |s, _| s.note_app_value(&value));
                let state = field.read(cx);
                if !state.is_active_edit() && !state.shows(&value) {
                    field.update(cx, |s, _| s.set_value(&value));
                    changed = true;
                }
            } else {
                let field = if multiline {
                    VimInputState::multiline(value, 4, registers.clone()).soft_wrap(true)
                } else {
                    VimInputState::single_line(value, registers.clone())
                };
                fields.insert(id, cx.new(|_| field.held_by(held)));
                mounted = true;
            }
        }
        (changed, mounted)
    }

    pub(crate) fn active_vim_entity(&self) -> Option<Entity<VimInputState>> {
        if self.editing_cell.is_some() {
            return Some(self.cell_editor.clone());
        }
        self.active_fields().get(&self.focused_id).cloned()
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
        self.retire_layer_input(cx);
        self.exit_text(cx);
        self.hold_gone_field(cx);
        self.exit_any_vim_edit(cx);
        self.pending_vim_field = None;
        self.cancel_step();
        self.pending_focus = None;
        self.region_reveal = None;
        self.screen_focus.insert(self.screen, self.snapshot_focus());
        self.previous_screen = self.screen;
        self.screen = next;
        self.capture_suspended = false;
        self.last_capture_id = self.app.capture(next).map(|s| s.id().to_owned());
        self.mode = self.rest_mode();
        self.part = RowPart::Whole;
        self.return_table = None;
        if let Some(saved) = self.screen_focus.get(&next).cloned() {
            self.restore_focus(saved);
        } else {
            self.focused_id.clear();
            self.active_pane = PaneId::Main;
            self.active_region = "region:main".into();
        }
        self.set_status(format!("Switched to {}", self.current_screen_spec().title));
        cx.notify();
    }

    // The palette needs to distinguish a closed split from one the app
    // doesn't provide at this size. Only probe closed panes on opening the
    // palette. Discard their controls and requests without mounting them.
    fn palette_pane(&self, pane: PaneId, open: bool) -> bool {
        if self.maximized || open {
            return self.pane_mounted(pane);
        }
        let mut controls = Vec::new();
        let mut errors = Vec::new();
        let mut fields = Vec::new();
        let mut tables = Vec::new();
        let mut scrolls = Vec::new();
        let mut order = HashMap::new();
        let mut hooks = HashMap::new();
        let mut ui = UiFrame::headless(
            pane,
            &mut controls,
            &mut errors,
            &mut fields,
            &mut tables,
            &mut scrolls,
            &mut order,
            &mut hooks,
        );
        ui.viewport = self.bounds_book.viewport();
        self.app.view_pane(self.screen, pane, &mut ui).is_some()
    }

    fn open_command_palette(&mut self, cx: &mut Context<Self>) {
        let mut entries: Vec<ShellPick<A::Msg>> = Vec::new();
        let on_page = self.overlays.is_empty();
        if on_page && self.screens.len() > 1 {
            for (i, spec) in self.screens.iter().enumerate() {
                entries.push(PickerEntry {
                    key: format!("screen:{}", spec.slug),
                    label: format!("Switch to {}", spec.title),
                    meta: Some("View".into()),
                    keys_hint: Some(format!("SPC {}", i + 1)),
                    search_haystack: format!("view-{0} screen {0}", i + 1),
                    yank: YankPayload::inline(spec.slug),
                    on_pick: ShellOrAppMsg::ShellCommand(format!("screen:{}", spec.slug)),
                });
            }
        }
        let mut common = Vec::new();
        let split = !self.visible_split_slots().is_empty();
        let sidebar = self.current_screen_spec().has_sidebar
            && self.palette_pane(PaneId::Sidebar, self.show_sidebar);
        let inspector = self.palette_pane(PaneId::Inspector, self.show_aside);
        let bottom = self.palette_pane(PaneId::Bottom, self.is_bottom_visible());
        for cmd in ShellCmd::ALL.iter().copied() {
            let available = match cmd {
                _ if !self.is_shell_cmd_visible(cmd) => false,
                // Named screens above already carry their numbered shortcuts.
                ShellCmd::Palette | ShellCmd::View1 | ShellCmd::View2 | ShellCmd::View3 => false,
                ShellCmd::WinLeft
                | ShellCmd::WinRight
                | ShellCmd::WinUp
                | ShellCmd::WinDown
                | ShellCmd::WinCycle
                | ShellCmd::WinResizeMode => split,
                ShellCmd::WinMaximize => self.maximized || split,
                ShellCmd::WinEqualize => self.maximized || split || sidebar || inspector,
                ShellCmd::WinToggleSidebar => sidebar,
                ShellCmd::WinToggleAside => inspector,
                ShellCmd::WinToggleBottom => bottom,
                _ => true,
            };
            if !available {
                continue;
            }
            let entry = PickerEntry {
                key: cmd.id().into(),
                label: cmd.label().into(),
                meta: Some("Shell".into()),
                keys_hint: Some(cmd.keys()),
                search_haystack: cmd.label().to_lowercase(),
                yank: YankPayload::inline(cmd.id()),
                on_pick: ShellOrAppMsg::ShellCommand(cmd.id().into()),
            };
            // Start with safe navigation. Put the screen's actions ahead
            // of the remaining shell commands.
            if cmd == ShellCmd::SearchOpen {
                entries.push(entry);
            } else {
                common.push(entry);
            }
        }
        let local = self.app.local_keymap(self.screen);
        for lb in local.entries().iter().filter(|_| on_page) {
            entries.push(PickerEntry {
                key: format!("local:{}", lb.key),
                label: lb.label.to_owned(),
                meta: Some(self.current_screen_spec().title.to_owned()),
                keys_hint: Some(format!(", {}", lb.key)),
                search_haystack: lb.label.to_lowercase(),
                yank: YankPayload::inline(lb.label.clone()),
                on_pick: ShellOrAppMsg::App(lb.msg.clone()),
            });
        }
        if on_page {
            let scope = if self.has_tabs() {
                "All screens"
            } else {
                self.current_screen_spec().title
            };
            entries.extend(
                self.app
                    .leader_keymap()
                    .into_entries()
                    .into_iter()
                    .map(|b| PickerEntry {
                        key: format!("leader:{}", b.keys),
                        meta: Some(scope.to_owned()),
                        keys_hint: Some(format!("SPC {}", b.keys)),
                        search_haystack: b.label.to_lowercase(),
                        yank: YankPayload::inline(b.label.clone()),
                        label: b.label,
                        on_pick: ShellOrAppMsg::App(b.msg),
                    }),
            );
        }
        entries.extend(common);
        let picker = PickerSpec {
            title: "Command Palette".into(),
            placeholder: "Search commands".into(),
            active_key: None,
            entries,
            on_dismiss: ShellOrAppMsg::ShellCommand("noop".into()),
        };
        self.hold_row();
        self.push_internal_overlay(
            OverlayId::new(PALETTE),
            ActiveOverlaySpec::Picker(picker),
            cx,
        );
    }

    fn edit_command_line(&mut self, line: String) {
        if !matches!(self.mode, ModalMode::Command { .. }) {
            self.hold_row();
        }
        self.mode = ModalMode::Command { line, selected: 0 };
        self.command_navigated = false;
    }

    // Enter normally preserves a literal argument (e.g. "filter c"). Once
    // the user navigates the list, even a return to index zero is deliberate.
    fn use_completion(&self, line: &str, candidate: &str) -> bool {
        self.command_navigated
            || (!line.contains(' ') && candidate.trim() != line.trim())
            || line == candidate
    }

    fn app_ex_entries(&self, cx: &App) -> Vec<(String, String)> {
        let screens = self.screens.iter().filter(|_| self.has_tabs());
        let mut out: Vec<(String, String)> = screens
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
        if self.overlays.contains(&OverlayId::new("help")) {
            return;
        }
        self.push_internal_overlay(
            OverlayId::new("help"),
            ActiveOverlaySpec::Help {
                active_tab: "nav".into(),
            },
            cx,
        );
    }

    // A pane can be wanted but absent, because the window is too small or
    // Main is zoomed. Toggle what is on screen.
    fn toggle_split(&mut self, pane: PaneId, name: &str) -> bool {
        let open = !self.pane_mounted(pane);
        if open {
            self.maximized = false;
        }
        self.split_requested = open.then_some(pane);
        self.set_status(split_status(name, open));
        open
    }

    fn enter_resize_mode(&mut self, cx: &mut Context<Self>) {
        if !self.overlays.is_empty() {
            self.set_status("Close overlay before resizing splits".into());
            return;
        }
        if self.maximized {
            self.set_status("Restore the panes first with SPC w m".into());
            return;
        }
        let visible = self.visible_split_slots();
        if visible.is_empty() {
            self.set_status("No open panes to resize".into());
            return;
        }
        let horizontal_slot =
            SplitLayout::target_for_axis(SplitAxis::Horizontal, self.active_pane, None, &visible);
        self.mode = ModalMode::Resize { horizontal_slot };
        self.set_status(
            "RESIZE mode: </> or h/l width · j/k height · Tab cycle · = equalize · Esc done".into(),
        );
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
            self.set_status(format!("Unknown shell command: {id}"));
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
            ShellCmd::WinMaximize => {
                self.maximized = !self.maximized;
                self.set_status(
                    if self.maximized {
                        "Main pane maximized"
                    } else {
                        "Panes restored"
                    }
                    .into(),
                );
            }
            ShellCmd::WinResizeMode => self.enter_resize_mode(cx),
            ShellCmd::WinEqualize => {
                self.maximized = false;
                self.show_sidebar = true;
                self.show_aside = true;
                self.splits.reset_all();
                self.set_status("Equalized all H/V splits".into());
            }
            ShellCmd::WinToggleBottom => {
                let open = self.toggle_split(PaneId::Bottom, "Lower");
                self.show_bottom.insert(self.screen, open);
            }
            ShellCmd::WinToggleSidebar => {
                self.show_sidebar = self.toggle_split(PaneId::Sidebar, "Side");
            }
            ShellCmd::WinToggleAside => {
                self.show_aside = self.toggle_split(PaneId::Inspector, "Detail");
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
                self.remember_search_origin();
                self.mode = ModalMode::Search {
                    query: String::new(),
                };
            }
            // The app's results get `n` back before they are cleared too.
            ShellCmd::SearchClear if self.covers_results() => {
                self.set_status(format!("Cleared /{}", self.last_search.trim()));
                self.last_search.clear();
            }
            ShellCmd::SearchClear => {
                self.last_search.clear();
                self.table_filters.clear();
                self.set_status("Cleared search & filters".into());
                if let Some(msg) = self.app.on_clear_search(self.screen) {
                    self.dispatch_app_msg(msg, cx);
                }
            }
            ShellCmd::ToggleTheme => self.apply_effect(ShellEffect::ToggleTheme, cx),
            ShellCmd::ZoomIn | ShellCmd::ZoomOut | ShellCmd::ZoomNormal => self.zoom_by(cmd, cx),
            ShellCmd::UxField if self.show_ux_toggles => {
                self.ux.field_coupling = self.ux.field_coupling.cycle();
                self.set_status(format!("Axis 1 -> {}", self.ux.field_coupling.short()));
            }
            ShellCmd::UxNav if self.show_ux_toggles => {
                self.ux.nav_topology = self.ux.nav_topology.cycle();
                self.set_status(format!("Axis 2 -> {}", self.ux.nav_topology.short()));
            }
            ShellCmd::UxHint if self.show_ux_toggles => {
                self.ux.hint_semantics = self.ux.hint_semantics.cycle();
                self.set_status(format!("Axis 3 -> {}", self.ux.hint_semantics.short()));
            }
            ShellCmd::UxField | ShellCmd::UxNav | ShellCmd::UxHint => return,
            ShellCmd::ResumeCapture => {
                if self.has_capture() {
                    self.capture_suspended = false;
                    self.mode = self.rest_mode();
                    self.status_msg.clear();
                } else {
                    self.set_status("This screen has no capture mode".into());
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
        self.controls.get(self.focused_index()?)
    }

    /// Looks where the focus was found last. A frame asks many times, and a
    /// long list has thousands of controls.
    fn focused_index(&self) -> Option<usize> {
        let is_focused = |c: &RegisteredControl<A::Msg>| c.id.as_str() == self.focused_id;
        let last = self.last_focused_index.get();
        if self.controls.get(last).is_some_and(is_focused) {
            return Some(last);
        }
        let index = self.controls.iter().position(is_focused)?;
        self.last_focused_index.set(index);
        Some(index)
    }

    // Esc and transient counts must never fall back to another table.
    fn focused_table(&self) -> Option<&'static str> {
        self.focused_control()?.owning_table()
    }

    fn active_table_id(&self) -> Option<&'static str> {
        self.return_table
            .or_else(|| self.focused_table())
            .or_else(|| self.controls.iter().find_map(|c| c.table_id))
            .or_else(|| {
                // A filter can remove every row, including the one that owned
                // focus. An empty mounted table still accepts `:filter clear`.
                if self.table_row_order.len() == 1 {
                    self.table_row_order.keys().copied().next()
                } else {
                    None
                }
            })
    }

    // After popping a dialog the old controls still belong to the overlay.
    // Save the table before opening it, including a command which can
    // disappear when the last marked row is processed.
    fn row_destination(&self) -> Option<&'static str> {
        self.return_table.or_else(|| {
            self.focused_control()
                .filter(|c| c.table_col_key.is_none())
                .and_then(RegisteredControl::owning_table)
        })
    }

    /// Where the open range began, also while `,` waits for its second key.
    fn range_anchor(&self) -> Option<usize> {
        match &self.mode {
            ModalMode::UiVisual { anchor } => Some(*anchor),
            ModalMode::UiNormal {
                pending: Some(PendingUiChord::LocalLeader(_)),
                ..
            } => self.range_behind?,
            _ => None,
        }
    }

    fn current_visual_keys(&self) -> Vec<String> {
        let Some(anchor) = self.range_anchor() else {
            return Vec::new();
        };
        let Some(tid) = self.active_table_id() else {
            return Vec::new();
        };
        let rows = self.table_row_order.get(tid);
        let ends = rows
            .zip(self.focused_row_index())
            .filter(|_| self.focused_control().and_then(|c| c.table_id) == Some(tid));
        ends.map_or_else(Vec::new, |(rows, cursor)| {
            SelectionSet::effective_range(rows, anchor, cursor)
        })
    }

    fn focused_row_index(&self) -> Option<usize> {
        match self.focused_control()?.kind {
            TargetKind::CollectionRow { index } => Some(index),
            _ => None,
        }
    }

    /// The control of the row under the focus, or of the row around it.
    fn focused_row_control(&self) -> Option<usize> {
        let at = self.focused_index()?;
        let Some(home) = &self.controls[at].inside else {
            return self.controls[at].table_row_key.as_ref().map(|_| at);
        };
        // A row registers its controls after itself.
        let mut above = self.controls[..at].iter();
        above.rposition(|c| c.id.as_str() == &*home.row)
    }

    fn row_around_focus(&self) -> Option<usize> {
        match self.controls[self.focused_row_control()?].kind {
            TargetKind::CollectionRow { index } => Some(index),
            _ => None,
        }
    }

    fn next_count(count: Option<usize>, key: char) -> Option<usize> {
        let digit = key.to_digit(10)? as usize;
        (digit > 0 || count.is_some()).then(|| (count.unwrap_or(0) * 10 + digit).min(999))
    }

    fn begin_range(&mut self, cx: &mut Context<Self>) {
        self.range_count = None;
        self.range_prefix = None;
        if self.focused_row_index().is_none()
            && let Some(row) = self.focused_row_control()
        {
            self.set_focus_id(self.controls[row].id.to_string(), cx);
        }
        if let Some(index) = self.focused_row_index() {
            self.mode = ModalMode::UiVisual { anchor: index };
            self.set_status(String::new());
        }
    }

    fn range_ends(&self) -> Option<RangeEnds> {
        let anchor = self.range_anchor()?;
        let table = self.active_table_id()?;
        let anchor = self.table_row_order.get(table)?.get(anchor)?;
        Some(RangeEnds {
            table,
            anchor: anchor.clone(),
            cursor: self.focused_control()?.table_row_key.clone()?,
        })
    }

    fn end_range(&mut self) {
        self.last_range = self.range_ends().or(self.last_range.take());
        self.mode = self.rest_mode();
    }

    /// The second key of `,` in a range. A command acts on the range, which
    /// becomes marks first. Any other key leaves the range as it was.
    fn finish_range_command(
        &mut self,
        behind: Option<usize>,
        key: Option<char>,
        cx: &mut Context<Self>,
    ) {
        let range = self.current_visual_keys();
        let commands = self.pending_local.take();
        let Some(anchor) = behind else {
            self.mode = self.rest_mode();
            return;
        };
        let command = commands
            .into_iter()
            .flatten()
            .find(|command| Some(command.key) == key);
        let Some(command) = command else {
            self.mode = ModalMode::UiVisual { anchor };
            return;
        };
        let table = self.active_table_id();
        self.end_range();
        if let Some(table) = table {
            self.change_marks(table, |marks| marks.mark_range(&range));
        }
        self.set_status(String::new());
        self.run_local_command(command, cx);
    }

    fn select_range(&mut self, ends: &RangeEnds, cx: &mut Context<Self>) -> bool {
        let at = |key: &str| {
            let rows = self.table_row_order.get(ends.table)?;
            rows.iter().position(|id| id == key)
        };
        let row = self
            .active_controls()
            .find(|c| {
                c.table_id == Some(ends.table) && c.table_row_key.as_ref() == Some(&ends.cursor)
            })
            .map(|c| c.id.as_str().to_owned());
        let (Some(anchor), Some(row)) = (at(&ends.anchor), row) else {
            return false;
        };
        self.focus_row(&row, cx);
        self.begin_range(cx);
        self.mode = ModalMode::UiVisual { anchor };
        true
    }

    fn resume_range(&mut self, cx: &mut Context<Self>) {
        let resumed = self.last_range.take().is_some_and(|ends| {
            let resumed = self.select_range(&ends, cx);
            self.last_range = Some(ends);
            resumed
        });
        if !resumed {
            self.set_status("No earlier range here".into());
        }
    }

    // Like j and k, a move to another row stays on the same part of it.
    fn focus_row(&mut self, row: &str, cx: &mut Context<Self>) {
        let part = self
            .active_controls()
            .find(|c| c.id.as_str() == row)
            .filter(|c| c.parts().contains(&self.part))
            .map_or(RowPart::Whole, |_| self.part);
        self.set_focus_id(part.id_in(row), cx);
    }

    fn visit_mark(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(table) = self.focused_table() else {
            return self.ask_for_row();
        };
        let marks = self.table_selections.get(table);
        let rows: Vec<_> = self
            .active_controls()
            .filter(|c| c.table_id == Some(table))
            .filter_map(|c| Some((c.id.as_str(), c.table_row_key.as_deref()?)))
            .collect();
        let own = self.focused_row().map(|(_, key)| key);
        let at = rows.iter().position(|(_, key)| Some(*key) == own);
        let marked =
            |(_, (_, key)): &(usize, &(&str, &str))| marks.is_some_and(|marks| marks.contains(key));
        let mut found = rows.iter().enumerate().filter(marked);
        let next = if back {
            found.rfind(|(i, _)| at.is_some_and(|at| *i < at))
        } else {
            found.find(|(i, _)| at.is_none_or(|at| *i > at))
        };
        if let Some((_, (id, _))) = next {
            let id = (*id).to_owned();
            self.focus_row(&id, cx);
        } else {
            let place = if back { "above" } else { "below" };
            self.set_status(format!("No marked row {place}"));
        }
    }

    /// Whether Enter would unmark the rows of the range.
    fn range_unmarks(&self) -> bool {
        let marks = self
            .active_table_id()
            .and_then(|table| self.table_selections.get(table));
        marks.is_some_and(|marks| marks.unmarks_range(&self.current_visual_keys()))
    }

    // A worker may reorder the view between the last movement and Enter.
    // Keep the same proposal under reversal. Never add or substitute records
    // without another gesture when a filter or insertion splits the range.
    fn reconcile_range(&mut self, origin: Option<(&'static str, String)>) -> bool {
        if self.range_anchor().is_none() {
            return false;
        }
        let behind = self.range_behind.is_some();
        if let Some((table, key)) = origin
            && self.focused_control().and_then(|c| c.table_id) == Some(table)
            && let Some(anchor) = self
                .table_row_order
                .get(table)
                .and_then(|order| order.iter().position(|id| *id == key))
        {
            if behind {
                self.range_behind = Some(Some(anchor));
            } else {
                self.mode = ModalMode::UiVisual { anchor };
            }
            let next = self.current_visual_keys();
            let same_rows = || {
                let previous: HashSet<_> = self.last_rendered_visual_ids.iter().collect();
                next.len() == previous.len() && next.iter().all(|key| previous.contains(key))
            };
            if next == self.last_rendered_visual_ids || same_rows() {
                self.last_rendered_visual_ids = next;
                return false;
            }
        }
        if behind {
            // The second key was meant for the range, so it does nothing.
            self.last_range = self.range_ends().or(self.last_range.take());
            self.range_behind = Some(None);
        } else {
            self.end_range();
        }
        self.last_rendered_visual_ids.clear();
        self.set_status("Rows changed · select the range again".into());
        true
    }

    fn fall_back_to_close(&mut self, cx: &mut Context<Self>) {
        self.set_focus_id("custom:close".into(), cx);
        self.unread_change = true;
    }

    fn focus_stop(&self) -> String {
        self.part.id_in(&self.focused_id)
    }

    /// The control an ID names, and which part of it.
    pub(crate) fn locate(&self, id: &str) -> Option<(String, RowPart)> {
        let ids = || self.active_controls().map(|c| (c.id.as_str(), c.parts()));
        ids()
            .find(|(control, _)| *control == id)
            .map(|(control, _)| (control.to_owned(), RowPart::Whole))
            .or_else(|| {
                ids()
                    .find_map(|(row, parts)| Some((row.to_owned(), RowPart::find(parts, row, id)?)))
            })
    }

    fn control_named(&self, stop: &str) -> Option<&RegisteredControl<A::Msg>> {
        let (id, _) = self.locate(stop)?;
        self.controls.iter().find(|c| c.id.as_str() == id)
    }

    fn first_stop(&self, id: &str) -> String {
        self.controls
            .iter()
            .find(|c| c.id.as_str() == id)
            .map_or_else(|| id.to_owned(), |c| c.first_part().id_in(id))
    }

    /// Moving between rows of one table keeps the part. Coming from
    /// elsewhere starts at the row's first one.
    fn stop_on_arrival(&self, id: &str) -> String {
        let same_table = |table: &str| {
            [id, &self.focused_id].iter().all(|id| {
                id.strip_prefix(table)
                    .is_some_and(|rest| rest.starts_with(":row:"))
            })
        };
        let keeps = self.controls.iter().any(|c| {
            c.id.as_str() == id
                && c.parts().contains(&self.part)
                && c.table_id.is_some_and(same_table)
        });
        if keeps {
            self.part.id_in(id)
        } else {
            self.first_stop(id)
        }
    }

    fn go_to(&mut self, id: &str, cx: &mut Context<Self>) {
        let stop = self.stop_on_arrival(id);
        self.set_focus_id(stop, cx);
    }

    // Before a frame registers its controls, focus can hold the ID of a
    // part. A narrower window can also take the column under the ring.
    fn settle_part(&mut self) -> bool {
        if let Some(control) = self.focused_control() {
            let gone = self.part != RowPart::Whole && !control.parts().contains(&self.part);
            if gone {
                self.part = RowPart::Whole;
            }
            return gone;
        }
        let Some((id, part)) = self.locate(&self.focused_id) else {
            return false;
        };
        (self.focused_id, self.part) = (id, part);
        true
    }

    fn links_beside(&self) -> impl Iterator<Item = &RegisteredControl<A::Msg>> {
        let paragraph = self.focused_control().and_then(|c| c.paragraph.clone());
        self.active_controls()
            .filter(move |c| paragraph.is_some() && c.paragraph == paragraph)
    }

    fn neighboring_link(&self, forward: bool) -> Option<String> {
        let links: Vec<_> = self.links_beside().map(|c| c.id.as_str()).collect();
        let at = links.iter().position(|id| *id == self.focused_id)?;
        let next = at.checked_add_signed(if forward { 1 } else { -1 })?;
        links.get(next).map(|id| (*id).to_owned())
    }

    /// Where the ring can stand in a row: on its parts, then on the controls
    /// drawn in it.
    fn row_stops(&self, row: usize) -> Vec<String> {
        let control = &self.controls[row];
        let id = control.id.as_str();
        let parts = control.parts().iter().map(|part| part.id_in(id));
        let inner = self.controls[row + 1..].iter();
        let inner = inner
            .take_while(|c| c.inside.as_ref().is_some_and(|home| *home.row == *id))
            .filter(|c| !c.kind.is_bar());
        parts.chain(inner.map(|c| c.id.to_string())).collect()
    }

    fn stop_beside(&self, forward: bool) -> Option<String> {
        let stops = self.row_stops(self.focused_row_control()?);
        let own = self.focus_stop();
        let at = stops.iter().position(|stop| *stop == own)?;
        let next = at.checked_add_signed(if forward { 1 } else { -1 })?;
        stops.into_iter().nth(next)
    }

    fn step_part(&mut self, forward: bool, count: usize, cx: &mut Context<Self>) {
        for _ in 0..count {
            let Some(row) = self.focused_row_control() else {
                if let Some(link) = self.neighboring_link(forward) {
                    self.set_focus_id(link, cx);
                    continue;
                }
                return;
            };
            let stop = self.stop_beside(forward).or_else(|| {
                let table = self.controls[row].table_id;
                let is_row = |c: &RegisteredControl<A::Msg>| {
                    c.table_id == table && c.table_row_key.is_some()
                };
                if forward {
                    let below = self.controls[row + 1..].iter().position(is_row)?;
                    self.row_stops(row + 1 + below).into_iter().next()
                } else {
                    let above = self.controls[..row].iter().rposition(is_row)?;
                    self.row_stops(above).pop()
                }
            });
            let Some(stop) = stop else {
                return;
            };
            self.set_focus_id(stop, cx);
        }
    }

    fn go_to_edge_part(&mut self, last: bool, cx: &mut Context<Self>) {
        if let Some(bar) = self.focused_bar() {
            bar.go_to_end(last);
            cx.notify();
            return;
        }
        if let Some(row) = self.focused_row_control() {
            let stops = self.row_stops(row);
            let stop = if last { stops.last() } else { stops.first() };
            if let Some(stop) = stop.cloned() {
                self.set_focus_id(stop, cx);
            }
            return;
        }
        let link = if last {
            self.links_beside().last()
        } else {
            self.links_beside().next()
        };
        if let Some(link) = link.map(|c| c.id.as_str().to_owned()) {
            self.set_focus_id(link, cx);
        }
    }

    fn assign_focus(&mut self, id: String) -> bool {
        self.unread_change = false;
        let (id, part) = self.locate(&id).unwrap_or((id, RowPart::Whole));
        self.part = part;
        if self.focused_id != id {
            self.return_table = None;
            self.remember_row();
        }
        if let Some(c) = self.controls.iter().find(|c| c.id.as_str() == id).cloned() {
            let left = std::mem::replace(&mut self.focused_id, id);
            if left != self.focused_id {
                self.arrive_at(&self.focused_id.clone());
            }
            if self.active_pane != c.pane {
                self.pane_focus
                    .entry(self.screen)
                    .or_default()
                    .insert(self.active_pane, left);
                self.pane_origin = None;
            }
            self.active_pane = c.pane;
            self.active_region = c.region.to_string();
            if let Some(column) = self.active_region.strip_prefix("column:") {
                self.last_columns
                    .entry(self.screen)
                    .or_default()
                    .insert(c.pane, column.to_owned());
            }
            true
        } else {
            self.focused_id = id;
            false
        }
    }

    fn request_focus(
        &mut self,
        id: String,
        column: Option<(PaneId, String)>,
        cx: &mut Context<Self>,
    ) {
        self.cancel_step();
        self.pending_focus = None;
        // Before the first frame, registered controls belong to the old
        // layer. Apply the initial choice now, so a queued Enter cannot
        // accept a dialog whose caller asked to start on Cancel.
        if column.is_none()
            && let Some(layer) = self.overlays.top_mut()
            && layer.spec.opening
        {
            layer.overlay_focus.clone_from(&id);
            self.focused_id = id;
            self.part = RowPart::Whole;
            self.focus_restored = true;
            return;
        }
        if !self.can_focus_control() || (column.is_some() && !self.overlays.is_empty()) {
            return;
        }
        self.yield_places();
        if self.locate(&id).is_some() {
            self.set_focus_id(id, cx);
            if let Some((table, row)) = self.focused_row() {
                let row = row.to_owned();
                if let Some(log) = self.logs.get_mut(&format!("clip:table:{table}")) {
                    log.asks_for_top = false;
                    let rows = self.table_row_order.get(table);
                    log.asks_for_end &= rows.and_then(|rows| rows.last()) == Some(&row);
                    let mut window = log.window.borrow_mut();
                    if window.revealed_row() != Some(&row) {
                        window.end_reveal();
                    }
                }
                if let Some(tail) = self.tail_of(table) {
                    tail.ask_for(&row);
                }
            }
        } else {
            // An adaptive view can use the column to mount the destination.
            // Try once, on the same layer, after the new controls register.
            self.pending_focus = Some(PendingFocus {
                layer: self.overlays.top().map(|f| f.id.clone()),
                id,
                column,
            });
        }
    }

    /// The app says where the focus goes, after it asked for a place in a
    /// table.
    fn yield_places(&mut self) {
        for log in self.logs.values_mut() {
            let asks = log.asks_for_top || log.asks_for_end;
            log.yields = asks || log.window.borrow().is_revealing();
        }
    }

    fn wanted_controls(&self) -> Vec<String> {
        let focus = self.pending_focus.iter().map(|focus| &focus.id);
        let field = self.pending_vim_field.iter().map(|field| &field.id);
        let step = self.pending_step.iter().filter_map(|step| match step {
            FormStep::Restore { control, .. } => Some(control),
            _ => None,
        });
        focus.chain(field).chain(step).cloned().collect()
    }

    fn search_origin(&self) -> Option<String> {
        let origin = self.search_origin_focus.as_ref();
        origin.map(|origin| origin.target_id.clone())
    }

    fn looks_for_field(&self) -> bool {
        matches!(self.pending_step, Some(FormStep::Visit(_) | FormStep::Type))
    }

    fn has_undrawn_rows(&self) -> bool {
        self.active_controls()
            .any(|c| c.is_document_row && !c.drawn)
    }

    /// Whether a row that is not drawn may hold this control. The next frame
    /// draws the row when a pending step asks for the control.
    pub(super) fn may_be_undrawn(&self, control: &str) -> bool {
        self.active_controls().any(|c| {
            let key = c.table_row_key.as_ref();
            c.is_document_row && !c.drawn && key.is_some_and(|key| names_row(control, key))
        })
    }

    fn can_focus_control(&self) -> bool {
        self.mode.is_quiescent()
            && self.reading.is_none()
            && !self.feedback.as_ref().is_some_and(|f| f.active)
    }

    fn set_focus_id(&mut self, id: String, cx: &mut Context<Self>) {
        self.want_x = None;
        self.want_y = None;
        self.focus_detached = false;
        if self.assign_focus(id) {
            self.arrive_at(&self.focused_id.clone());
            self.reveal_focused_in_scroll(cx);
        }
        cx.notify();
    }

    fn set_focus_id_no_reveal(&mut self, id: String) {
        self.assign_focus(id);
        self.want_x = None;
        self.want_y = None;
    }

    fn heading_above(&self, row: &RegisteredControl<A::Msg>) -> Option<f32> {
        let log = self.logs.get(&format!("clip:table:{}", row.table_id?))?;
        log.heading_above(row.table_row_key.as_ref()?)
    }

    /// What to show of a row around the focus: all of it when it fits, else
    /// the focused control, or the line with the caret in a field that does
    /// not fit either.
    fn reveal_target(&self, cx: &App) -> Option<(&RegisteredControl<A::Msg>, Rect2D)> {
        let ctrl = self.focused_control()?;
        let rect = self.bounds_book.get(ctrl.id.as_str())?;
        if ctrl.inside.is_none() {
            return Some((ctrl, rect));
        }
        let view = ctrl.scroll_clip.as_deref();
        let view = view.and_then(|clip| self.bounds_book.get_clip(clip))?;
        let fits = |rect: &Rect2D| rect.h <= view.h - 12.;
        let row = &self.controls[self.focused_row_control()?];
        let around = self.bounds_book.get(row.id.as_str()).filter(fits);
        if let Some(around) = around {
            return Some((row, around));
        }
        let line = Some(rect).filter(|rect| !fits(rect));
        let line = line.and_then(|_| self.active_vim_entity()?.read(cx).caret_line());
        Some((ctrl, line.unwrap_or(rect)))
    }

    fn reveal_focused_in_scroll(&self, cx: &App) {
        let Some((ctrl, rect)) = self.reveal_target(cx) else {
            return;
        };
        let revealed = self.focused_row().is_some_and(|(table, row)| {
            let log = self.log_of(table);
            log.is_some_and(|log| log.window.borrow().revealed_row() == Some(row))
        });
        if revealed {
            return;
        }
        let text_top = self.focused_bar().map(|bar| bar.text_top());
        let text_top = text_top.or_else(|| Some(rect.y - self.heading_above(ctrl)?));
        self.scroll_clips(ctrl.scroll_clip.clone(), rect, text_top);
    }

    /// Scroll a clip and those around it as little as shows this place.
    fn scroll_clips(&self, mut clip_id: Option<Rc<str>>, rect: Rect2D, text_top: Option<f32>) {
        // A table can sit inside a dialog or area that also scrolls.
        let mut moved = 0.;
        while let Some(id) = clip_id {
            let handle = self.clip_scroll(&id);
            if let (Some(handle), Some(clip)) = (handle, self.bounds_book.get_clip(&id)) {
                let cur_y = logical(handle.offset().y);
                let max_y = logical(handle.max_offset().y).abs();
                // A count or a held key can move several times between frames.
                moved += self.bounds_book.scrolled_since_paint(&id, handle);
                // A bar is no use without the text that it moves, and the
                // first row of a group brings its heading.
                let top = text_top.map_or(rect.y, |top| {
                    top.max(rect.bottom() - (clip.h - 12.).max(rect.h))
                });
                if let Some(next_y) = compute_reveal_offset_y(
                    top + moved,
                    rect.bottom() + moved,
                    clip.y,
                    clip.bottom(),
                    cur_y,
                    max_y,
                    6.0,
                ) {
                    handle.set_offset(point(handle.offset().x, px(next_y)));
                    moved += next_y - cur_y;
                }
            }
            clip_id = self.bounds_book.clip_parent(&id);
        }
    }

    /// A disclosure can change the height of the region being revealed.
    /// Resolve the clip and target together after laying out the new contents.
    fn reveal_region(&mut self, id: &Rc<str>, cx: &mut Context<Self>) {
        // A key or click can arrive between render and this deferred call.
        // Even a new request for the same named block belongs to a new layout.
        let Some(mut reveal) = self.region_reveal.take_if(|r| Rc::ptr_eq(&r.id, id)) else {
            return;
        };
        let Some(clip_id) = self.bounds_book.region_clip_id(id) else {
            return;
        };
        let Some(area) = content_scroll_id_from_clip(&clip_id) else {
            return;
        };
        let (Some(rect), Some(clip), Some(handle)) = (
            self.bounds_book.named_region(id).map(|r| r.bounds),
            self.bounds_book.get_clip(&clip_id),
            self.content_scrolls.get(area),
        ) else {
            return;
        };
        let handle = handle.clone();
        let height = rect.h.min((clip.h - 12.).max(0.));
        let start = match reveal.align {
            ScrollAlign::Top => rect.y,
            ScrollAlign::Center => rect.y + (rect.h - height) / 2.,
            ScrollAlign::Bottom => rect.bottom() - height,
        };
        let current = logical(handle.offset().y);
        let max = logical(handle.max_offset().y);
        let next = if reveal.exact {
            let aligned =
                compute_align_offset_y(reveal.align, rect.y, rect.h, clip.y, clip.h, current, max);
            ((current - aligned).abs() >= SCROLL_EDGE_EPS_PX).then_some(aligned)
        } else {
            compute_reveal_offset_y(
                start,
                start + height,
                clip.y,
                clip.bottom(),
                current,
                max,
                6.,
            )
        };
        if let Some(next_y) = next {
            self.scroll_content_to(area, -next_y, cx);
        }
        reveal.position = Some(RevealPosition {
            area: area.to_owned(),
            offset: ContentScrollInfo::measure(&handle).offset_px,
            focus: self.focused_id.clone(),
        });
        self.region_reveal = Some(reveal);
    }

    // Compare offsets before GPUI clamps them for the new layout. A wheel
    // gesture can change a scroll handle without going through a shell key.
    fn region_for_layout(&mut self) -> Option<Rc<str>> {
        let reveal = self.region_reveal.as_ref()?;
        if let Some(last) = &reveal.position
            && (last.focus != self.focused_id
                || self.reading.is_some()
                || self.bounds_book.painted_region(&reveal.id).is_none()
                || self.content_scrolls.get(&last.area).is_none_or(|handle| {
                    (ContentScrollInfo::measure(handle).offset_px - last.offset).abs()
                        > SCROLL_EDGE_EPS_PX
                }))
        {
            self.region_reveal = None;
            return None;
        }
        // A scrollbar appearing after resize can narrow the text and
        // rewrap earlier blocks on a second layout at the same viewport.
        // Keep the request cancellable until that layout actually runs.
        Some(reveal.id.clone())
    }

    // Reflow should follow focus. A wheel gesture should move the viewport
    // freely, then move focus if its old control has scrolled away.
    fn track_focus_layout(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        new_focus: bool,
        held: bool,
    ) {
        if self.reading.is_some() {
            return;
        }
        let Some(control) = self.focused_control() else {
            return;
        };
        // The heading of a column stands above the rows and never scrolls.
        let own = control.scroll_clip.clone();
        let Some(clip) = own.filter(|_| control.table_col_key.is_none()) else {
            return;
        };
        let Some(handle) = self.clip_scroll(&clip).cloned() else {
            return;
        };
        let around = clip.clone();
        // Scrolling the dialog around a table moves it without a reflow.
        let place = move |shell: &Self, handle: &ScrollHandle| {
            let bounds = handle.bounds();
            let scrolled = shell.bounds_book.scrolled_around(&around);
            (
                bounds.origin.x,
                logical(bounds.origin.y) - scrolled,
                bounds.size,
            )
        };
        let row = self.focused_row_control().map(|row| &self.controls[row]);
        let row = row
            .filter(|row| row.is_document_row)
            .map(|row| row.id.clone());
        let height = move |shell: &Self| {
            let row = shell.bounds_book.get(row.as_ref()?.as_str())?;
            Some(row.h)
        };
        let prior = (place(self, &handle), handle.max_offset(), height(self));
        let in_row = control.inside.is_some();
        let in_field = in_row && matches!(self.mode, ModalMode::VimEdit { .. });
        let id = self.focused_id.clone();
        let pane = control.pane;
        let entity = cx.entity().downgrade();
        window.defer(cx, move |_, cx| {
            let _ = entity.update(cx, |shell, cx| {
                let (x, y, size) = place(shell, &handle);
                let reflow = new_focus
                    || (prior.0.0, prior.0.2) != (x, size)
                    || (prior.0.1 - y).abs() > SCROLL_EDGE_EPS_PX
                    || (!held && prior.1 != handle.max_offset())
                    || prior.2.zip(height(shell)).is_some_and(|(was, now)| {
                        let grew = now > was && (in_row || now <= logical(size.height));
                        grew || now < was && !shell.bounds_book.is_visible(&id)
                    })
                    || (in_field && shell.caret_changed_line(cx));
                if id != shell.focused_id || shell.reading.is_some() || shell.active_pane != pane {
                    return;
                }
                // A key can scroll between the frame and this call. Its own
                // frame measures the bounds that belong to the new position.
                if !reflow && shell.bounds_book.scrolled_since_paint(&clip, &handle) != 0. {
                    return;
                }
                if reflow && (!shell.focus_detached || new_focus) {
                    shell.focus_detached = false;
                    let offset = handle.offset();
                    shell.reveal_focused_in_scroll(cx);
                    if handle.offset() != offset {
                        cx.notify();
                    }
                } else if !in_field
                    && !shell.bounds_book.is_visible(&id)
                    && let Some(_clip) = shell.bounds_book.hiding_clip(&id)
                {
                    if matches!(shell.mode, ModalMode::VimEdit { .. })
                        && matches!(
                            shell.focused_control().map(|c| &c.kind),
                            Some(TargetKind::VimField { .. })
                        )
                    {
                        let offset = handle.offset();
                        shell.focus_detached = false;
                        shell.reveal_focused_in_scroll(cx);
                        if handle.offset() != offset {
                            cx.notify();
                        }
                    } else if !shell.focus_detached {
                        // Wheel scrolling preserves focus and surfaces the edge pill.
                        shell.focus_detached = true;
                        cx.notify();
                    }
                } else if shell.focus_detached && shell.focused_scroll_edge().is_none() {
                    shell.focus_detached = false;
                    cx.notify();
                }
            });
        });
    }

    fn caret_changed_line(&self, cx: &App) -> bool {
        let field = self.active_vim_entity();
        let line = field.and_then(|field| Some(field.read(cx).caret_line()?.y));
        let top = self.bounds_book.get(&self.focused_id).map(|rect| rect.y);
        let line = line.zip(top).map(|(line, top)| line - top);
        self.last_caret_line.replace(line) != line
    }

    // The toolbar has no measured region of its own.
    fn pane_bounds(&self, pane: PaneId) -> Option<Rect2D> {
        self.bounds_book.get(pane.region_target_id()).or_else(|| {
            self.controls
                .iter()
                .filter(|c| c.pane == pane)
                .filter_map(|c| self.bounds_book.get(c.id.as_str()))
                .reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect2D::new(
                        x,
                        y,
                        a.right().max(b.right()) - x,
                        a.bottom().max(b.bottom()) - y,
                    )
                })
        })
    }

    // Of the panes past this edge, the one level with the focused control.
    fn pane_beside(&self, dir: Dir2D, panes: &[PaneId]) -> Option<PaneId> {
        let from = self.pane_bounds(self.active_pane)?;
        let (x, y) = self
            .bounds_book
            .get(&self.focused_id)
            .unwrap_or(from)
            .center();
        let outside = |v: f32, lo: f32, hi: f32| (lo - v).max(v - hi).max(0.);
        let origin = self
            .pane_origin
            .and_then(|(back, pane)| (back == dir).then_some(pane));
        panes
            .iter()
            .filter(|pane| **pane != self.active_pane)
            .filter_map(|pane| {
                let to = self.pane_bounds(*pane)?;
                let gap = match dir {
                    Dir2D::Left => from.x - to.right(),
                    Dir2D::Right => to.x - from.right(),
                    Dir2D::Up => from.y - to.bottom(),
                    Dir2D::Down => to.y - from.bottom(),
                };
                let off = if dir.is_horizontal() {
                    outside(y, to.y, to.bottom())
                } else {
                    outside(x, to.x, to.right())
                };
                let off = if origin == Some(*pane) { -1. } else { off };
                (gap > -2.).then_some((*pane, off, gap))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
            .map(|(pane, ..)| pane)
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
            self.pane_beside(d, &panes)
        } else {
            let idx = panes
                .iter()
                .position(|p| *p == self.active_pane)
                .unwrap_or(0);
            Some(panes[(idx + 1) % panes.len()])
        };
        let Some(next_pane) = next_pane else {
            return;
        };
        let rows = self.current_rows();
        let last = self
            .pane_focus
            .get(&self.screen)
            .and_then(|panes| panes.get(&next_pane))
            .filter(|_| next_pane != PaneId::Toolbar);
        let in_pane = || self.controls.iter().filter(|c| c.pane == next_pane);
        let shown = self.logs.keys().find_map(|clip| {
            let row = self.way_into(clip.strip_prefix("clip:table:")?)?;
            let is_shown = self.log_of(row.table_id?)?.window.borrow().entry.is_some();
            (is_shown && row.pane == next_pane).then_some(row)
        });
        let target = shown
            .or_else(|| in_pane().find(|c| last.is_some_and(|id| c.id.as_str() == id)))
            .or_else(|| {
                in_pane().find(|c| {
                    c.table_row_key.is_some()
                        && c.table_id.and_then(|table| rows.get(table)) == c.table_row_key.as_ref()
                })
            })
            .or_else(|| {
                if next_pane != PaneId::Toolbar {
                    return in_pane().next();
                }
                // Straight up, so the opposite key leads back.
                let x = self
                    .bounds_book
                    .get(&self.focused_id)
                    .map_or(0., |r| r.center().0);
                let away = |c: &&RegisteredControl<A::Msg>| {
                    self.bounds_book
                        .get(c.id.as_str())
                        .map_or(f32::MAX, |r| (r.center().0 - x).abs())
                };
                in_pane().min_by(|a, b| away(a).total_cmp(&away(b)))
            });
        if let Some(target) = target {
            let from = self.active_pane;
            let id = target.id.as_str().to_owned();
            self.go_to(&id, cx);
            self.pane_origin = dir.map(|d| (d.opposite(), from));
            self.set_status(format!("Focused {} pane", next_pane.label()));
        }
    }

    fn move_directional(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        for left in (0..count.max(1)).rev() {
            // Long labels wrap these two onto separate lines. The keys that
            // choose between them must not depend on the width.
            if let (true, "confirm:cancel", Dir2D::Right) | (true, "confirm:accept", Dir2D::Left) = (
                self.overlays
                    .top()
                    .is_some_and(|o| matches!(o.spec.spec, ActiveOverlaySpec::Confirm(_))),
                self.focused_id.as_str(),
                dir,
            ) {
                let next = if dir == Dir2D::Right {
                    "confirm:accept"
                } else {
                    "confirm:cancel"
                };
                self.set_focus_id(next.into(), cx);
                continue;
            }

            // Table rows vertical stepping: step directly across ALL logical rows (including off-screen!)
            if !dir.is_horizontal()
                && let Some(row) = self.focused_row_control()
                && let Some(tid) = self.controls[row].table_id
            {
                let is_row = |c: &&RegisteredControl<A::Msg>| {
                    c.table_id == Some(tid) && c.table_row_key.is_some()
                };
                let (above, below) = self.controls.split_at(row);
                let mut above = above.iter().rev().filter(is_row);
                let mut below = below[1..].iter().filter(is_row);
                let ahead: &mut dyn Iterator<Item = _> = match dir {
                    Dir2D::Down => &mut below,
                    _ => &mut above,
                };
                let next = ahead.take(left + 1).last().map(|c| c.id.to_string());
                if let Some(next) = next {
                    self.go_to(&next, cx);
                    break;
                }
                // Only a single step leaves the rows.
                if count > 1 || self.focus_detached {
                    self.focus_detached = false;
                    self.reveal_focused_in_scroll(cx);
                    cx.notify();
                    break;
                }
            }
            // A range has two endpoints in a single table. At an edge do
            // not fall through to spatial navigation outside the rows.
            if matches!(self.mode, ModalMode::UiVisual { .. }) {
                break;
            }

            let forward = dir == Dir2D::Right;
            let row = self.focused_row_control();
            let in_document = row.is_some_and(|row| self.controls[row].is_document_row);
            let beside = if in_document {
                self.stop_beside(forward)
            } else {
                self.neighboring_link(forward)
            };
            if let Some(stop) = beside.filter(|_| dir.is_horizontal()) {
                self.set_focus_id(stop, cx);
                continue;
            }
            // Leaving a row from a control in it is leaving the row.
            let from = row.filter(|_| in_document);
            let from = from.map_or(self.focused_id.clone(), |row| {
                self.controls[row].id.to_string()
            });
            // Up and down leave a paragraph instead of visiting its links.
            let own_paragraph = self.focused_control().and_then(|c| c.paragraph.clone());
            let in_column = !dir.is_horizontal() && self.active_region.starts_with("column:");
            let same_column = |c: &RegisteredControl<A::Msg>| {
                if c.inside.is_some() {
                    return false;
                }
                if own_paragraph.is_some()
                    && c.paragraph == own_paragraph
                    && c.id.as_str() != self.focused_id
                {
                    return false;
                }
                !in_column || !c.region.starts_with("column:") || *c.region == *self.active_region
            };
            let same_pane_ids: Vec<String> = self
                .controls
                .iter()
                .filter(|c| c.pane == self.active_pane && same_column(c))
                .map(|c| c.id.as_str().to_owned())
                .collect();
            let same_pane_pairs = self.bounds_book.visible_pairs(&same_pane_ids);
            let other_pane_ids: Vec<String> = self
                .controls
                .iter()
                .filter(|c| {
                    c.pane != self.active_pane
                        && c.inside.is_none()
                        && (self.overlays.is_empty() || c.pane == PaneId::Overlay)
                })
                .map(|c| c.id.as_str().to_owned())
                .collect();
            let other_pane_pairs = self.bounds_book.visible_pairs(&other_pane_ids);
            if let Some(origin) = self.bounds_book.get(&from) {
                let (_, oy) = origin.center();
                let anchor_x = origin.x + origin.w.min(48.0) * 0.5;
                let want = if dir.is_horizontal() {
                    self.want_y.or(Some(oy))
                } else {
                    self.want_x.or(Some(anchor_x))
                };
                let book = &self.bounds_book;
                let own_clip = self.focused_control().and_then(|c| c.scroll_clip.clone());
                // Past the last row of a table comes whatever follows it in
                // the dialog or area around it, even out of view.
                let around = |clip: &Rc<str>| {
                    (!dir.is_horizontal())
                        .then(|| book.clip_parent(clip))
                        .flatten()
                };
                let next_in_clip = std::iter::successors(own_clip.clone(), around)
                    .filter(|clip| content_scroll_id_from_clip(clip).is_some())
                    .find_map(|clip| {
                        let nested = |c: &RegisteredControl<A::Msg>| {
                            !dir.is_horizontal()
                                && same_column(c)
                                && c.scroll_clip != own_clip
                                && book.is_clipped_by(c.scroll_clip.as_deref(), &clip)
                                && c.scroll_clip
                                    .as_deref()
                                    .and_then(|own| book.get_clip(own))
                                    .zip(book.get(c.id.as_str()))
                                    .is_some_and(|(area, rect)| is_rect_visible_in_clip(rect, area))
                        };
                        let ids: Vec<String> = self
                            .controls
                            .iter()
                            .filter(|c| {
                                (c.scroll_clip.as_ref() == Some(&clip)
                                    && c.inside.is_none()
                                    && (c.paragraph.is_none() || same_column(c)))
                                    || nested(c)
                            })
                            .map(|c| c.id.as_str().to_owned())
                            .collect();
                        spatial_neighbor_in_pane(
                            Some(&self.focused_id),
                            origin,
                            dir,
                            want,
                            &book.pairs(&ids),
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
                // On a short screen a scroll area can begin with a full page
                // of static content. Let a vertical move enter that area even
                // if all of its controls start beyond the visible part.
                let next_in_pane = next_in_pane.or_else(|| {
                    if dir.is_horizontal() || self.focused_control()?.scroll_clip.is_some() {
                        return None;
                    }
                    let candidates: Vec<_> = self
                        .controls
                        .iter()
                        .filter(|c| c.pane == self.active_pane && same_column(c))
                        .filter_map(|c| {
                            let clip = c.scroll_clip.as_deref()?;
                            content_scroll_id_from_clip(clip)?;
                            let bounds = self.bounds_book.get_clip(clip)?;
                            let ahead = match dir {
                                Dir2D::Down => bounds.y >= oy,
                                Dir2D::Up => bounds.bottom() <= oy,
                                _ => false,
                            };
                            ahead.then(|| c.id.as_str().to_owned())
                        })
                        .collect();
                    spatial_neighbor_in_pane(
                        Some(&self.focused_id),
                        origin,
                        dir,
                        want,
                        &self.bounds_book.pairs(&candidates),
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
                    let next_id = self.entry_beside(&next_id).unwrap_or(next_id);
                    self.go_to(&next_id, cx);
                    if dir.is_horizontal() {
                        self.want_y = want;
                        self.want_x = None;
                    } else {
                        self.want_x = want;
                        self.want_y = None;
                    }
                } else if self.focus_detached {
                    self.focus_detached = false;
                    self.reveal_focused_in_scroll(cx);
                    cx.notify();
                }
                continue;
            }
            // The key came to the end of a list whose last row isn't drawn.
            if row.is_some() && !dir.is_horizontal() {
                break;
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
                    self.go_to(&nid, cx);
                }
            }
        }
    }

    fn visible_hints(&self, action: HintAction) -> HintSession<String> {
        let ids: Vec<String> = self
            .controls
            .iter()
            .filter(|c| self.overlays.is_empty() || c.pane == PaneId::Overlay)
            .map(|c| c.id.as_str().to_owned())
            .collect();
        let mut pairs = self.bounds_book.visible_pairs(&ids);
        // One tag per row, on the part it goes to.
        for (id, rect) in &mut pairs {
            if let Some(part) = self.bounds_book.anchor(&self.first_stop(id)) {
                *rect = part;
            }
        }
        HintSession::new(
            &pairs,
            self.bounds_book.viewport(),
            DEFAULT_HINT_KEYS,
            action,
        )
    }

    // A worker may change an action in place. Keep its old tag reserved,
    // just as we would if the action had disappeared from the screen.
    fn hint_owner(&self, id: &str) -> (String, Option<String>) {
        let action = self
            .active_controls()
            .find(|control| control.id.as_str() == id && control.kind.is_action())
            .map(|control| control.label.clone());
        (id.to_owned(), action)
    }

    fn action_message(&self, id: &str) -> Option<A::Msg> {
        self.active_controls()
            .find(|c| c.id.as_str() == id && c.kind.is_action())
            .and_then(|c| c.on_activate.clone())
    }

    fn bind_hint(&mut self, id: &str, label: &str) {
        let hint = BoundHint {
            label: label.to_owned(),
            action: self.action_message(id),
        };
        self.hints.insert(self.hint_owner(id), hint);
    }

    fn start_hints(&mut self, action: HintAction, cx: &mut Context<Self>) {
        let session = self.visible_hints(action);
        self.hints.clear();
        for item in &session.items {
            self.bind_hint(&item.id, &item.label);
        }
        self.set_hints(session, cx);
    }

    // Keep every displayed label reserved until this gesture ends, even if
    // its target scrolls away or a reply replaces Cancel with Undo. Normal
    // labels have two letters. The dense fallback can use longer labels, so
    // reserve their two-letter prefixes as well.
    fn refresh_hints(&mut self, mut next: HintSession<String>, cx: &mut Context<Self>) {
        // Keep the leading letter through a repaint. We reserve the original
        // tags below, so an unfinished tag can never target a replacement.
        if let Some(old) = self.mode.hint_session() {
            next.prefix.clone_from(&old.prefix);
        }
        let mut used: HashSet<String> = self
            .hints
            .values()
            .map(|h| h.label.chars().take(2).collect())
            .collect();
        let mut free = DEFAULT_HINT_KEYS
            .chars()
            .flat_map(|a| DEFAULT_HINT_KEYS.chars().map(move |b| format!("{a}{b}")));
        for item in &mut next.items {
            let owner = self.hint_owner(&item.id);
            if let Some(hint) = self.hints.get(&owner) {
                item.label.clone_from(&hint.label);
            } else {
                let prefix: String = item.label.chars().take(2).collect();
                if !used.insert(prefix) {
                    let Some(label) = free.find(|k| used.insert(k.clone())) else {
                        // All prefixes have an owner. Wait for Esc instead of
                        // interpreting the rest of an old tag in Normal mode.
                        next.items.clear();
                        break;
                    };
                    item.label = label;
                }
                self.bind_hint(&item.id, &item.label);
            }
        }
        self.set_hints(next, cx);
    }

    fn set_hints(&mut self, session: HintSession<String>, cx: &mut Context<Self>) {
        if session.items.is_empty() && self.mode.hint_session().is_none() {
            self.set_status("No visible targets recorded yet".into());
            cx.notify();
            return;
        }
        self.mode = ModalMode::Hint(session);
        if !self.zoom_status {
            self.set_status(String::new());
        }
        cx.notify();
    }

    fn track_hint_layout(&self, window: &Window, cx: &mut Context<Self>) {
        if self.mode.hint_session().is_none_or(|s| s.items.is_empty()) {
            return;
        }
        let entity = cx.entity().downgrade();
        window.defer(cx, move |_, cx| {
            let _ = entity.update(cx, |shell, cx| {
                if let ModalMode::Hint(old) = &shell.mode {
                    let new = shell.visible_hints(old.action);
                    // Recompute after the new geometry has been measured.
                    if !old
                        .items
                        .iter()
                        .map(|i| (&i.id, i.rect))
                        .eq(new.items.iter().map(|i| (&i.id, i.rect)))
                        || old.items.iter().any(|i| {
                            shell.hints.get(&shell.hint_owner(&i.id)).map(|h| &h.label)
                                != Some(&i.label)
                        })
                    {
                        shell.refresh_hints(new, cx);
                    }
                }
            });
        });
    }

    fn execute_hint_action(&mut self, id: &str, action: HintAction, cx: &mut Context<Self>) {
        if !action.is_persistent() {
            self.mode = self.rest_mode();
            self.set_status(String::new());
        }
        match action {
            HintAction::Focus => self.set_focus_id(self.first_stop(id), cx),
            HintAction::Activate | HintAction::RapidActivate => {
                let msg = self
                    .hints
                    .get(&self.hint_owner(id))
                    .and_then(|h| h.action.clone());
                if !self.focus_form_target(self.first_stop(id), cx) {
                    self.activate_with_message(msg, cx);
                }
            }
            HintAction::Yank => {
                if let Some(ctrl) = self.controls.iter().find(|c| c.id.as_str() == id).cloned()
                    && let Some(p) = ctrl.yank.as_payload()
                {
                    self.yank_payload(p, cx);
                }
            }
            HintAction::ToggleMark => {
                let prev = self.focus_stop();
                self.set_focus_id(id.to_owned(), cx);
                self.toggle_mark_or_control(cx);
                self.set_focus_id(prev, cx);
            }
            HintAction::Delete => {
                if let Some(ctrl) = self.controls.iter().find(|c| c.id.as_str() == id).cloned()
                    && let Some(del) = ctrl.on_row_delete
                {
                    self.set_status(String::new());
                    self.dispatch_app_msg(del, cx);
                }
            }
            HintAction::Inspect => {
                self.set_focus_id(self.first_stop(id), cx);
                self.open_or_activate(cx);
            }
        }
    }

    /// Direction and hiding clip rect when focus is scrolled out of view.
    fn focused_scroll_edge(&self) -> Option<(Dir2D, Rect2D)> {
        if self.reading.is_some() {
            return None;
        }
        let ctrl = self.focused_control()?;
        let mut rect = self.bounds_book.get(ctrl.id.as_str())?;
        let mut clip_id = ctrl.scroll_clip.clone();
        while let Some(id) = clip_id {
            if let Some(handle) = self.clip_scroll(&id) {
                rect.y += self.bounds_book.scrolled_since_paint(&id, handle);
            }
            if let Some(area) = self.bounds_book.get_clip(&id)
                && !is_rect_visible_in_clip(rect, area)
            {
                let dir = if rect.center().1 < area.center().1 {
                    Dir2D::Up
                } else {
                    Dir2D::Down
                };
                return Some((dir, area));
            }
            clip_id = self.bounds_book.clip_parent(&id);
        }
        None
    }

    fn focus_scrolled_away(&self) -> bool {
        let Some(ctrl) = self.focused_control() else {
            return false;
        };
        let Some(mut rect) = self.bounds_book.get(ctrl.id.as_str()) else {
            return false;
        };
        let mut clip_id = ctrl.scroll_clip.clone();
        while let Some(id) = clip_id {
            if let Some(handle) = self.clip_scroll(&id) {
                rect.y += self.bounds_book.scrolled_since_paint(&id, handle);
            }
            if (ctrl.inside.is_some() || content_scroll_id_from_clip(&id).is_some())
                && self
                    .bounds_book
                    .get_clip(&id)
                    .is_some_and(|area| !is_rect_visible_in_clip(rect, area))
            {
                return true;
            }
            clip_id = self.bounds_book.clip_parent(&id);
        }
        false
    }

    // An area can show only prose between two controls. If no visible
    // substitute was available, reveal the old action before accepting it.
    fn reveal_hidden_action(&mut self, action: &str, cx: &mut Context<Self>) -> bool {
        if self.focus_scrolled_away() {
            self.reveal_focused_in_scroll(cx);
            self.set_status(format!("Press again to {action} · Focus restored"));
            cx.notify();
            return true;
        }
        false
    }

    fn ask_for_row(&mut self) {
        if self.table_row_order.values().any(|rows| !rows.is_empty()) {
            self.set_status("Focus a row first".into());
        }
    }

    fn focused_action(&self) -> Option<(ControlId, String)> {
        self.focused_control()
            .filter(|c| matches!(c.kind, TargetKind::Action | TargetKind::TableAction { .. }))
            .map(|c| (c.id.clone(), c.label.clone()))
    }

    fn deletes_rows(&self) -> bool {
        self.controls.iter().any(|c| c.on_row_delete.is_some())
            || self.table_row_order.iter().any(|(table, rows)| {
                rows.iter().any(|key| {
                    self.app
                        .on_delete_selected(table, std::slice::from_ref(key))
                        .is_some()
                })
            })
    }

    fn delete_focused(&mut self, cx: &mut Context<Self>) {
        if self.reveal_hidden_action("delete", cx) {
            return;
        }
        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        if self.on_field() {
            return self.empty_field(cx);
        }
        if let Some(del) = ctrl.on_row_delete {
            self.delete_with(del, cx);
        } else if let Some(tid) = ctrl.table_id {
            let keys = match self.table_selections.get(tid) {
                Some(marks) if !marks.is_empty() => {
                    let Some(order) = self.table_row_order.get(tid) else {
                        return;
                    };
                    crate::framework::TableSelection::project(marks, order).matching
                }
                _ => ctrl.table_row_key.into_iter().collect(),
            };
            let hidden_marks = keys.is_empty()
                && self
                    .table_selections
                    .get(tid)
                    .is_some_and(|m| !m.is_empty());
            if !keys.is_empty()
                && let Some(msg) = self.app.on_delete_selected(tid, &keys)
            {
                if !self.app.keeps_marks_on_delete(tid)
                    && let Some(sel) = self.table_selections.get_mut(tid)
                {
                    for key in &keys {
                        sel.set_member(key, false, &[]);
                        self.history.forget_mark(tid, key);
                    }
                    if !sel.is_empty() {
                        self.show_marks(tid);
                    }
                }
                self.delete_rows(tid, msg, cx);
            } else if hidden_marks && self.deletes_rows() {
                self.set_status("No marked rows in this view".into());
            } else {
                self.refuse_delete(!keys.is_empty());
            }
        } else if let Some(msg) = self.app.on_delete_control(ctrl.id.as_str()) {
            self.delete_with(msg, cx);
        } else {
            self.refuse_delete(false);
        }
    }

    fn refuse_delete(&mut self, on_row: bool) {
        if !on_row && self.deletes_rows() {
            self.ask_for_row();
        } else {
            self.set_status("Nothing to delete here".into());
        }
    }

    fn mark_callback(view: &Entity<Self>) -> FocusCallback {
        let weak = view.downgrade();
        Rc::new(move |id, cx| {
            let _ = weak.update(cx, |s, cx| {
                if s.active_controls()
                    .any(|c| c.id.as_str() == id && c.table_row_key.is_some())
                {
                    s.set_focus_id(RowPart::Check.id_in(&id), cx);
                    s.toggle_mark_or_control(cx);
                }
            });
        })
    }

    fn scroll_button(&self, id: &str) -> Option<String> {
        let item = self.active_controls().find(|ctrl| ctrl.id.as_str() == id)?;
        match &item.kind {
            TargetKind::ScrollEnd { scroll_id } => Some(scroll_id.clone()),
            _ => None,
        }
    }

    fn scroll_table_to_top(&mut self, table: &str, cx: &mut Context<Self>) {
        let handle = &self.table_scrolls[table];
        handle.set_offset(point(handle.offset().x, px(0.)));
        let log = self.logs.entry(format!("clip:table:{table}")).or_default();
        log.asks_for_end = false;
        log.asks_for_top = true;
        log.yields = false;
        log.window.borrow_mut().end_reveal();
        self.focus_top(table, true);
        cx.notify();
    }

    fn scroll_table_to_end(&mut self, table: &str, cx: &mut Context<Self>) {
        let on_table = self.focused_control().and_then(|c| c.row_table()) == Some(table);
        if on_table && self.range_anchor().is_some() {
            return;
        }
        let log = self.logs.entry(format!("clip:table:{table}")).or_default();
        log.asks_for_end = true;
        log.asks_for_top = false;
        log.yields = false;
        log.window.borrow_mut().end_reveal();
        if on_table
            && !matches!(self.mode, ModalMode::VimEdit { .. })
            && let Some(last) = self.table_row_order.get(table).and_then(|rows| rows.last())
            && self.focused_row().is_some_and(|(_, row)| row != last)
        {
            self.set_focus_id_no_reveal(self.stop_on_arrival(&format!("{table}:row:{last}")));
        }
        cx.notify();
    }

    fn scroll_to_end(&mut self, id: &str, cx: &mut Context<Self>) {
        self.region_reveal = None;
        // This update can bring in the table that it names.
        if self.table_row_order.contains_key(id) || !self.content_scrolls.contains_key(id) {
            return self.scroll_table_to_end(id, cx);
        }
        self.scroll_content_to(id, f32::MAX, cx);
        if let Some(handle) = self.content_scrolls.get(id) {
            handle.scroll_to_bottom();
        }
    }

    fn shell_button_callback(view: &Entity<Self>) -> FocusCallback {
        let weak = view.downgrade();
        Rc::new(move |id, cx| {
            let _ = weak.update(cx, |s, cx| {
                // Resolve after committing any active field. Ignore a vanished
                // target and use the same activation path as the keyboard.
                if let Some(area) = s.scroll_button(&id) {
                    s.scroll_to_end(&area, cx);
                } else if s.active_controls().any(|c| {
                    c.id.as_str() == id
                        && (c.yank.copy_on_activate().is_some()
                            || c.kind == TargetKind::ModalDismiss
                            || c.table_row_key.is_some()
                            || c.on_activate.is_some()
                            || s.is_bar_control(&id))
                }) {
                    s.activate_pressed(id, cx);
                }
            });
        })
    }

    fn keeps_editing(&self, id: &str) -> bool {
        matches!(self.mode, ModalMode::VimEdit { .. })
            && self
                .active_controls()
                .any(|c| c.id.as_str() == id && c.kind == TargetKind::KeepEditing)
    }

    fn activate_pressed(&mut self, id: String, cx: &mut Context<Self>) {
        if self.press_saved {
            self.pending_press = Some(id);
            cx.notify();
            return;
        }
        let msg = self
            .pressed_action
            .take()
            .filter(|(button, _)| button.as_str() == id)
            .map(|(_, msg)| msg);
        if self.keeps_editing(&id) {
            if let Some(msg) = msg {
                self.set_status(String::new());
                self.commanded = true;
                self.dispatch_app_msg(msg, cx);
                // The click may open a dialog on purpose.
                self.lost_typing = None;
            }
            return;
        }
        self.set_focus_id(id, cx);
        self.activate_with_message(msg, cx);
    }

    fn activate_focused(&mut self, cx: &mut Context<Self>) {
        self.activate_with_message(None, cx);
    }

    fn open_or_activate(&mut self, cx: &mut Context<Self>) {
        let opens = self
            .focused_control()
            .filter(|c| c.table_row_key.is_some())
            .and_then(|c| c.on_activate.clone());
        if self.part == RowPart::Whole || opens.is_none() {
            self.activate_focused(cx);
        } else if !self.reveal_hidden_action("open", cx)
            && let Some(msg) = opens
        {
            self.dispatch_app_msg(msg, cx);
        }
    }

    fn refuse_changed_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        let refuses = std::mem::take(&mut self.unread_change)
            && self
                .focused_control()
                .is_some_and(|c| !matches!(c.kind, TargetKind::VimField { .. }));
        if refuses {
            let effect = if self.focused_id == "custom:close" {
                "Enter again to close"
            } else {
                "Press again to use this control"
            };
            self.set_status(format!("The dialog changed · {effect}"));
            cx.notify();
        }
        refuses
    }

    fn activate_with_message(&mut self, message: Option<A::Msg>, cx: &mut Context<Self>) {
        if self.reveal_hidden_action("activate", cx) {
            return;
        }
        if self.refuse_changed_dialog(cx) {
            return;
        }
        self.set_status(String::new());
        if let Some(area) = self.scroll_button(&self.focused_id) {
            self.scroll_to_end(&area, cx);
            return;
        }
        if let Some(payload) = self
            .focused_control()
            .and_then(|c| c.yank.copy_on_activate())
            .cloned()
        {
            self.yank_payload(&payload, cx);
            if !payload.as_clipboard_text().is_empty() {
                self.set_status("Copied to clipboard".into());
            }
            cx.notify();
            return;
        }
        // Start a new movement from an activated form field. Shell-owned
        // confirmation options preserve the column of the decision buttons.
        if self.focused_control().is_some_and(|c| {
            c.on_activate.is_some() && matches!(c.kind, TargetKind::Choice | TargetKind::Toggle)
        }) {
            self.want_x = None;
            self.want_y = None;
        }
        // Handle shell-owned overlay controls first
        if let Some(top) = self.overlays.top().cloned() {
            match top.spec.spec {
                ActiveOverlaySpec::Confirm(spec) => {
                    if self.focused_id == "confirm:accept" {
                        self.accept_top_overlay(spec.confirm_msg, cx);
                        return;
                    }
                    if self.focused_id == "confirm:cancel" {
                        self.dismiss_top_overlay(cx);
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
                            _ => {}
                        }
                    }
                    if let Some(msg) = self.confirm_choice(&self.focused_id) {
                        self.last_change = None;
                        self.dispatch_shell_or_app(msg, cx);
                    }
                    return;
                }
                ActiveOverlaySpec::Drawer(spec) => {
                    if self.focused_id == "drawer:close" {
                        self.dismiss_top_overlay(cx);
                        return;
                    }
                    if self.focused_id == "drawer:act:yank" {
                        self.yank_payload(&spec.yank_payload, cx);
                        return;
                    }
                    if self.focused_id == "drawer:act:primary" {
                        if let Some((_, msg)) = spec.primary_action {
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
                        self.dismiss_top_overlay(cx);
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
                    if self
                        .focused_control()
                        .is_some_and(|c| c.kind == TargetKind::ModalDismiss)
                    {
                        self.dismiss_top_overlay(cx);
                        return;
                    }
                }
                ActiveOverlaySpec::CommandMenu { bar, .. } => {
                    self.activate_menu_item(&bar, message, cx);
                    return;
                }
                ActiveOverlaySpec::Picker(_) => return,
            }
        }

        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        if self.open_command_menu(ctrl.id.as_str(), cx) {
            return;
        }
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
            self.enter_vim_field(self.entry_keys(), cx);
            return;
        }
        if self.part == RowPart::Check {
            self.toggle_mark_or_control(cx);
            return;
        }
        if ctrl.cell_edit(self.part).is_some() {
            self.enter_inline_cell_edit(self.entry_keys(), cx);
            return;
        }
        if let Some(msg) = message.or(ctrl.on_activate) {
            self.dispatch_from_focus(msg, cx);
        }
    }

    fn dispatch_from_focus(&mut self, msg: A::Msg, cx: &mut Context<Self>) {
        let Some(ctrl) = self.focused_control() else {
            return self.dispatch_app_msg(msg, cx);
        };
        if ctrl.kind == TargetKind::Toggle {
            self.last_change = Some(Repeat::Flip);
            self.dispatch_from_value(msg, cx);
        } else if ctrl.option.is_some() {
            self.last_change = None;
            self.dispatch_from_value(msg, cx);
        } else {
            self.dispatch_app_msg(msg, cx);
        }
    }

    fn confirm_choice(&self, option: &str) -> Option<ShellOrAppMsg<A::Msg>> {
        let ActiveOverlaySpec::Confirm(spec) = &self.overlays.top()?.spec.spec else {
            return None;
        };
        spec.options.iter().find_map(|o| match o {
            ConfirmOption::Choice { id, choices, .. } => choices
                .iter()
                .find(|(label, _)| option == format!("{id}:{label}"))
                .map(|(_, msg)| msg.clone()),
            _ => None,
        })
    }

    fn apply_table_filter(&mut self, table_id: &'static str, query: &str) {
        self.refiltered = Some(table_id);
        if query.is_empty() {
            self.table_filters.remove(table_id);
            self.set_status(format!("Cleared :filter on {table_id}"));
        } else {
            self.table_filters.insert(table_id, query.to_owned());
            self.set_status(format!("Filtered {table_id} by `{query}`"));
        }
    }

    fn sortable_columns(&self, table: &'static str) -> &[(&'static str, &'static str)] {
        self.active_controls()
            .find(|c| c.table_id == Some(table) && !c.sortable().is_empty())
            .map_or(&[], |c| c.sortable())
    }

    // Prefer explicit keys. Only a typed command can use a unique heading
    // as an alias. A cell's `s` must never sort a different column.
    fn sort_key_for_command(&self, table: &'static str, typed: &str) -> Option<&'static str> {
        let name = typed.to_lowercase();
        let mut heading = None;
        let mut ambiguous = false;
        for &(key, title) in self.sortable_columns(table) {
            if key == typed {
                return Some(key);
            }
            if title.trim().to_lowercase() == name && heading.replace(key).is_some() {
                ambiguous = true;
            }
        }
        heading.filter(|_| !ambiguous)
    }

    fn cycle_table_sort(&mut self, table_id: &'static str, col_key: &str, cx: &mut Context<Self>) {
        // Both `s` and `:sort` must address a sortable column in this view.
        // An unsupported sort must leave the user's previous order intact.
        let column = self
            .sortable_columns(table_id)
            .iter()
            .find(|(key, _)| *key == col_key);
        let Some((_, title)) = column else {
            self.set_status(format!("Cannot sort by {col_key}"));
            cx.notify();
            return;
        };
        let next = TableSort::cycle(self.table_sorts.get(table_id), col_key);
        match next {
            Some(ts) => {
                self.set_status(format!("Sorted · {title} {}", ts.dir.indicator()));
                self.table_sorts.insert(table_id, ts);
            }
            None => {
                self.table_sorts.remove(table_id);
                self.set_status(format!("Cleared sort on {table_id}"));
            }
        }
        cx.notify();
    }

    fn scroll_overflows(&self, id: &str) -> bool {
        self.content_scrolls.get(id).is_some_and(|handle| {
            handle.bounds().size.height > px(0.) && ContentScrollInfo::measure(handle).overflows()
        })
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
        // Keys pressed in one column must not scroll the one beside it.
        let beside = |region: &str| {
            self.active_region.starts_with("column:")
                && region.starts_with("column:")
                && region != self.active_region
        };
        self.active_content_scrolls
            .iter()
            .find(|scroll| {
                scroll.pane == target_pane
                    && !beside(&scroll.region)
                    && self.scroll_overflows(&scroll.id)
            })
            .map(|scroll| scroll.id.clone())
    }

    fn track_focus_after_scroll(&mut self, clip_key: &str, moved: f32, prefer_top: bool) {
        let Some(ctrl) = self.focused_control() else {
            return;
        };
        let book = &self.bounds_book;
        if !book.is_clipped_by(ctrl.scroll_clip.as_deref(), clip_key) {
            return;
        }
        let Some(clip_rect) = self.bounds_book.get_clip(clip_key) else {
            return;
        };
        if let Some(mut current) = self.bounds_book.get(&self.focused_id) {
            current.y += moved;
            if is_rect_visible_in_clip(current, clip_rect) {
                return;
            }
        }
        let mut best: Option<(f32, String)> = None;
        let of_rows = clip_key.starts_with("clip:table:");
        for c in &self.controls {
            if of_rows && c.inside.is_some()
                || !book.is_clipped_by(c.scroll_clip.as_deref(), clip_key)
            {
                continue;
            }
            let Some(r) = self.bounds_book.get(c.id.as_str()) else {
                continue;
            };
            let own = c.scroll_clip.as_deref().filter(|own| *own != clip_key);
            if own
                .and_then(|own| book.get_clip(own))
                .is_some_and(|area| !is_rect_visible_in_clip(r, area))
            {
                continue;
            }
            let mut projected = r;
            projected.y += moved;
            if !is_rect_visible_in_clip(projected, clip_rect) {
                continue;
            }
            let mut score = if prefer_top {
                (projected.y - clip_rect.y).abs()
            } else {
                (clip_rect.bottom() - projected.bottom()).abs()
            };
            if projected.y < clip_rect.y || projected.bottom() > clip_rect.bottom() {
                score += clip_rect.h;
            }
            if best.as_ref().is_none_or(|(b, _)| score < *b) {
                best = Some((score, c.id.as_str().to_owned()));
            }
        }
        if let Some((_, next_id)) = best {
            let stop = self.stop_on_arrival(&next_id);
            self.set_focus_id_no_reveal(stop);
        }
    }

    pub fn scroll_content_by(&mut self, scroll_id: &str, delta_px: f32, cx: &mut Context<Self>) {
        self.scroll_content_by_mode(scroll_id, delta_px, true, cx);
    }

    fn scroll_content_by_mode(
        &mut self,
        scroll_id: &str,
        delta_px: f32,
        track_focus: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.content_scrolls.get(scroll_id) else {
            return;
        };
        let scroll = ContentScrollInfo::measure(handle);
        let old_off_px = scroll.offset_px;
        let new_off_px = (old_off_px + delta_px).clamp(0.0, scroll.max_offset_px);
        handle.set_offset(point(handle.offset().x, px(-new_off_px)));
        let clip = content_clip_id(scroll_id);
        let moved = self.bounds_book.scrolled_since_paint(&clip, handle);
        if track_focus {
            self.focus_detached = false;
            self.track_focus_after_scroll(&clip, moved, new_off_px >= old_off_px);
        } else {
            self.focus_detached = self.focused_scroll_edge().is_some();
        }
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
        let scroll = ContentScrollInfo::measure(handle);
        let clamped_off_px = target_offset_px.clamp(0.0, scroll.max_offset_px);
        let to_end = target_offset_px == f32::MAX && scroll.overflows();
        if to_end || target_offset_px == 0. {
            self.zoom_hold.forget(scroll_id);
        }
        if to_end {
            self.explicit_end = Some(scroll_id.to_owned());
        } else if self.explicit_end.as_deref() == Some(scroll_id) {
            self.explicit_end = None;
        }
        handle.set_offset(point(handle.offset().x, px(-clamped_off_px)));
        let clip = content_clip_id(scroll_id);
        let moved = self.bounds_book.scrolled_since_paint(&clip, handle);
        self.focus_detached = false;
        self.track_focus_after_scroll(&clip, moved, clamped_off_px <= SCROLL_EDGE_EPS_PX);
        cx.notify();
    }

    fn page_scroll_or_move(
        &mut self,
        fraction: f32,
        dir: Dir2D,
        rows: usize,
        cx: &mut Context<Self>,
    ) {
        let area = (!self.on_table_row())
            .then(|| self.active_scroll_id())
            .flatten()
            .filter(|id| self.scroll_overflows(id));
        if let Some(id) = area {
            self.scroll_content_page(&id, fraction, cx);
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

    fn sync_scroll_regions(&mut self, window: &Window, cx: &mut App) {
        // GPUI measures after render. Redraw the thumb and update the keyboard
        // targets when layout changes the viewport or clamps the scroll offset.
        for MountedScroll { id, .. } in &self.active_content_scrolls {
            let Some(handle) = self.content_scrolls.get(id).cloned() else {
                continue;
            };
            let metrics =
                |h: &ScrollHandle| (h.bounds().size.height, ContentScrollInfo::measure(h));
            let before = metrics(&handle);
            window.defer(cx, move |window, _| {
                if before != metrics(&handle) {
                    window.refresh();
                }
            });
        }

        self.controls.retain(|ctrl| {
            let TargetKind::ScrollRegion { scroll_id } = &ctrl.kind else {
                return true;
            };
            let Some(handle) = self.content_scrolls.get(scroll_id) else {
                return true;
            };
            // Preserve the initial focus order until the first measurement.
            if handle.bounds().size.height <= px(0.)
                || ContentScrollInfo::measure(handle).overflows()
            {
                return true;
            }
            if let ModalMode::Hint(session) = &mut self.mode {
                session.items.retain(|item| item.id != ctrl.id.as_str());
            }
            false
        });
    }

    // A source can start or stop overflowing with any layout.
    fn sync_sideways_bars(&self, before: Vec<SidewaysBar>, window: &Window, cx: &mut App) {
        let text = self.bounds_book.text.clone();
        window.defer(cx, move |window, _| {
            let ids = |bars: &[SidewaysBar]| -> Vec<_> {
                bars.iter()
                    .map(|bar| (bar.id.clone(), bar.area.clone()))
                    .collect()
            };
            if ids(&before) != ids(&text.bars()) {
                window.refresh();
            }
        });
    }

    fn capture_scroll_clip(&self, id: &str) -> Option<String> {
        // Handles outlive their panes. Only a clip in the current frame can be a target.
        if !self
            .active_content_scrolls
            .iter()
            .any(|scroll| scroll.id == *id)
        {
            return None;
        }
        self.scroll_overflows(id).then(|| id.to_owned())
    }

    fn picker_open(&self) -> bool {
        self.overlays
            .top()
            .is_some_and(|o| matches!(o.spec.spec, ActiveOverlaySpec::Picker(_)))
    }

    fn on_table_row(&self) -> bool {
        self.focused_row().is_some()
    }

    fn on_field(&self) -> bool {
        self.focused_control()
            .is_some_and(|c| matches!(c.kind, TargetKind::VimField { .. }))
    }

    fn go_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let area = (!self.on_table_row())
            .then(|| self.active_scroll_id())
            .flatten();
        if let Some(id) = area {
            self.scroll_content_to(&id, if last { f32::MAX } else { 0. }, cx);
        } else if let Some(table) = self.active_table_id() {
            let mut rows = self
                .controls
                .iter()
                .filter(|c| c.table_id == Some(table) && c.table_row_key.is_some());
            let row = if last { rows.next_back() } else { rows.next() };
            if let Some(id) = row.map(|c| c.id.as_str().to_owned()) {
                self.go_to(&id, cx);
            }
        }
    }

    fn move_item(&mut self, dir: Dir2D, cx: &mut Context<Self>) {
        let moves = self.focused_control().and_then(|c| c.on_row_move.clone());
        if let Some((up, down)) = moves {
            self.dispatch_app_msg(if dir == Dir2D::Up { up } else { down }, cx);
        } else {
            self.set_status("Nothing to move here".into());
        }
    }

    fn row_open(&self) -> Option<(&'static str, A::Msg)> {
        let row = self.focused_control()?;
        self.app
            .on_open_row(row.table_id?, row.table_row_key.as_ref()?)
    }

    /// Whether the app has its own answer to a fold key on this row.
    fn fold_row(&mut self, key: Option<char>, cx: &mut Context<Self>) -> bool {
        let fold = match key {
            Some('a') => Fold::Toggle,
            Some('o') => Fold::Open,
            Some('c') => Fold::Close,
            _ => return false,
        };
        let msg = self.focused_row_control().and_then(|row| {
            let row = &self.controls[row];
            let key = row.table_row_key.as_ref()?;
            self.app.on_fold_row(row.table_id?, key, fold)
        });
        let Some(msg) = msg else {
            return false;
        };
        if !self.reveal_hidden_action("fold", cx) && !self.refuse_changed_dialog(cx) {
            self.set_status(String::new());
            self.dispatch_app_msg(msg, cx);
        }
        true
    }

    /// What the page does on `n` or `N` when no query typed on it comes first.
    fn next_result(&self, forward: bool, count: usize) -> Option<A::Msg> {
        if self.has_typed_search() {
            return None;
        }
        self.app.on_next_match(self.screen, forward, count)
    }

    fn has_typed_search(&self) -> bool {
        self.search_screen == Some(self.screen) && !self.last_search.is_empty()
    }

    /// A query typed here comes before results of the app.
    fn covers_results(&self) -> bool {
        let answers = |forward| self.app.on_next_match(self.screen, forward, 1).is_some();
        self.has_typed_search() && (answers(true) || answers(false))
    }

    fn has_results(&self) -> bool {
        self.next_result(true, 1).is_some() || self.next_result(false, 1).is_some()
    }

    fn open_focused(&mut self, cx: &mut Context<Self>) {
        if let Some((_, msg)) = self.row_open() {
            if !self.reveal_hidden_action("open", cx) && !self.refuse_changed_dialog(cx) {
                self.set_status(String::new());
                self.dispatch_app_msg(msg, cx);
            }
            return;
        }
        let opens = self.focused_control().is_some_and(|c| {
            c.opens_picker
                || matches!(
                    c.kind,
                    TargetKind::CollectionRow { .. }
                        | TargetKind::TreeItem { .. }
                        | TargetKind::EnvItem { .. }
                )
                || self.command_bars.iter().any(|bar| bar.id == c.id.as_str())
        });
        if opens {
            self.open_or_activate(cx);
        } else {
            self.set_status("Nothing to open here".into());
            self.ask_for_row();
        }
    }

    fn delete_rows(&mut self, table: &'static str, msg: A::Msg, cx: &mut Context<Self>) {
        if self.app.keeps_marks_on_delete(table) {
            // The app asks first, so nothing is deleted yet.
            self.last_change = Some(Repeat::Delete);
            self.dispatch_from_value(msg, cx);
        } else {
            self.delete_with(msg, cx);
        }
    }

    fn delete_with(&mut self, msg: A::Msg, cx: &mut Context<Self>) {
        self.last_change = Some(Repeat::Delete);
        let scope = self.change_scope();
        if self.replay_app_msg(msg, cx) || self.app.on_undo().is_some() {
            self.history.record(scope, Change::App);
        }
    }

    /// Groups of controls in reading order, each with where `{` and `}` land.
    /// A control belongs to its table, else to the smallest card or named
    /// region around it. Controls between those form a group of their own.
    fn sections(&self) -> Vec<(Vec<&str>, &str)> {
        let areas = self.bounds_book.sections(self.active_pane);
        let mut loose = 0;
        let mut groups: Vec<(SectionKey, Vec<&RegisteredControl<A::Msg>>)> = Vec::new();
        for c in self.active_controls().filter(|c| {
            c.pane == self.active_pane
                && !matches!(
                    c.kind,
                    TargetKind::ScrollEnd { .. } | TargetKind::ModalDismiss
                )
        }) {
            let area = || {
                let (x, y) = self.bounds_book.get(c.id.as_str())?.center();
                areas
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| x >= r.x && y >= r.y && x < r.right() && y < r.bottom())
                    .min_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
                    .map(|(i, _)| i)
            };
            let key = match c.table_id.or(c.row_table()) {
                Some(table) => SectionKey::Table(table),
                None => area().map_or(SectionKey::Loose(loose), SectionKey::Area),
            };
            if !matches!(key, SectionKey::Loose(_)) {
                loose = groups.len() + 1;
            }
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, members)) => members.push(c),
                None => groups.push((key, vec![c])),
            }
        }
        groups
            .into_iter()
            .map(|(_, members)| {
                let first = members
                    .iter()
                    .find(|c| c.table_row_key.is_some())
                    .unwrap_or(&members[0]);
                let first = first.id.as_str();
                (members.iter().map(|c| c.id.as_str()).collect(), first)
            })
            .collect()
    }

    fn move_section(&mut self, steps: isize, cx: &mut Context<Self>) {
        let sections = self.sections();
        if sections.is_empty() {
            return;
        }
        let at = sections
            .iter()
            .position(|(ids, _)| ids.contains(&self.focused_id.as_str()));
        // The close button sits before the first section.
        let next = match at {
            Some(at) => at.saturating_add_signed(steps),
            None if steps > 0 => steps as usize - 1,
            None => return,
        }
        .min(sections.len() - 1);
        if at != Some(next) {
            let id = sections[next].1;
            let id = self.entry_beside(id).unwrap_or_else(|| id.to_owned());
            self.go_to(&id, cx);
        }
    }

    /// Scroll the nearest area around the focus by a line step without moving focus.
    fn scroll_line_preserving_focus(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        self.scroll_around_step(dir, count, 28., cx);
    }

    /// Scroll the nearest area around the focus that can still move that way.
    fn scroll_around(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        self.scroll_around_step(dir, count, 64., cx);
    }

    fn scroll_around_step(&mut self, dir: Dir2D, count: usize, step: f32, cx: &mut Context<Self>) {
        let forward = matches!(dir, Dir2D::Down | Dir2D::Right);
        if dir.is_horizontal() {
            let y = self
                .bounds_book
                .get(&self.focused_id)
                .map_or(0., |r| r.center().1);
            if let Some(bar) = self.bar_near(y) {
                bar.step(8. * count as f32 * if forward { 1. } else { -1. });
                cx.notify();
            }
            return;
        }
        let delta = step * count.max(1) as f32 * if forward { 1. } else { -1. };
        let can_move = |handle: &ScrollHandle| {
            let scroll = ContentScrollInfo::measure(handle);
            if forward {
                scroll.offset_px + SCROLL_EDGE_EPS_PX < scroll.max_offset_px
            } else {
                scroll.offset_px > SCROLL_EDGE_EPS_PX
            }
        };
        if let Some(ctrl) = self.focused_control()
            && let Some(handle) = ctrl.row_table().and_then(|id| self.table_scrolls.get(id))
            && can_move(handle)
        {
            let scroll = ContentScrollInfo::measure(handle);
            let next = (scroll.offset_px + delta).clamp(0., scroll.max_offset_px);
            handle.set_offset(point(handle.offset().x, px(-next)));
            self.focus_detached = self.focused_scroll_edge().is_some();
            cx.notify();
            return;
        }
        let own = self.focused_control().and_then(|c| c.scroll_clip.clone());
        let around = std::iter::successors(own, |clip| self.bounds_book.clip_parent(clip))
            .filter_map(|clip| content_scroll_id_from_clip(&clip).map(str::to_owned))
            .find(|id| self.content_scrolls.get(id).is_some_and(can_move));
        if let Some(id) = around.or_else(|| self.active_scroll_id()) {
            self.scroll_content_by_mode(&id, delta, false, cx);
        }
    }

    fn focused_bar(&self) -> Option<SidewaysBar> {
        let TargetKind::SidewaysBar { source } = &self.focused_control()?.kind else {
            return None;
        };
        let bars = self.bounds_book.text.bars();
        bars.into_iter().find(|bar| bar.id.as_ref() == source)
    }

    fn slide_or_move(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        if let Some(bar) = self.focused_bar() {
            let step = if dir == Dir2D::Left { -8. } else { 8. };
            bar.step(step * count as f32);
            cx.notify();
        } else {
            self.move_directional(dir, count, cx);
        }
    }

    /// The bar on screen in a scroll area that a key reaches first.
    fn bar_inside(&self, area: &str, dir: Dir2D) -> Option<String> {
        let mut bars = self.controls.iter().filter(|c| {
            matches!(c.kind, TargetKind::SidewaysBar { .. })
                && c.scroll_clip
                    .as_deref()
                    .and_then(content_scroll_id_from_clip)
                    == Some(area)
                && self.bounds_book.is_visible(c.id.as_str())
        });
        let bar = if dir == Dir2D::Up {
            bars.next_back()
        } else {
            bars.next()
        };
        bar.map(|c| c.id.as_str().to_owned())
    }

    /// The bar on screen nearest to a height in the active pane.
    fn bar_near(&self, y: f32) -> Option<SidewaysBar> {
        let bars = self.bounds_book.text.bars().into_iter();
        bars.filter(|bar| bar.pane == self.active_pane)
            .filter_map(|bar| {
                let rect = self.bounds_book.get(&selection::sideways_target(&bar.id))?;
                Some((bar, (rect.y - y).max(y - rect.bottom()).max(0.)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(bar, _)| bar)
    }

    /// Text is built without a frame, so its bars become stops once the
    /// layout before this one has measured them.
    fn mount_sideways_bars(&mut self, bars: &[SidewaysBar]) {
        for bar in bars {
            if (bar.pane == PaneId::Overlay) == self.overlays.is_empty() {
                continue;
            }
            let id = selection::sideways_target(&bar.id);
            let Some(rect) = self.bounds_book.get(&id) else {
                continue;
            };
            let peers = || self.controls.iter().filter(|c| c.pane == bar.pane);
            let area = bar.area.as_deref();
            let region = self
                .active_content_scrolls
                .iter()
                .find(|scroll| area == Some(scroll.id.as_str()) && !scroll.region.is_empty())
                .map(|scroll| scroll.region.clone())
                .or_else(|| {
                    let near = |c: &&RegisteredControl<A::Msg>| {
                        let other = self.bounds_book.get(c.id.as_str());
                        other.map_or(i32::MAX, |r| {
                            let (dx, dy) = (r.center().0 - rect.center().0, r.y - rect.y);
                            dx.hypot(dy) as i32
                        })
                    };
                    peers().min_by_key(near).map(|c| c.region.to_string())
                })
                .unwrap_or_else(|| bar.pane.region_target_id().to_owned());
            let after = |c: &RegisteredControl<A::Msg>| {
                let other = self.bounds_book.get(c.id.as_str());
                c.pane == bar.pane && other.is_some_and(|other| other.y >= rect.bottom())
            };
            let at = self.controls.iter().position(after).unwrap_or_else(|| {
                let last = self.controls.iter().rposition(|c| c.pane == bar.pane);
                last.map_or(self.controls.len(), |last| last + 1)
            });
            let label = format!("Scroll {} sideways", bar.id);
            let mut ctrl = RegisteredControl::blank(
                ControlId::new(id),
                bar.pane,
                region.into(),
                label.clone(),
                label.to_lowercase(),
                YankSpec::navigation_only(),
                TargetKind::SidewaysBar {
                    source: bar.id.to_string(),
                },
            );
            ctrl.scroll_clip = area.map(|area| content_clip_id(area).into());
            self.controls.insert(at, ctrl);
        }
    }

    fn scroll_region_or_move(&mut self, dir: Dir2D, count: usize, cx: &mut Context<Self>) {
        if !dir.is_horizontal()
            && let Some(TargetKind::ScrollRegion { scroll_id }) =
                self.focused_control().map(|c| c.kind.clone())
            && let Some(handle) = self.content_scrolls.get(&scroll_id)
        {
            let scroll = ContentScrollInfo::measure(handle);
            let can_scroll = match dir {
                Dir2D::Down => scroll.offset_px + SCROLL_EDGE_EPS_PX < scroll.max_offset_px,
                Dir2D::Up => scroll.offset_px > SCROLL_EDGE_EPS_PX,
                _ => false,
            };
            if can_scroll {
                let sign = if dir == Dir2D::Down { 1.0 } else { -1.0 };
                self.scroll_content_by(&scroll_id, sign * 48.0 * (count.max(1) as f32), cx);
                return;
            }
            // A held key must not run on into the control after the text.
            if self.held {
                return;
            }
            if let Some(bar) = self.bar_inside(&scroll_id, dir) {
                self.set_focus_id(bar, cx);
                return;
            }
        }
        self.move_directional(dir, count, cx);
    }

    fn defer_field(&mut self, id: String, click: Option<gpui::Point<gpui::Pixels>>) {
        self.pending_vim_field = Some(PendingField {
            id,
            click,
            insert: false,
            layer: self.overlays.top().map(|f| f.id.clone()),
        });
    }

    fn try_enter_vim_field_by_id(
        &mut self,
        id: &str,
        click: Option<gpui::Point<gpui::Pixels>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .active_controls()
            .any(|c| c.id.as_str() == id && c.field_edit.is_some())
        {
            return false;
        }
        if !self.active_fields().contains_key(id) {
            return false;
        }
        if let Some(position) = click {
            self.click_vim_field(id.to_owned(), position, cx);
        } else {
            self.set_focus_id_no_reveal(id.to_owned());
            self.start_vim_edit(None, cx);
            self.correction = self
                .active_vim_entity()
                .map(|e| (id.to_owned(), e.read(cx).display_value()));
        }
        true
    }

    // Tab follows registration order within the pane or dialog. It can
    // move through choices and actions without activating them.
    fn form_stops(&self) -> Vec<&RegisteredControl<A::Msg>> {
        self.active_controls()
            .filter(|c| c.pane == self.active_pane && !c.kind.is_bar())
            .collect()
    }

    fn tab_in_form(&mut self, backwards: bool, cx: &mut Context<Self>) -> bool {
        let editing = matches!(self.mode, ModalMode::VimEdit { .. });
        if editing {
            if self.editing_cell.is_some()
                || self.active_vim_entity().is_none_or(|e| {
                    let field = e.read(cx);
                    field.takes_tab()
                        || !matches!(
                            field.submode(),
                            EmbeddedVimSubmode::Insert | EmbeddedVimSubmode::Normal
                        )
                })
            {
                return false;
            }
        } else if !self.can_focus_control() {
            return false;
        }
        let stops = self.form_stops();
        if stops.len() < 2
            || !stops
                .iter()
                .any(|c| matches!(c.kind, TargetKind::VimField { .. }))
        {
            return false;
        }
        let Some(index) = stops.iter().position(|c| c.id.as_str() == self.focused_id) else {
            return false;
        };
        let step = FormStep::Tab {
            origin: self.focused_id.clone(),
            index,
            backwards,
        };
        if editing {
            // A commit may remove a field, add a choice, open a dialog or
            // return to an invalid value. Resolve the next stop after layout.
            if self.commit_before_move(cx) {
                self.pending_step = Some(step);
            }
        } else {
            self.finish_step(step, cx);
        }
        true
    }

    /// Take this step once the next frame has registered its controls.
    fn wait_for(&mut self, step: FormStep) {
        self.pending_step = Some(step);
        self.step_waits = true;
    }

    fn cancel_step(&mut self) {
        self.pending_step = None;
        if std::mem::take(&mut self.step_waits) && !self.waiting_keys.is_empty() {
            self.waiting_keys.clear();
            self.set_status("The focus moved \u{b7} Skipped the keys before that".into());
        }
    }

    fn end_wait(&mut self, done: bool, cx: &mut Context<Self>) {
        self.step_waits = false;
        if !done && !self.waiting_keys.is_empty() {
            self.waiting_keys.clear();
            let why = self.status_msg.clone();
            self.set_status(format!("{why} \u{b7} Skipped the keys after it"));
        }
        cx.notify();
    }

    /// True when the key has to wait for a step before it.
    fn queue_key(&mut self, event: &KeyDownEvent) -> bool {
        let waits = self.step_waits || !self.replays_keys && !self.waiting_keys.is_empty();
        if waits && !event.is_held {
            self.waiting_keys.push_back(event.keystroke.clone());
        }
        waits
    }

    fn replay_keys(entity: &WeakEntity<Self>, window: &mut Window, cx: &mut App) {
        let next = |shell: &mut Self, _: &mut Context<Self>| {
            let key = (!shell.step_waits).then(|| shell.waiting_keys.pop_front());
            shell.replays_keys = matches!(key, Some(Some(_)));
            key.flatten()
        };
        while let Ok(Some(key)) = entity.update(cx, next) {
            window.dispatch_keystroke(key, cx);
        }
    }

    fn finish_step(&mut self, step: FormStep, cx: &mut Context<Self>) {
        let (origin, index, backwards) = match step {
            FormStep::Submit => {
                let entity = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = entity.update(cx, Self::press_submit);
                });
                return;
            }
            FormStep::Tab {
                origin,
                index,
                backwards,
            } => (origin, index, backwards),
            FormStep::Restore { again, .. } => {
                let entity = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = entity.update(cx, |shell, cx| {
                        let done = shell.step_history(again, false, cx);
                        shell.end_wait(done, cx);
                    });
                });
                return;
            }
            FormStep::Type => {
                let done = self.type_in_some_field(cx);
                return self.end_wait(done, cx);
            }
            FormStep::Visit(visit) => {
                let done = self.finish_visit(visit, cx);
                return self.end_wait(done, cx);
            }
        };
        if !self.can_focus_control() || self.focused_id != origin {
            return;
        }
        let stops = self.form_stops();
        let n = stops.len();
        if n == 0 {
            return;
        }
        let at = stops.iter().position(|c| c.id.as_str() == origin);
        let index = at.unwrap_or(index.min(n));
        let next = if backwards {
            (index + n - 1) % n
        } else {
            (index + usize::from(at.is_some())) % n
        };
        let table = stops[next].row_table();
        let own = self.focused_control().and_then(|c| c.row_table());
        let way_in = table.filter(|_| table != own);
        let way_in = way_in.and_then(|table| self.way_into(table));
        let next = way_in.unwrap_or(stops[next]).id.as_str();
        self.focus_form_target(self.stop_on_arrival(next), cx);
    }

    fn submit_control(&self) -> Option<&RegisteredControl<A::Msg>> {
        self.active_controls()
            .find(|c| c.submits && c.pane == self.active_pane)
    }

    /// The commit can correct a field, open a dialog or change what the
    /// button sends, so press the button of the next layout.
    fn submit_form(&mut self, cx: &mut Context<Self>) {
        let editing = matches!(self.mode, ModalMode::VimEdit { .. });
        if (editing || self.can_focus_control())
            && self.submit_control().is_some()
            && (!editing || self.commit_before_move(cx))
        {
            self.pending_step = Some(FormStep::Submit);
            cx.notify();
        }
    }

    fn press_submit(&mut self, cx: &mut Context<Self>) {
        if !self.can_focus_control() {
            return;
        }
        let Some(msg) = self.submit_control().and_then(|c| c.on_activate.clone()) else {
            return;
        };
        if std::mem::take(&mut self.unread_change) {
            self.set_status("The dialog changed · Ctrl+Enter again to submit".into());
        } else {
            self.set_status(String::new());
            self.dispatch_app_msg(msg, cx);
        }
        cx.notify();
    }

    /// Go to the next field of the form that has a problem or is empty,
    /// wrapping at the end so a jump from the buttons still reaches the first.
    fn visit_field(&mut self, visit: FieldVisit, cx: &mut Context<Self>) {
        if self.has_undrawn_rows() {
            self.wait_for(FormStep::Visit(visit));
            cx.notify();
        } else {
            self.finish_visit(visit, cx);
        }
    }

    fn finish_visit(&mut self, visit: FieldVisit, cx: &mut Context<Self>) -> bool {
        let FieldVisit {
            backwards,
            is_problem,
        } = visit;
        let wanted = |c: &RegisteredControl<A::Msg>| {
            if is_problem {
                c.marks.error.is_some()
            } else {
                c.marks.missing
            }
        };
        let none = if is_problem {
            "No errors"
        } else {
            "No required field is empty"
        };
        let stops = self.form_stops();
        let n = stops.len();
        let at = stops.iter().position(|c| c.id.as_str() == self.focused_id);
        let next = (1..=n)
            .map(|step| match (at, backwards) {
                (Some(at), false) => (at + step) % n,
                (Some(at), true) => (at + n - step) % n,
                (None, false) => step - 1,
                (None, true) => n - step,
            })
            .find(|i| wanted(stops[*i]));
        if let Some(next) = next {
            let id = stops[next].id.as_str().to_owned();
            let why = stops[next].marks.error.clone();
            self.set_focus_id(id, cx);
            self.set_status(why.unwrap_or_default());
        } else {
            self.set_status(none.into());
        }
        next.is_some()
    }

    fn note_field(&mut self) {
        let id = self.focused_id.clone();
        match self.overlays.top_mut() {
            Some(layer) => layer.spec.last_field = id,
            None => self.last_field = id,
        }
    }

    fn field_for_typing(&self) -> Option<String> {
        let last = self
            .overlays
            .top()
            .map_or(&self.last_field, |layer| &layer.spec.last_field);
        let fields = || {
            self.active_controls()
                .filter(|c| matches!(c.kind, TargetKind::VimField { .. }))
        };
        fields()
            .find(|c| c.id.as_str() == last)
            .or_else(|| fields().find(|c| c.pane == self.active_pane))
            .or_else(|| fields().next())
            .map(|c| c.id.as_str().to_owned())
    }

    fn type_in_last_field(&mut self, cx: &mut Context<Self>) {
        let last = match self.overlays.top() {
            Some(layer) => &layer.spec.last_field,
            None => &self.last_field,
        };
        if self.locate(last).is_none() && self.has_undrawn_rows() {
            self.wait_for(FormStep::Type);
            cx.notify();
        } else {
            self.type_in_some_field(cx);
        }
    }

    fn type_in_some_field(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.field_for_typing() else {
            self.set_status("No field here".into());
            return false;
        };
        self.set_focus_id_no_reveal(id);
        self.enter_vim_field(Some("i"), cx);
        true
    }

    fn entry_keys(&self) -> Option<&'static str> {
        (self.ux.field_coupling != sable_core::core::FieldCoupling::TwoTier).then_some("i")
    }

    // Field entry already reveals the caret. A second reveal before
    // layout applies the same scroll delta twice, hiding the first line.
    fn focus_form_target(&mut self, id: String, cx: &mut Context<Self>) -> bool {
        self.set_focus_id_no_reveal(id);
        if self
            .focused_control()
            .is_some_and(|c| matches!(c.kind, TargetKind::VimField { .. }))
        {
            self.enter_vim_field(self.entry_keys(), cx);
            true
        } else {
            self.reveal_focused_in_scroll(cx);
            cx.notify();
            false
        }
    }

    fn enter_vim_field(&mut self, enter_cmd: Option<&str>, cx: &mut Context<Self>) {
        // Enter and i start a new interaction. A previous receipt can
        // otherwise cover the mode instructions for ten seconds. An app
        // focusing an error field can still supply its own explanation.
        self.set_status(String::new());
        self.start_vim_edit(enter_cmd, cx);
    }

    fn start_vim_edit(&mut self, enter_cmd: Option<&str>, cx: &mut Context<Self>) {
        let Some(ent) = self.active_fields().get(&self.focused_id).cloned() else {
            return;
        };
        // The same field ID can belong to the next record.
        self.correction = None;
        // An incoming correction ends the previous gesture. An x typed
        // in Insert would otherwise repeat as a deletion in Vim Normal.
        self.retire_press();
        self.note_field();
        self.reveal_focused_in_scroll(cx);
        let sub = ent.update(cx, |s, _| {
            s.enter_edit(enter_cmd);
            s.submode()
        });
        self.mode = ModalMode::VimEdit { submode: sub };
        cx.notify();
    }

    fn enter_inline_cell_edit(&mut self, keys: Option<&str>, cx: &mut Context<Self>) {
        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        let edit = ctrl.cell_edit(self.part);
        let (Some(tid), Some(row_key), Some((initial_val, _))) =
            (ctrl.table_id, ctrl.table_row_key, edit)
        else {
            return;
        };
        self.editing_cell = Some((tid, row_key));
        let sub = self.cell_editor.update(cx, |st, _| {
            st.set_value(&initial_val);
            st.enter_edit(keys);
            st.submode()
        });
        self.mode = ModalMode::VimEdit { submode: sub };
        self.set_status(String::new());
        cx.notify();
    }

    // With every row filtered out, Esc first undoes the filter. Clearing
    // the marks there would discard a batch the user cannot see.
    fn table_hidden_by_filter(&self) -> Option<&'static str> {
        self.focused_table().filter(|table| {
            self.table_filters.contains_key(table)
                && self
                    .table_row_order
                    .get(table)
                    .is_some_and(|rows| rows.is_empty())
        })
    }

    fn undo_empty_filter(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(table) = self.table_hidden_by_filter() else {
            return false;
        };
        self.apply_table_filter(table, "");
        if let Some((_, row)) = self.filter_origin.take().filter(|(t, _)| *t == table) {
            self.request_focus(row, None, cx);
        }
        true
    }

    fn clear_marks(&mut self) {
        let Some(table) = self.focused_table() else {
            return self.ask_for_row();
        };
        let marked = self
            .table_selections
            .get(table)
            .map_or(0, SelectionSet::len);
        if marked == 0 {
            self.set_status("No marked rows".into());
        } else {
            self.change_marks(table, SelectionSet::clear);
            let marks = if marked == 1 { "mark" } else { "marks" };
            self.set_status(format!("Cleared {marked} {marks} · u undo"));
        }
    }

    fn show_marks(&mut self, table: &'static str) {
        self.set_status(self.mark_count(table));
        self.status_marks = Some(table);
    }

    fn mark_count(&self, table: &'static str) -> String {
        let Some(marked) = self.table_selections.get(table) else {
            return String::new();
        };
        let total = marked.len();
        let here = self.table_row_order.get(table).map_or(0, |rows| {
            rows.iter().filter(|key| marked.contains(key)).count()
        });
        if here < total {
            format!("{total} marked in total · {here} in filter")
        } else {
            // The table footer follows changes between row and cell mode.
            // A temporary status can outlast the shortcut it would advertise.
            format!("{total} selected")
        }
    }

    fn toggle_mark_or_control(&mut self, cx: &mut Context<Self>) {
        let Some(ctrl) = self.focused_control().cloned() else {
            return;
        };
        let turns = matches!(ctrl.kind, TargetKind::Toggle | TargetKind::Choice);
        let row = self
            .focused_row()
            .map(|(table, key)| (table, key.to_owned()));
        if let Some((tid, row_key)) = row.filter(|_| !turns) {
            if self.reveal_hidden_action("mark", cx) {
                return;
            }
            let valid = self.table_row_order.get(tid).cloned().unwrap_or_default();
            self.change_marks(tid, |marks| {
                marks.toggle(&row_key, &valid);
            });
            self.last_change = Some(Repeat::Flip);
            cx.notify();
            return;
        }
        if turns {
            self.activate_focused(cx);
        }
    }

    fn yank_focused_or_selection(&mut self, cx: &mut Context<Self>) {
        // 1. Visual range yank (in view order)
        if matches!(self.mode, ModalMode::UiVisual { .. }) {
            let vkeys = self.current_visual_keys();
            if let Some(tid) = self.active_table_id()
                && let Some(hook) = self.table_yank_hooks.get(tid).cloned()
                && let Some(composed) = hook(&vkeys)
            {
                self.yank_payload(&composed, cx);
            }
            self.end_range();
            cx.notify();
            return;
        }
        // 2. The focused cell
        if let Some(value) = self
            .focused_control()
            .and_then(|c| c.cell_yank(self.part))
            .cloned()
        {
            self.yank_payload(&YankPayload::inline(value), cx);
            return;
        }
        // 3. Persistent SelectionSet yank (strictly in sorted + filtered view order!)
        if let Some(ctrl) = self.focused_control()
            && let Some(tid) = ctrl.table_id
            && let Some(sel) = self.table_selections.get(tid)
            && !sel.is_empty()
            && let Some(order) = self.table_row_order.get(tid)
        {
            let keys: Vec<String> = order.iter().filter(|k| sel.contains(k)).cloned().collect();
            if let Some(hook) = self.table_yank_hooks.get(tid).cloned()
                && let Some(composed) = hook(&keys)
            {
                self.yank_payload(&composed, cx);
                return;
            }
        }
        // 4. Single focused control canonical yank
        if let Some(ctrl) = self.focused_control().cloned()
            && let Some(payload) = ctrl.yank.as_payload().cloned().or_else(|| {
                // The focus can reach a row before the row is drawn.
                let hook = self.table_yank_hooks.get(ctrl.table_id?)?;
                hook(&[ctrl.table_row_key.clone()?])
            })
            && !self.reveal_hidden_action("copy", cx)
        {
            self.yank_payload(&payload, cx);
        }
    }

    fn remember_search_origin(&mut self) {
        self.remember_row();
        let mut origin = self.snapshot_focus();
        if self.overlays.is_empty()
            && let Some(id) = self
                .command_bars
                .iter()
                .find(|bar| bar.id == origin.target_id)
                .and_then(CommandBar::destination)
        {
            origin.target_id = id.to_owned();
        }
        self.search_origin_focus = Some(origin);
    }

    fn search_rule(&self, needle: &str) -> SearchMatch {
        let rule = SearchMatch::for_targets(
            self.active_controls().map(|c| c.search_haystack.as_str()),
            needle,
        );
        // A command named in More also beats a guess, so the query means
        // the same at every width.
        if rule == SearchMatch::Fuzzy && self.hidden_command(needle).is_some() {
            SearchMatch::Contains
        } else {
            rule
        }
    }

    fn current_search_rule(&self) -> SearchMatch {
        self.search_rule(match &self.mode {
            ModalMode::Search { query, .. } => query,
            _ => &self.last_search,
        })
    }

    fn search_hits(&self, needle: &str) -> Vec<String> {
        let search = self.search_rule(needle);
        self.active_controls()
            .filter(|c| search.accepts(&c.search_haystack, needle))
            .map(|c| c.id.as_str().to_owned())
            .collect()
    }

    // Start from the control the user searched from. The top of the screen
    // often has a button, such as Update Bern, that names the same thing.
    fn first_search_hit(&self, hits: &[String]) -> Option<String> {
        let origin = self.search_origin_focus.as_ref()?.target_id.as_str();
        self.nearest_hit(hits, origin, true)
    }

    fn nearest_hit(&self, hits: &[String], origin: &str, forward: bool) -> Option<String> {
        let place = |id: &str| self.active_controls().position(|c| c.id.as_str() == id);
        let origin = place(origin);
        let near = if forward {
            hits.iter().find(|id| place(id) >= origin)
        } else {
            hits.iter()
                .rev()
                .find(|id| origin.is_none() || place(id) <= origin)
        };
        near.or(if forward { hits.first() } else { hits.last() })
            .cloned()
    }

    fn search_result(&self, query: &str) -> String {
        let needle = query.trim();
        if needle.is_empty() {
            "Esc cancel".into()
        } else if let Some(label) = self.parked_search_result(needle) {
            format!("More · {label}")
        } else {
            let hits = self.search_hits(needle).len();
            self.hidden_command(needle)
                .filter(|_| hits == 0)
                .unwrap_or_else(|| Self::match_count(hits))
        }
    }

    // Search moves focus among visible targets. Name the menu that holds
    // a command instead of claiming that it does not exist.
    fn hidden_command(&self, needle: &str) -> Option<String> {
        if !self.overlays.is_empty() {
            return None;
        }
        self.command_bars
            .iter()
            .flat_map(CommandBar::hidden)
            .find(|c| SearchMatch::Contains.accepts(&c.label, needle))
            .map(|c| format!("In More · {}", c.label))
    }

    fn match_count(count: usize) -> String {
        match count {
            0 => "No match".into(),
            1 => "1 match".into(),
            n => format!("{n} matches"),
        }
    }

    fn search_preview_matches(&self, needle: &str) -> bool {
        !needle.is_empty()
            && (self.parked_search_result(needle).is_some()
                || self
                    .focused_control()
                    .is_some_and(|c| self.search_rule(needle).accepts(&c.search_haystack, needle)))
    }

    // A menu result can move into More while the search is still active.
    fn parked_search_result(&self, needle: &str) -> Option<&str> {
        if !self.overlays.is_empty() {
            return None;
        }
        let bar = self
            .command_bars
            .iter()
            .find(|bar| bar.id == self.focused_id)?;
        let parked = bar.parked.as_deref()?;
        bar.hidden()
            .iter()
            .find(|c| c.id == parked && sable_match(&c.label, needle).is_some())
            .map(|c| c.label.as_str())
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
        self.undo_search_scroll(cx);
        // Search over ALL logical targets (including off-screen scrolled rows!)
        let matches = self.search_hits(needle);
        if matches.is_empty() {
            // The ring must not stay on a button that only matched the
            // beginning of the query.
            if !from_current
                && self.parked_search_result(needle).is_none()
                && let Some(origin) = self.search_origin_focus.clone()
            {
                self.restore_focus(origin);
            }
            self.set_status(
                self.hidden_command(needle)
                    .unwrap_or_else(|| format!("No match for /{needle}")),
            );
            return;
        }
        let target = if !from_current {
            let Some(hit) = self.first_search_hit(&matches) else {
                return;
            };
            hit
        } else if let Some(pos) = matches.iter().position(|id| id == &self.focused_id) {
            if forward {
                matches[(pos + 1) % matches.len()].clone()
            } else {
                matches[(pos + matches.len() - 1) % matches.len()].clone()
            }
        } else {
            self.nearest_hit(&matches, &self.focused_id, forward)
                .unwrap_or_else(|| matches[0].clone())
        };
        let found = matches.iter().position(|id| *id == target);
        self.go_to(&target, cx);
        if let Some(field) = self.active_fields().get(&self.focused_id).cloned() {
            let first = field.update(cx, |field, _| field.reveal_text(needle));
            if !from_current {
                self.search_scroll = Some((field, first));
            }
        }
        self.set_status(match (found, matches.len()) {
            (Some(i), n) if n > 1 => format!("/{needle} · {} of {n}", i + 1),
            (_, n) => format!("/{needle} · {}", Self::match_count(n)),
        });
    }

    // A cancelled or refined query leaves a message where the reader had it.
    fn undo_search_scroll(&mut self, cx: &mut Context<Self>) {
        if let Some((field, first)) = self.search_scroll.take() {
            field.update(cx, |field, _| field.scroll_idle_to(first));
        }
    }

    fn clear_picker_search(&mut self, cx: &mut Context<Self>) {
        if let Some(top) = self.overlays.top_mut()
            && let ActiveOverlaySpec::Picker(spec) = &top.spec.spec
        {
            top.spec.picker_query.clear();
            top.spec.picker_lost = false;
            top.spec.picker_selected = spec
                .entries
                .iter()
                .position(|e| Some(&e.key) == spec.active_key.as_ref())
                .unwrap_or_default();
            top.spec
                .panel_scroll
                .scroll_to_item(top.spec.picker_selected);
            cx.notify();
        }
    }

    fn handle_picker_key(&mut self, ks: &Keystroke, cx: &mut Context<Self>) {
        let raw = ks.key.as_str();
        if raw == "u" && ks.modifiers.control {
            self.clear_picker_search(cx);
            return;
        }
        let Some(top) = self.overlays.top_mut() else {
            return;
        };
        let ActiveOverlaySpec::Picker(ref spec) = top.spec.spec else {
            return;
        };
        let query = &top.spec.picker_query;
        let filtered = spec.overlay_matches(query);
        let len = filtered.len();
        let mut edited = None;
        // The next item has moved up into the place of the lost one.
        let lost = top.spec.picker_lost;
        let down = usize::from(!lost);
        match raw {
            "escape" => {
                self.dismiss_top_overlay(cx);
                return;
            }
            "enter" | "return" if lost => {
                self.set_status("That choice is gone".into());
                cx.notify();
                return;
            }
            "down" | "tab" if !(raw == "tab" && ks.modifiers.shift) => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + down) % len;
                }
            }
            "up" | "tab" => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + len - 1) % len;
                }
            }
            "n" | "j" if ks.modifiers.control => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + down) % len;
                }
            }
            "p" | "k" if ks.modifiers.control => {
                if len > 0 {
                    top.spec.picker_selected = (top.spec.picker_selected + len - 1) % len;
                }
            }
            "enter" | "return" => {
                if let Some((entry, _)) =
                    filtered.get(top.spec.picker_selected.min(len.saturating_sub(1)))
                {
                    let msg = entry.on_pick.clone();
                    self.accept_top_overlay(msg, cx);
                }
                return;
            }
            "backspace" => {
                let mut next = query.clone();
                next.pop();
                edited = Some(next);
            }
            "v" if ks.modifiers.control || ks.modifiers.platform => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    edited = Some(format!("{query}{}", text.replace(['\n', '\r', '\t'], " ")));
                }
            }
            _ => {
                if let Some(ch) = Self::printable_char(ks) {
                    edited = Some(format!("{query}{ch}"));
                }
            }
        }
        if let Some(next) = edited {
            // Filtering ignores surrounding spaces. They must not move
            // the highlighted row, especially when reopening an active key.
            if next.trim() != query.trim() {
                if next.trim().is_empty() {
                    self.clear_picker_search(cx);
                    return;
                }
                top.spec.picker_selected = 0;
            }
            top.spec.picker_query = next.trim_start().to_owned();
        }
        top.spec.picker_lost = false;
        top.spec
            .panel_scroll
            .scroll_to_item(top.spec.picker_selected);
        cx.notify();
    }

    // The painted height, which a short window keeps below the stored one.
    fn bottom_height(&self) -> f32 {
        self.bounds_book
            .get(PaneId::Bottom.region_target_id())
            .map_or(0., |r| r.h)
    }

    // The rows above keep at least half the height. A focused row could
    // otherwise shrink to nothing and still receive commands.
    fn bottom_split_is_full(&self) -> bool {
        let main = self
            .bounds_book
            .get(PaneId::Main.region_target_id())
            .map_or(0., |r| r.h);
        let bottom = self.bottom_height();
        bottom > 0. && bottom + 1. >= main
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
                self.set_status("Exited RESIZE mode".into());
            }
            ("tab", _) => {
                let next = SplitLayout::cycle_horizontal(horizontal_slot, &visible);
                self.mode = ModalMode::Resize {
                    horizontal_slot: next,
                };
            }
            (_, Some('=')) => {
                self.splits.reset_all();
                self.set_status("Equalized all H/V splits".into());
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
                    self.set_status(format!("RESIZE {} -> {px_v:.0}px", slot.label()));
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
                    self.set_status(format!("RESIZE {} -> {px_v:.0}px", slot.label()));
                }
            }
            ("up", _) | (_, Some('k')) if self.bottom_split_is_full() => {
                self.set_status("The lower pane fills half the window".into());
            }
            ("up", _) | (_, Some('k')) => {
                if let Some((slot, px_v)) = self.splits.resize_axis(
                    SplitAxis::Vertical,
                    1,
                    self.active_pane,
                    horizontal_slot,
                    &visible,
                ) {
                    self.set_status(format!("RESIZE {} -> {px_v:.0}px", slot.label()));
                }
            }
            ("down", _) | (_, Some('j')) => {
                self.splits
                    .bottom
                    .set_size(self.splits.bottom.size_px.min(self.bottom_height()));
                if let Some((slot, px_v)) = self.splits.resize_axis(
                    SplitAxis::Vertical,
                    -1,
                    self.active_pane,
                    horizontal_slot,
                    &visible,
                ) {
                    self.set_status(format!("RESIZE {} -> {px_v:.0}px", slot.label()));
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
                // This is a navigation request even when typed from a
                // toolbar. Preserve a surviving focused row by its key.
                if self
                    .focused_control()
                    .is_none_or(|c| c.table_id != Some(tid) || c.table_row_key.is_none())
                {
                    self.return_table = Some(tid);
                }
                // Esc on an empty result returns to the row left behind.
                // Correcting a query that matched nothing keeps that row.
                // An older filter must not supply it.
                let row = self
                    .focused_control()
                    .filter(|c| c.table_id == Some(tid) && c.table_row_key.is_some())
                    .map(|row| (tid, row.id.as_str().to_owned()));
                let correcting = self.table_filters.contains_key(tid)
                    && self
                        .table_row_order
                        .get(tid)
                        .is_some_and(|rows| rows.is_empty());
                if row.is_some() || !correcting {
                    self.filter_origin = row;
                }
                self.apply_table_filter(tid, if q == "clear" { "" } else { q });
            }
            cx.notify();
            return;
        }
        if let Some(name) = cmd.strip_prefix("theme ").map(str::trim)
            && !name.is_empty()
        {
            self.set_status(if cx.select_theme(name) {
                theme_status(cx)
            } else {
                format!("Unknown theme `{name}`")
            });
            cx.notify();
            return;
        }
        if let Some(rest) = cmd.strip_prefix("sort") {
            let col = rest.trim();
            if let Some(tid) = self.active_table_id() {
                if col.is_empty() || col == "none" {
                    self.table_sorts.remove(tid);
                    self.set_status(format!("Cleared sort on {tid}"));
                    cx.notify();
                } else {
                    let key = self.sort_key_for_command(tid, col).unwrap_or(col);
                    self.cycle_table_sort(tid, key, cx);
                }
            }
            return;
        }
        // Check app-registered Ex commands first
        for ex in self.app.ex_commands() {
            if let Some(msg) = (ex.on_run)(cmd) {
                if self.has_lost_row() {
                    self.set_status(TARGET_CHANGED.into());
                } else {
                    self.dispatch_app_msg(msg, cx);
                }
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
            "maximize" => self.run_shell_command("win-maximize", cx),
            "bottom" | "split bottom" => self.run_shell_command("win-toggle-bottom", cx),
            "aside" | "split aside" => self.run_shell_command("win-toggle-aside", cx),
            "sidebar" | "split sidebar" => self.run_shell_command("win-toggle-sidebar", cx),
            "theme" => self.run_shell_command("toggle-theme", cx),
            "dark" => {
                cx.set_theme_mode(ThemeMode::Dark);
                self.set_status(theme_status(cx));
            }
            "light" => {
                cx.set_theme_mode(ThemeMode::Light);
                self.set_status(theme_status(cx));
            }
            "noh" | "clear" => self.run_shell_command("search-clear", cx),
            "capture" => self.run_shell_command("capture-resume", cx),
            "help" | "?" => self.open_help_overlay(cx),
            other => {
                let mut screens = self.screens.iter().filter(|_| self.has_tabs());
                if let Some(sc) = screens.find(|s| s.slug == other) {
                    let sid = sc.id;
                    self.switch_screen(sid, cx);
                } else {
                    self.set_status(format!("Unknown command :{other}"));
                }
            }
        }
    }

    fn expire_local_commands(&mut self, reason: String) {
        let id = OverlayId::new(PALETTE);
        if self.pending_local.is_none()
            && self.pending_leader.is_empty()
            && !self.overlays.contains(&id)
        {
            return;
        }
        let reason = if reason.trim().is_empty() {
            "No longer available".into()
        } else {
            reason
        };
        let current = self.app.local_keymap(self.screen);
        let retained =
            |key: char, label: &str| current.lookup(key).is_some_and(|b| b.label == label);
        let everywhere = self.app.leader_keymap();
        let retained_everywhere = |keys: &str, label: &str| {
            let mut bound = everywhere.entries().iter();
            bound.any(|b| b.keys == keys && b.label == label)
        };
        for b in &mut self.pending_leader {
            if matches!(b.msg, ShellOrAppMsg::App(_)) && !retained_everywhere(&b.keys, &b.label) {
                b.msg = ShellOrAppMsg::Expired(reason.clone());
            }
        }
        if let Some(guide) = &mut self.pending_local {
            for b in guide {
                if matches!(b.msg, ShellOrAppMsg::App(_)) && !retained(b.key, &b.label) {
                    b.msg = ShellOrAppMsg::Expired(reason.clone());
                }
            }
        }
        // Preserve order, search matches and cursor. Deleting the selected
        // entry here would let Return activate the next command instead.
        if let Some(mut body) = self
            .overlays
            .frames()
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.spec.clone())
            && let ActiveOverlaySpec::Picker(picker) = &mut body.spec
        {
            for entry in &mut picker.entries {
                let gone = if let Some(keys) = entry.key.strip_prefix("leader:") {
                    !retained_everywhere(keys, &entry.label)
                } else {
                    entry
                        .key
                        .strip_prefix("local:")
                        .and_then(|k| k.parse::<char>().ok())
                        .is_some_and(|key| !retained(key, &entry.label))
                };
                if gone && matches!(entry.on_pick, ShellOrAppMsg::App(_)) {
                    // Keep the original label and keys for layout while the
                    // palette is open. The action and its payload are retired.
                    entry.yank = YankPayload::inline(reason.clone());
                    entry.on_pick = ShellOrAppMsg::Expired(reason.clone());
                }
            }
            self.overlays.replace(&id, body);
        }
    }

    fn run_local_command(
        &mut self,
        command: LocalBinding<ShellOrAppMsg<A::Msg>>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(any(test, feature = "testkit"))]
        let run = crate::key_log::Run::start(|| self.app.observe());
        self.dispatch_shell_or_app(command.msg, cx);
        #[cfg(any(test, feature = "testkit"))]
        if let Some(run) = run {
            let screen = self.current_screen_spec().title;
            let field = self.field_for_typing();
            run.finish(screen, command.key, &command.label, &self.app, field);
        }
    }

    fn start_local_leader(&mut self) {
        self.range_behind = self.range_anchor().map(Some);
        // Keep the displayed command and its message together. A worker may
        // replace the binding between the prefix and the second key.
        self.pending_local = Some(
            self.app
                .local_keymap(self.screen)
                .into_entries()
                .into_iter()
                .map(|b| LocalBinding {
                    key: b.key,
                    label: b.label,
                    msg: ShellOrAppMsg::App(b.msg),
                    shared: b.shared,
                })
                .collect(),
        );
        self.mode = ModalMode::UiNormal {
            count: None,
            pending: Some(PendingUiChord::LocalLeader(Vec::new())),
            drilled_in: false,
        };
    }

    /// Keep the commands that the Space menu shows, as [Self::start_local_leader]
    /// does. A dialog keeps the app's own out of reach.
    fn start_leader(&mut self) {
        self.pending_leader = if self.overlays.is_empty() {
            self.app
                .leader_keymap()
                .into_entries()
                .into_iter()
                .map(|b| LeaderBinding {
                    keys: b.keys,
                    label: b.label,
                    msg: ShellOrAppMsg::App(b.msg),
                })
                .collect()
        } else {
            Vec::new()
        };
        self.mode = ModalMode::UiNormal {
            count: None,
            pending: Some(PendingUiChord::Leader(Vec::new())),
            drilled_in: false,
        };
    }

    pub(crate) fn leader_help(&self) -> Vec<(String, String)> {
        let app = self.app.leader_keymap().into_entries();
        app.into_iter()
            .map(|b| (format!("SPC {}", b.keys), b.label))
            .chain(
                ShellCmd::ALL
                    .iter()
                    .filter(|c| self.show_ux_toggles || !c.is_ux_toggle())
                    .filter(|c| self.has_tabs() || !c.changes_screen())
                    .map(|c| (c.keys(), c.label().to_owned())),
            )
            .collect()
    }

    fn leader_prefix(&self) -> Option<&[String]> {
        match &self.mode {
            ModalMode::UiNormal {
                pending: Some(PendingUiChord::Leader(prefix)),
                ..
            } => Some(prefix),
            _ => None,
        }
    }

    fn leader_menu(&self, prefix: &[String]) -> Vec<WhichKeyEntry> {
        let sable = ShellCmd::ALL
            .iter()
            .filter(|cmd| self.is_shell_cmd_visible(**cmd))
            .filter_map(|cmd| Some((cmd.leader()?, cmd.label())));
        let app = self
            .pending_leader
            .iter()
            .filter(|b| matches!(b.msg, ShellOrAppMsg::App(_)))
            .map(|b| (b.keys.as_str(), b.label.as_str()));
        let bindings: Vec<_> = sable
            .chain(app)
            .map(|(keys, label)| BindingSpec::new(keys, label).leader(keys))
            .collect();
        let prefix: Vec<&str> = prefix.iter().map(String::as_str).collect();
        leader_entries(&bindings, &prefix, &universal_leader_groups())
    }

    fn handle_leader_key(&mut self, mut path: Vec<String>, key: &str, cx: &mut Context<Self>) {
        let on_page = self.overlays.is_empty();
        if on_page && path.is_empty() && key == "m" {
            self.start_local_leader();
            cx.notify();
            return;
        }
        let changes_screen = on_page && path.is_empty() && self.has_tabs();
        if changes_screen && key == "tab" {
            self.mode = self.rest_mode();
            self.switch_screen(self.previous_screen, cx);
            return;
        }
        if changes_screen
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
        if let Some(at) = self.pending_leader.iter().position(|b| b.keys == joined) {
            let command = self.pending_leader.swap_remove(at);
            self.mode = self.rest_mode();
            self.set_status(String::new());
            self.dispatch_shell_or_app(command.msg, cx);
            cx.notify();
            return;
        }
        let bindings = universal_leader_bindings();
        if let Some(exact) = bindings
            .iter()
            .find(|b| b.leader.as_deref() == Some(joined.as_str()))
        {
            let id = exact.id.clone();
            if ShellCmd::from_id(&id).is_some_and(|c| !self.is_shell_cmd_visible(c)) {
                self.mode = self.rest_mode();
                self.set_status(format!("SPC {joined} is undefined"));
                cx.notify();
                return;
            }
            self.mode = self.rest_mode();
            self.run_shell_command(&id, cx);
            return;
        }
        let prefix = format!("{joined} ");
        let app_keys = self.pending_leader.iter().map(|b| b.keys.as_str());
        if bindings
            .iter()
            .filter_map(|b| b.leader.as_deref())
            .chain(app_keys)
            .any(|keys| keys.starts_with(&prefix))
        {
            self.mode = ModalMode::UiNormal {
                count: None,
                pending: Some(PendingUiChord::Leader(path)),
                drilled_in: false,
            };
        } else {
            self.mode = self.rest_mode();
            self.set_status(format!("SPC {joined} is undefined"));
        }
        cx.notify();
    }

    fn capture_key(ks: &Keystroke) -> Option<CaptureKey> {
        match ks.key.as_str() {
            "enter" | "return" => Some(CaptureKey::Enter),
            "backspace" => Some(CaptureKey::Backspace),
            _ if ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform => None,
            _ => Self::printable_char(ks).map(CaptureKey::Char),
        }
    }

    // Chords and actions require a fresh press. Motion, text input, and
    // ordinary Vim editing keep the repeat behavior of their own modes.
    fn needs_fresh_press(&self, ks: &Keystroke) -> bool {
        let raw = ks.key.as_str();
        if matches!(raw, "escape" | "f8" | "tab")
            || (ks.modifiers.control && matches!(raw, "q" | "enter" | "return"))
        {
            return true;
        }
        if let Some(feedback) = self.feedback.as_ref().filter(|f| f.active) {
            return feedback.needs_fresh_press(raw);
        }
        if let Some(read) = &self.reading {
            return read.hints.is_some() && Self::printable_char(ks).is_some();
        }
        match self.mode {
            ModalMode::Hint(_) => Self::printable_char(ks).is_some(),
            ModalMode::UiNormal {
                pending: Some(_), ..
            } => true,
            ModalMode::UiNormal { .. } | ModalMode::UiVisual { .. } => {
                if self
                    .overlays
                    .top()
                    .is_some_and(|o| matches!(o.spec.spec, ActiveOverlaySpec::Picker(_)))
                {
                    return false;
                }
                (ks.modifiers.control && raw == "p")
                    || matches!(raw, "enter" | "return" | "space" | "f1" | "f2" | "f3")
                    || Self::printable_char(ks).is_some_and(|ch| !"hjklHJKLnN{}".contains(ch))
            }
            ModalMode::Capture => self
                .app
                .capture(self.screen)
                .zip(Self::capture_key(ks))
                .is_some_and(|(spec, key)| spec.lookup(key).is_some()),
            _ => false,
        }
    }

    /// The number pad reports `add` and `subtract`.
    fn zoom_key(ks: &Keystroke) -> Option<ShellCmd> {
        let held = ks.modifiers.control || ks.modifiers.platform;
        match ks.key.as_str() {
            _ if !held || ks.modifiers.alt => None,
            "+" | "=" | "add" => Some(ShellCmd::ZoomIn),
            "-" | "subtract" => Some(ShellCmd::ZoomOut),
            "0" => Some(ShellCmd::ZoomNormal),
            _ => None,
        }
    }

    pub fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_key();
        self.handle_key_down(event, window, cx);
        self.end_key(cx);
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Consume all keystrokes by default; only Insert-submode printable keys
        // explicitly re-enable propagation so GPUI dispatches them through the
        // paint-phase EntityInputHandler.
        cx.stop_propagation();
        if self.queue_key(event) {
            return;
        }
        let ks = &event.keystroke;
        let raw = ks.key.as_str();

        // A hint may have opened an editor or search picker. Its final
        // key belongs to the gesture even after the mode changes.
        self.held = event.is_held;
        if event.is_held {
            if self.block_repeats || self.needs_fresh_press(ks) {
                return;
            }
        } else {
            self.block_repeats = self.needs_fresh_press(ks);
        }
        let is_lost = self.consume_interrupted_tag(ks) || self.swallow_lost_typing(ks, cx);
        if self.feedback.is_some() && !event.is_held && raw != "f8" {
            self.remember_key(ks, is_lost);
        }
        if is_lost {
            cx.notify();
            return;
        }
        if self.zoom_status {
            self.set_status(String::new());
        }
        // A zoom leaves the mode, the draft and a chord in progress alone.
        if let Some(cmd) = Self::zoom_key(ks)
            && !self.feedback.as_ref().is_some_and(|f| f.active)
        {
            self.zoom_by(cmd, cx);
            return;
        }
        self.pending_step = None;
        self.pending_focus = None;
        // Editing can turn Fix into Save between two pointer presses.
        self.press_target = PressTarget::Expired;

        // A held Enter must not re-activate the next target, including a
        // newly opened editor. Only multiline Insert repeats a line break.
        if event.is_held && matches!(raw, "enter" | "return") {
            match self.mode {
                ModalMode::UiNormal { .. } | ModalMode::UiVisual { .. } => return,
                ModalMode::VimEdit { submode }
                    if submode != EmbeddedVimSubmode::Insert
                        || !self
                            .active_vim_entity()
                            .is_some_and(|e| e.read(cx).is_multiline()) =>
                {
                    return;
                }
                _ => {}
            }
        }

        self.region_reveal = None;
        if let Some(table) = self.focused_control().and_then(|c| c.row_table()) {
            let own = format!("clip:table:{table}");
            // The focus can be on a row that no frame has scrolled to yet.
            let log = self.logs.get(&own);
            self.focus_restored |=
                log.is_some_and(|log| log.window.borrow_mut().take_new().is_some());
            self.end_reveal(&own);
        }
        if self.feedback.is_some() && self.handle_feedback_key(ks, cx) {
            return;
        }

        if self.handle_text_key(event, cx) {
            return;
        }
        if self.refuse_lost_key(ks) {
            cx.notify();
            return;
        }

        // An app-owned selection (for example a link paragraph) exposes
        // its current value as the focused target's normal yank payload.
        let copy = raw == "c" && (ks.modifiers.control || ks.modifiers.platform);
        if copy && self.mode.is_quiescent() && !self.picker_open() {
            self.yank_focused_or_selection(cx);
            cx.notify();
            return;
        }

        // 1. Hint mode (works inside every overlay too!)
        if let ModalMode::Hint(mut sess) = self.mode.clone() {
            match raw {
                "escape" => {
                    self.mode = self.rest_mode();
                    self.set_status("Cancelled hints".into());
                }
                "backspace" => {
                    sess.backspace();
                    self.set_hints(sess, cx);
                }
                _ => {
                    if let Some(ch) = Self::printable_char(ks) {
                        let ch = ch.to_ascii_lowercase();
                        // A rapid chain keeps the tags on screen. Bind each new
                        // gesture to the jobs visible at its first letter.
                        if sess.action.is_persistent() && sess.prefix.is_empty() {
                            for item in sess.items.iter().filter(|i| i.label.starts_with(ch)) {
                                self.bind_hint(&item.id, &item.label);
                            }
                        }
                        match sess.step_char(ch) {
                            HintStepOutcome::Resolved { id, action } => {
                                if action.is_persistent() {
                                    self.set_hints(sess, cx);
                                }
                                self.execute_hint_action(&id, action, cx);
                            }
                            HintStepOutcome::Narrowed { .. } => self.set_hints(sess, cx),
                            HintStepOutcome::InvalidKey => {
                                // A retired tag still consumes its last letter.
                                // Leaving its prefix active can turn the next
                                // full tag into a different command.
                                let tag = format!("{}{ch}", sess.prefix);
                                if self.hints.values().any(|h| h.label == tag) {
                                    sess.prefix.clear();
                                    self.set_status(
                                        "Target changed · choose a new tag or Esc".into(),
                                    );
                                } else if self.hints.values().any(|h| h.label.starts_with(&tag)) {
                                    sess.prefix = tag;
                                    self.set_hints(sess, cx);
                                    return;
                                }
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
        if let ModalMode::Command { mut line, selected } = self.mode.clone() {
            let completions = complete_ex_commands(&line, &self.app_ex_entries(cx));
            let direction = match raw {
                "up" => -1,
                "tab" if ks.modifiers.shift => -1,
                "down" | "tab" => 1,
                "n" if ks.modifiers.control => 1,
                "p" if ks.modifiers.control => -1,
                _ => 0,
            };
            match raw {
                "escape" => self.mode = self.rest_mode(),
                _ if direction != 0 => {
                    if !completions.is_empty() {
                        let selected = (selected as isize + direction)
                            .rem_euclid(completions.len() as isize)
                            as usize;
                        self.mode = ModalMode::Command { line, selected };
                        self.command_navigated = true;
                    }
                }
                "enter" | "return" => {
                    let chosen = completions
                        .get(selected)
                        .filter(|hit| self.use_completion(&line, &hit.command))
                        .map_or(line, |hit| hit.command.clone());
                    if chosen.ends_with(' ') {
                        self.edit_command_line(chosen);
                    } else {
                        self.mode = self.rest_mode();
                        self.execute_ex_command(&chosen, window, cx);
                    }
                }
                "backspace" => {
                    if line.pop().is_none() {
                        self.mode = self.rest_mode();
                    } else {
                        self.edit_command_line(line);
                    }
                }
                _ => {
                    if let Some(ch) = Self::printable_char(ks) {
                        line.push(ch);
                        self.edit_command_line(line);
                    }
                }
            }
            cx.notify();
            return;
        }

        // 4. Search mode (/)
        if let ModalMode::Search { mut query } = self.mode.clone() {
            match raw {
                "escape" => {
                    self.mode = self.rest_mode();
                    self.set_status(String::new());
                    self.undo_search_scroll(cx);
                    if let Some(orig) = self.search_origin_focus.take() {
                        self.restore_focus(orig);
                    }
                }
                "enter" | "return" => {
                    // Commit the preview. A reflow can put an earlier match
                    // on screen between typing a query and accepting it.
                    let needle = query.trim();
                    let matched = self.search_preview_matches(needle);
                    let origin = self.search_origin_focus.take();
                    if matched {
                        self.search_scroll = None;
                    } else {
                        self.undo_search_scroll(cx);
                    }
                    if !matched && let Some(origin) = origin {
                        self.restore_focus(origin);
                    }
                    self.set_status(if matched || needle.is_empty() {
                        String::new()
                    } else {
                        self.hidden_command(needle)
                            .unwrap_or_else(|| format!("No match for /{needle}"))
                    });
                    if !query.trim().is_empty() {
                        self.last_search = query;
                        self.search_screen = self.overlays.is_empty().then_some(self.screen);
                    }
                    self.mode = self.rest_mode();
                }
                "backspace" => {
                    if query.pop().is_none() {
                        self.undo_search_scroll(cx);
                        self.mode = self.rest_mode();
                        self.search_origin_focus = None;
                    } else {
                        if query.trim().is_empty() {
                            self.set_status(String::new());
                            self.undo_search_scroll(cx);
                            if let Some(origin) = self.search_origin_focus.clone() {
                                self.restore_focus(origin);
                            }
                        } else {
                            self.jump_search(&query, true, false, cx);
                        }
                        self.mode = ModalMode::Search { query };
                    }
                }
                _ => {
                    if let Some(ch) = Self::printable_char(ks) {
                        query.push(ch);
                        self.mode = ModalMode::Search {
                            query: query.clone(),
                        };
                        self.jump_search(&query, true, false, cx);
                    }
                }
            }
            cx.notify();
            return;
        }

        if raw == "tab"
            && !ks.modifiers.control
            && !ks.modifiers.platform
            && !ks.modifiers.alt
            && self.tab_in_form(ks.modifiers.shift, cx)
        {
            return;
        }
        if ks.modifiers.control && matches!(raw, "enter" | "return") && !self.picker_open() {
            self.submit_form(cx);
            return;
        }
        // 5. Embedded VimEdit (SOLE paint-phase IME text path in Insert submode; runs BEFORE
        // overlay isolation so VimField inputs inside CustomModal receive 'q' and all text!)
        if let ModalMode::VimEdit { submode } = self.mode {
            if let Some(entity) = self.active_vim_entity() {
                self.reveal_focused_in_scroll(cx);
                let coupling = self.ux.field_coupling;
                // Insert takes literal clipboard text. Vim Normal and Visual
                // still own register commands and block selection.
                if raw == "v"
                    && (ks.modifiers.control || ks.modifiers.platform)
                    && entity.read(cx).submode() == EmbeddedVimSubmode::Insert
                {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        entity.update(cx, |st, _| {
                            st.cancel_literal();
                            st.insert_ime_text(&text);
                        });
                    }
                    cx.notify();
                    return;
                }
                let outcome = entity.update(cx, |st, _| {
                    let before = st.display_value();
                    let outcome = st.handle_keystroke_with_ime(ks, coupling);
                    st.note_typing(&before);
                    outcome
                });
                match outcome {
                    Some(VimKeyOutcome::PropagateForIme) => {
                        cx.propagate();
                        return;
                    }
                    Some(VimKeyOutcome::Handled) => {
                        let sub = entity.read(cx).submode();
                        // A held command entering Insert belongs to the old
                        // mode. A fresh keystroke can still repeat as text.
                        if submode != EmbeddedVimSubmode::Insert
                            && sub == EmbeddedVimSubmode::Insert
                        {
                            self.block_repeats = true;
                        }
                        self.mode = ModalMode::VimEdit { submode: sub };
                    }
                    Some(VimKeyOutcome::ExitToUiNormal) => self.leave_field_on_escape(cx),
                    Some(VimKeyOutcome::SubmitAndExit(val)) => self.commit_vim_edit(Some(val), cx),
                    Some(VimKeyOutcome::SpillVertical(dir)) if self.commit_before_move(cx) => {
                        self.move_directional(dir, 1, cx);
                    }
                    Some(VimKeyOutcome::SpillVertical(_)) | None => {}
                }
                cx.notify();
                return;
            }
            self.mode = self.rest_mode();
        }

        // Visual mode belongs to the active table, including a table in a dialog.
        if let ModalMode::UiVisual { anchor } = self.mode {
            let ch = Self::printable_char(ks);
            let count = self.range_count.take();
            if let Some(next) = ch.and_then(|key| Self::next_count(count, key)) {
                self.range_count = Some(next);
                return;
            }
            let steps = count.unwrap_or(1);
            let prefix = self.range_prefix.take();
            if prefix == Some('z') && self.fold_row(ch, cx) {
                cx.notify();
                return;
            }
            if let Some(prefix) = prefix.filter(|prefix| *prefix != 'z') {
                let rows = self.active_table_id().and_then(|table| {
                    let rows = self.table_row_order.get(table)?;
                    Some((table, rows.first()?.clone(), rows.last()?.clone()))
                });
                if let Some((table, first, last)) = rows {
                    match (prefix, ch) {
                        ('i', Some('e')) => {
                            let ends = RangeEnds {
                                table,
                                anchor: first,
                                cursor: last,
                            };
                            self.select_range(&ends, cx);
                        }
                        ('g', Some('g')) => {
                            if let Some(ends) = self.range_ends() {
                                let ends = RangeEnds {
                                    cursor: first,
                                    ..ends
                                };
                                self.select_range(&ends, cx);
                            }
                        }
                        _ => {}
                    }
                }
                cx.notify();
                return;
            }
            match (raw, ch) {
                ("escape", _) | (_, Some('v' | 'V')) => self.end_range(),
                (_, Some(key @ ('g' | 'i' | 'z'))) => self.range_prefix = Some(key),
                (_, Some('o')) => {
                    if let Some(RangeEnds {
                        table,
                        anchor,
                        cursor,
                    }) = self.range_ends()
                    {
                        let swapped = RangeEnds {
                            table,
                            anchor: cursor,
                            cursor: anchor,
                        };
                        self.select_range(&swapped, cx);
                    }
                }
                ("enter" | "return", _) | (_, Some('x')) => {
                    let range = self.current_visual_keys();
                    let table = self.active_table_id();
                    self.end_range();
                    if let Some(table) = table {
                        self.change_marks(table, |marks| marks.apply_range(&range));
                    }
                }
                ("down", _) | (_, Some('j')) => {
                    self.move_directional(Dir2D::Down, steps, cx);
                }
                ("up", _) | (_, Some('k')) => {
                    self.move_directional(Dir2D::Up, steps, cx);
                }
                ("d", _) if ks.modifiers.control => {
                    self.move_directional(Dir2D::Down, 6, cx);
                }
                ("u", _) if ks.modifiers.control => {
                    self.move_directional(Dir2D::Up, 6, cx);
                }
                (_, Some('G')) => {
                    if let Some(ends) = self.range_ends()
                        && let Some(last) =
                            self.table_row_order.get(ends.table).and_then(|r| r.last())
                    {
                        let cursor = last.clone();
                        self.select_range(&RangeEnds { cursor, ..ends }, cx);
                    }
                }
                (_, Some(',')) if !self.overlays.is_empty() => {
                    self.set_status(PAGE_COMMANDS_WAIT.into());
                }
                (_, Some(',')) => self.start_local_leader(),
                (_, Some('y')) => self.yank_focused_or_selection(cx),
                (_, Some('d')) => {
                    let vkeys = self.current_visual_keys();
                    if let Some(tid) = self.active_table_id()
                        && !vkeys.is_empty()
                        && let Some(msg) = self.app.on_delete_selected(tid, &vkeys)
                    {
                        self.end_range();
                        self.set_status(String::new());
                        self.delete_rows(tid, msg, cx);
                    }
                }
                _ => {
                    self.mode = ModalMode::UiVisual { anchor };
                }
            }
            cx.notify();
            return;
        }

        // 6. A picker's list follows its query, so it keeps its own keys.
        if self.picker_open() {
            self.handle_picker_key(ks, cx);
            return;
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
                        ("e", true, _) => {
                            return self.scroll_content_by_mode(id, 28.0, false, cx);
                        }
                        ("y", true, _) => {
                            return self.scroll_content_by_mode(id, -28.0, false, cx);
                        }
                        (_, _, Some('J')) => {
                            return self.scroll_content_by_mode(id, 64.0, false, cx);
                        }
                        (_, _, Some('K')) => {
                            return self.scroll_content_by_mode(id, -64.0, false, cx);
                        }
                        _ => {}
                    }
                }
                if let Some(ck) = Self::capture_key(ks)
                    && let Some(binding) = spec.lookup(ck)
                {
                    let msg = binding.msg.clone();
                    self.dispatch_app_msg(msg, cx);
                }
                return;
            }
            self.mode = ModalMode::quiescent();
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
                    let held = ks.modifiers.control || ks.modifiers.alt || ks.modifiers.platform;
                    if raw == "escape" || held {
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
                PendingUiChord::LocalLeader(_) if self.range_behind.is_some() => {
                    let behind = self.range_behind.flatten();
                    self.finish_range_command(behind, ch, cx);
                    self.range_behind = None;
                }
                PendingUiChord::LocalLeader(_) => {
                    let commands = self.pending_local.take();
                    self.mode = self.rest_mode();
                    if let Some(c) = ch {
                        match c {
                            '?' => self.open_help_overlay(cx),
                            ' ' => {
                                self.start_leader();
                            }
                            ':' => self.edit_command_line(String::new()),
                            '/' => {
                                self.remember_search_origin();
                                self.mode = ModalMode::Search {
                                    query: String::new(),
                                };
                            }
                            other => {
                                if let Some(b) =
                                    commands.into_iter().flatten().find(|b| b.key == other)
                                {
                                    self.set_status(String::new());
                                    self.run_local_command(b, cx);
                                } else if other != 'q' {
                                    self.set_status(format!(", {other} is undefined"));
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
                        Some('g') => self.go_to_end(false, cx),
                        Some('i') => self.type_in_last_field(cx),
                        Some('v') => self.resume_range(cx),
                        Some('t') if self.overlays.is_empty() => {
                            self.run_shell_command("view-next", cx);
                        }
                        Some('T') if self.overlays.is_empty() => {
                            self.run_shell_command("view-prev", cx);
                        }
                        _ => {}
                    }
                }
                PendingUiChord::BracketNext | PendingUiChord::BracketPrev => {
                    self.mode = self.rest_mode();
                    let back = chord == PendingUiChord::BracketPrev;
                    match ch {
                        Some(key @ ('e' | 'r')) => {
                            let visit = FieldVisit {
                                backwards: back,
                                is_problem: key == 'e',
                            };
                            self.visit_field(visit, cx);
                        }
                        Some('m') => self.visit_mark(back, cx),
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
                        && let Some(clip_id) = ctrl.scroll_clip.clone()
                        && let (Some(handle), Some(rect), Some(clip)) = (
                            self.clip_scroll(&clip_id),
                            self.bounds_book.get(ctrl.id.as_str()),
                            self.bounds_book.get_clip(&clip_id),
                        )
                    {
                        let moved = self.bounds_book.scrolled_since_paint(&clip_id, handle);
                        let next_y = compute_align_offset_y(
                            al,
                            rect.y + moved,
                            rect.h,
                            clip.y,
                            clip.h,
                            logical(handle.offset().y),
                            logical(handle.max_offset().y).abs(),
                        );
                        handle.set_offset(point(handle.offset().x, px(next_y)));
                        if let Some(parent) = self.bounds_book.clip_parent(&clip_id) {
                            self.scroll_clips(Some(parent), rect, None);
                        }
                        self.focus_detached = false;
                        cx.notify();
                    } else if matches!(ch, Some('a' | 'o' | 'c')) {
                        if self.focused_row_index().is_none()
                            && let Some(row) = self.focused_row_control()
                        {
                            self.set_focus_id(self.controls[row].id.to_string(), cx);
                        }
                        if !self.fold_row(ch, cx) {
                            self.activate_focused(cx);
                        }
                    }
                }
                PendingUiChord::Yank => {
                    self.mode = self.rest_mode();
                    if ch == Some('y') && self.operator_applies() {
                        self.yank_focused_or_selection(cx);
                    }
                }
                PendingUiChord::Delete => {
                    self.mode = self.rest_mode();
                    if ch == Some('d') && self.operator_applies() {
                        self.delete_focused(cx);
                    }
                }
                PendingUiChord::Retype => {
                    self.mode = self.rest_mode();
                    if ch == Some('c')
                        && self.operator_applies()
                        && !self.reveal_hidden_action("retype", cx)
                    {
                        self.retype(cx);
                    }
                }
            }
            cx.notify();
            return;
        }

        self.on_normal_key(ks, count, cx);
        cx.notify();
    }

    /// The keys that act on a page and in every dialog except a picker.
    fn on_normal_key(&mut self, ks: &Keystroke, count: Option<usize>, cx: &mut Context<Self>) {
        let raw = ks.key.as_str();
        let ch = Self::printable_char(ks);
        let in_dialog = !self.overlays.is_empty();
        if count.is_some() && ch.is_none_or(|d| Self::next_count(count, d).is_none()) {
            self.mode = self.rest_mode();
        }
        let times = count.unwrap_or(1);
        if ks.modifiers.alt {
            match raw {
                "j" => self.move_item(Dir2D::Down, cx),
                "k" => self.move_item(Dir2D::Up, cx),
                _ => {}
            }
            return;
        }
        let page = match raw {
            "pagedown" => Some("f"),
            "pageup" => Some("b"),
            _ => ks.modifiers.control.then_some(raw),
        };
        if let Some(page) = page {
            match page {
                "h" => self.move_pane(Some(Dir2D::Left), cx),
                "j" => self.move_pane(Some(Dir2D::Down), cx),
                "k" => self.move_pane(Some(Dir2D::Up), cx),
                "l" => self.move_pane(Some(Dir2D::Right), cx),
                "d" => self.page_scroll_or_move(0.5, Dir2D::Down, 6, cx),
                "u" => self.page_scroll_or_move(-0.5, Dir2D::Up, 6, cx),
                "f" => self.page_scroll_or_move(0.9, Dir2D::Down, 12, cx),
                "b" => self.page_scroll_or_move(-0.9, Dir2D::Up, 12, cx),
                "e" => self.scroll_line_preserving_focus(Dir2D::Down, times, cx),
                "y" => self.scroll_line_preserving_focus(Dir2D::Up, times, cx),
                "p" => self.open_command_palette(cx),
                "r" => {
                    self.redo(true, cx);
                }
                "a" | "x" if self.reveal_hidden_action("step", cx) => {}
                "a" => self.step_value(times as isize, cx),
                "x" => self.step_value(-(times as isize), cx),
                _ => {}
            }
            return;
        }

        match (raw, ch) {
            ("f1", _) => self.run_shell_command("ux-field", cx),
            ("f2", _) => self.run_shell_command("ux-nav", cx),
            ("f3", _) => self.run_shell_command("ux-hint", cx),
            ("escape", _) => {
                self.set_status(String::new());
                self.mode = self.rest_mode();
                if count.is_some() {
                    // Esc takes back the number and nothing else.
                } else if self.part.column().is_some()
                    || self.focused_control().is_some_and(|c| c.inside.is_some())
                {
                    self.go_to_edge_part(false, cx);
                } else if self.undo_empty_filter(cx) {
                } else if in_dialog {
                    self.dismiss_top_overlay(cx);
                } else if let Some(msg) = self.app.on_back(self.screen) {
                    self.dispatch_app_msg(msg, cx);
                }
            }
            (_, Some('q')) if in_dialog => {
                self.dismiss_top_overlay(cx);
            }
            ("tab", _) if in_dialog => {
                // Visit every control, including horizontal peers. Moving by
                // position can skip a whole group of them.
                let stops: Vec<_> = self
                    .controls
                    .iter()
                    .filter(|c| !c.kind.is_bar() || c.id.as_str() == self.focused_id)
                    .map(|c| c.id.as_str().to_owned())
                    .collect();
                let n = stops.len();
                if let Some(i) = stops.iter().position(|id| *id == self.focused_id) {
                    let next = if ks.modifiers.shift { i + n - 1 } else { i + 1 };
                    self.go_to(&stops[next % n], cx);
                }
            }
            ("space", _) | (_, Some(' ')) => self.start_leader(),
            (_, Some(',')) if in_dialog => {
                self.set_status(PAGE_COMMANDS_WAIT.into());
            }
            (_, Some(',')) => self.start_local_leader(),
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
            (_, Some(c @ (']' | '['))) => {
                let chord = if c == ']' {
                    PendingUiChord::BracketNext
                } else {
                    PendingUiChord::BracketPrev
                };
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(chord),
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
            (_, Some('c')) => {
                self.mode = ModalMode::UiNormal {
                    count: None,
                    pending: Some(PendingUiChord::Retype),
                    drilled_in: false,
                };
            }
            (_, Some('p' | '.')) if self.reveal_hidden_action("change", cx) => {}
            (_, Some('p')) => self.paste(times, cx),
            (_, Some('.')) => self.repeat_change(count, cx),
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
            ("end", _) | (_, Some('G')) => self.go_to_end(true, cx),
            ("home", _) => self.go_to_end(false, cx),
            (_, Some('}')) => self.move_section(times as isize, cx),
            (_, Some('{')) => self.move_section(-(times as isize), cx),
            (_, Some(d)) if Self::next_count(count, d).is_some() => {
                self.mode = ModalMode::UiNormal {
                    count: Self::next_count(count, d),
                    pending: None,
                    drilled_in: false,
                };
            }
            (_, Some('0')) => self.go_to_edge_part(false, cx),
            (_, Some('$')) => self.go_to_edge_part(true, cx),
            (_, Some('w')) => self.step_part(true, times, cx),
            (_, Some('b')) => self.step_part(false, times, cx),
            ("left", _) | (_, Some('h')) => self.slide_or_move(Dir2D::Left, times, cx),
            ("down", _) | (_, Some('j')) => self.scroll_region_or_move(Dir2D::Down, times, cx),
            ("up", _) | (_, Some('k')) => self.scroll_region_or_move(Dir2D::Up, times, cx),
            ("right", _) | (_, Some('l')) => self.slide_or_move(Dir2D::Right, times, cx),
            (_, Some('H')) => self.scroll_around(Dir2D::Left, times, cx),
            (_, Some('J')) => self.scroll_around(Dir2D::Down, times, cx),
            (_, Some('K')) => self.scroll_around(Dir2D::Up, times, cx),
            (_, Some('L')) => self.scroll_around(Dir2D::Right, times, cx),
            (_, Some('u')) => {
                self.undo(true, cx);
            }
            (_, Some('X')) => self.clear_marks(),
            ("enter" | "return", _) => self.activate_focused(cx),
            (_, Some('o')) if !self.on_field() => self.open_focused(cx),
            (_, Some('f')) => {
                let act = self.ux.hint_semantics.primary_action(false);
                self.start_hints(act, cx);
            }
            (_, Some('F')) => {
                let act = self.ux.hint_semantics.primary_action(true);
                self.start_hints(act, cx);
            }
            (_, Some('x')) => self.toggle_mark_or_control(cx),
            (_, Some('V' | 'v')) => self.begin_range(cx),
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
                    } else if matches!(c, 'e' | 'i' | 'a') && ctrl.cell_edit(self.part).is_some() {
                        self.enter_inline_cell_edit((c != 'e').then_some("i"), cx);
                    }
                }
            }
            (_, Some('s')) => {
                if let Some(column) = self.part.column()
                    && let Some(table) = self.focused_control().and_then(|c| c.table_id)
                {
                    self.cycle_table_sort(table, column, cx);
                }
            }
            (_, Some('/')) => {
                self.remember_search_origin();
                self.mode = ModalMode::Search {
                    query: String::new(),
                };
            }
            (_, Some('?')) => self.open_help_overlay(cx),
            (_, Some(':')) if !in_dialog => self.edit_command_line(String::new()),
            (_, Some(next @ ('n' | 'N'))) => {
                let forward = next == 'n';
                if !in_dialog && let Some(msg) = self.next_result(forward, times) {
                    self.set_status(String::new());
                    self.dispatch_app_msg(msg, cx);
                } else {
                    let q = self.last_search.clone();
                    self.jump_search(&q, forward, true, cx);
                }
            }
            _ => {}
        }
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
        if matches!(self.mode, ModalMode::VimEdit { .. }) && self.edited().is_none() {
            errs.push(format!(
                "[EDIT-MISSING] no editor for focused control `{}`",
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
            for c in self.active_controls() {
                if matches!(c.kind, TargetKind::VimField { .. })
                    && let Some(bounds) = self.bounds_book.get(c.id.as_str())
                    && bounds.w < 32.
                {
                    errs.push(format!(
                        "[FIELD-WIDTH] field `{}` is {:.0}px wide. In a row, wrap it with `SableElement::grow`",
                        c.id, bounds.w
                    ));
                }
            }
            if !self.focused_id.is_empty()
                && !self.focus_detached
                && let Some(ctrl) = self.focused_control()
                && let Some(clip_id) = ctrl.scroll_clip.as_deref()
                && !self.bounds_book.is_visible(&self.focused_id)
                && self.text_caret_bounds().is_none()
                && (ctrl.inside.is_none() || !matches!(self.mode, ModalMode::VimEdit { .. }))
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
            if let Some(ctrl) = self.focused_control()
                && ctrl.scroll_clip.is_none()
                && (ctrl.pane == PaneId::Overlay || self.active_content_scrolls.is_empty())
                && self.bounds_book.get(&self.focused_id).is_some()
                && !self.bounds_book.is_visible(&self.focused_id)
            {
                errs.push(format!(
                    "[FOCUS-OFFSCREEN] focused target `{}` is outside the window or its dialog. Let its pane scroll or limit the content above it",
                    self.focused_id
                ));
            }
            let overlay_active = !self.overlays.is_empty();
            for MountedScroll {
                id: clip_id, pane, ..
            } in &self.active_content_scrolls
            {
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
        for ctrl in self.controls.iter().filter(|c| c.drawn) {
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
        for MountedScroll { id, .. } in &self.active_content_scrolls {
            if let Some(sh) = self.content_scrolls.get(id) {
                out.insert(id.clone(), ContentScrollInfo::measure(sh));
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
            for (i, key) in rows.iter().enumerate() {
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

    fn mode_badge(&self) -> String {
        if let Some(reading) = &self.reading {
            reading.badge().to_owned()
        } else if let ModalMode::Hint(s) = &self.mode {
            s.action.badge_label().to_owned()
        } else if matches!(self.mode, ModalMode::VimEdit { .. }) && self.editing_cell.is_none() {
            self.mode.badge_text().to_owned()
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
        }
    }

    pub(crate) fn active_controls(&self) -> impl Iterator<Item = &RegisteredControl<A::Msg>> {
        let modal = !self.overlays.is_empty();
        self.controls
            .iter()
            .filter(move |c| (c.pane == PaneId::Overlay) == modal)
    }

    pub fn observe(&self, window: Option<&Window>, cx: &App) -> ShellObservation {
        let inv = self.check_invariants(window, cx);
        let (invariants_ok, invariant_errors) = match inv {
            Ok(()) => (true, Vec::new()),
            Err(e) => (false, e),
        };
        let mode_kind = if let Some(reading) = &self.reading {
            reading.mode()
        } else {
            match &self.mode {
                ModalMode::UiNormal { .. } => "UiNormal",
                ModalMode::UiVisual { .. } => "UiVisual",
                ModalMode::Hint(_) => "Hint",
                ModalMode::Search { .. } => "Search",
                ModalMode::Command { .. } => "Command",
                ModalMode::Resize { .. } => "Resize",
                ModalMode::VimEdit { .. } => "VimEdit",
                ModalMode::Capture => "Capture",
            }
        }
        .to_owned();
        let active_hints: HashMap<String, String> = self
            .mode
            .hint_session()
            .or_else(|| self.reading.as_ref().and_then(|r| r.hints.as_ref()))
            .map(|s| {
                s.matching()
                    .into_iter()
                    .map(|h| (self.first_stop(&h.id), h.label.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let stop = self.focus_stop();
        let active_ids: Vec<String> = self
            .active_controls()
            .flat_map(|c| {
                let id = c.id.as_str();
                let check = (c.first_part() == RowPart::Check).then(|| RowPart::Check.id_in(id));
                let cell =
                    (self.part.column().is_some() && id == self.focused_id).then(|| stop.clone());
                check.into_iter().chain([id.to_owned()]).chain(cell)
            })
            .collect();
        let visible_targets: Vec<String> = self
            .bounds_book
            .visible_pairs(&active_ids)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let visible_target_count = visible_targets.len();
        let target_bounds = visible_targets
            .iter()
            .filter_map(|id| Some((id.clone(), self.bounds_book.measurement(id)?)))
            .collect();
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
        let mode_badge = self.mode_badge();

        let viewport = self.bounds_book.viewport();
        ShellObservation {
            viewport: [viewport.w, viewport.h],
            display_scale: self.display_scale,
            zoom_percent: scale::zoom_percent(),
            screen_id: self.screen.to_string(),
            mode_kind,
            mode_badge,
            active_pane: self.active_pane,
            focused_id: self.focus_stop(),
            editing_cell_row: self.editing_cell.as_ref().map(|(_, rk)| rk.clone()),
            focused_bounds: self.bounds_book.get_current_epoch(&self.focus_stop()),
            regions: self.bounds_book.regions(),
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
            range_unmarks: self.range_unmarks(),
            selection_counts,
            table_scroll_status: self.compute_table_scroll_status(),
            content_scroll: self.compute_content_scroll_status(),
            horizontal_scroll: self.bounds_book.text.horizontal_scroll(),
            non_yankable_actions,
            splits: self.splits.clone(),
            sidebar_visible: self.pane_mounted(PaneId::Sidebar),
            aside_visible: self.pane_mounted(PaneId::Inspector),
            bottom_split_visible: self.pane_mounted(PaneId::Bottom),
            theme: cx.theme().name.to_string(),
            local_commands: self.pending_local.as_ref().map(|km| {
                km.iter()
                    .filter(|b| matches!(b.msg, ShellOrAppMsg::App(_)))
                    .map(|b| (b.key, b.label.clone()))
                    .collect()
            }),
            leader_menu: self.leader_prefix().map(|prefix| {
                let entries = self.leader_menu(prefix).into_iter();
                entries.map(|e| (e.key, e.label)).collect()
            }),
            active_hints_count: active_hints.len(),
            active_hints,
            visible_targets,
            target_bounds,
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
            status_msg: self.displayed_status(),
            invariants_ok,
            invariant_errors,
            app: self.app.observe(),
        }
    }

    fn normal_hints_available(&self) -> bool {
        self.overlays.is_empty() && self.mode.is_quiescent()
    }

    // Dropping the previous task resets the timeout even when an action repeats.
    fn set_status(&mut self, message: String) {
        self.status_expiry = None;
        self.status_marks = None;
        self.click_again = false;
        self.zoom_status = false;
        self.status_msg = message;
    }

    fn expire_status(&mut self, cx: &mut Context<Self>) {
        if self.status_msg.is_empty() {
            self.status_expiry = None;
        } else if self.status_expiry.is_none() {
            let timer = cx.background_executor().timer(Duration::from_secs(10));
            self.status_expiry = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |shell, cx| {
                    shell.status_msg.clear();
                    cx.notify();
                });
            }));
        }
    }

    // Search results and incomplete hints describe the current frame. They
    // must survive idle time and change when a reply replaces the last match.
    fn displayed_status(&self) -> String {
        if self.field_gone.get() {
            return FIELD_GONE.into();
        }
        if self.zoom_status && !self.status_msg.is_empty() {
            return self.status_msg.clone();
        }
        if let Some(table) = self.status_marks
            && !self.status_msg.is_empty()
            && matches!(self.mode, ModalMode::UiNormal { .. })
        {
            return self.mark_count(table);
        }
        match &self.mode {
            ModalMode::Search { query, .. } => self.search_result(query),
            ModalMode::Hint(s) if s.items.is_empty() => "Targets changed · Esc to exit".into(),
            ModalMode::Hint(s) if !s.prefix.is_empty() => {
                let n = s
                    .items
                    .iter()
                    .filter(|i| i.label.starts_with(&s.prefix))
                    .count();
                format!("{} · Backspace", Self::match_count(n))
            }
            ModalMode::Hint(_) if self.status_msg.is_empty() => "Type a tag · Esc to exit".into(),
            _ => self.status_with_note(),
        }
    }

    fn status_with_note(&self) -> String {
        let status = self.context_status();
        let Some(note) = self.table_note() else {
            return status;
        };
        if status.is_empty() {
            note
        } else if self.shows_key_hints() || self.range_anchor().is_some() {
            format!("{note} · {status}")
        } else {
            format!("{status} · {note}")
        }
    }

    /// What a table without a position line has to say about its open range or
    /// filter.
    fn table_note(&self) -> Option<String> {
        let hides_position = |table: &&'static str| {
            let state = self.logs.get(&format!("clip:table:{table}"));
            state.is_some_and(|state| state.hides_position)
        };
        let mut parts = Vec::new();
        let active = self.active_table_id().filter(hides_position);
        if self.range_anchor().is_some() {
            let (marked, hidden) = self.marks_in_view(active?);
            parts.push(format!("Range {}", self.current_visual_keys().len()));
            parts.extend((marked > 0).then(|| format!("{marked} marked")));
            parts.extend((hidden > 0).then(|| format!("{hidden} hidden")));
            return Some(parts.join(" · "));
        }
        let is_filtered = |table: &&'static str| self.table_filters.contains_key(table);
        let below = self.overlays.is_empty().then_some(&self.table_row_order);
        let below = below.into_iter().flat_map(HashMap::keys).copied();
        let table = active.filter(is_filtered).or_else(|| {
            let shown = below.filter(hides_position);
            shown.filter(is_filtered).min()
        })?;
        let query = format!("`{}`", self.table_filters[table]);
        if !self.status_msg.contains(&query) {
            parts.push(format!("Filter {query}"));
        }
        parts.push(match self.table_row_order.get(table)?.len() {
            0 if self.table_hidden_by_filter() == Some(table) => {
                "No matches · Esc clear filter".into()
            }
            0 => "No matches · :filter clear".into(),
            1 => "1 row matches".into(),
            rows => format!("{rows} rows match"),
        });
        parts.extend(match self.marks_in_view(table).1 {
            0 => None,
            1 => Some("1 mark hidden".into()),
            hidden => Some(format!("{hidden} marks hidden")),
        });
        Some(parts.join(" · "))
    }

    /// How many marks are on rows in the current filter, and how many not.
    fn marks_in_view(&self, table: &str) -> (usize, usize) {
        let marks = self.table_selections.get(table);
        let rows = self.table_row_order.get(table);
        marks.zip(rows).map_or((0, 0), |(marks, rows)| {
            let here = rows.iter().filter(|key| marks.contains(key)).count();
            (here, marks.len() - here)
        })
    }

    fn context_status(&self) -> String {
        if matches!(self.mode, ModalMode::UiVisual { .. }) {
            let verb = if self.range_unmarks() {
                "unmark"
            } else {
                "mark"
            };
            return format!("Enter {verb} · Esc cancel · j/k extend · o other end · y copy");
        }
        if let Some(reading) = &self.reading
            && (self.status_msg.is_empty() || reading.edge.is_some())
        {
            return reading.help().to_owned();
        }
        if self.status_msg.is_empty()
            && self.mode.is_quiescent()
            && let Some((dir, _)) = self.focused_scroll_edge()
        {
            return match dir {
                Dir2D::Up => "↑ Focus above · zz to return".into(),
                _ => "↓ Focus below · zz to return".into(),
            };
        }
        if self.status_msg.is_empty()
            && let ModalMode::VimEdit { submode } = self.mode
        {
            let one_line = self.editing_cell.is_some()
                || self
                    .focused_control()
                    .is_some_and(|c| c.kind == TargetKind::VimField { multiline: false });
            let mut hint = String::from(match submode {
                EmbeddedVimSubmode::Normal if one_line => "i to type · Enter or Esc done",
                EmbeddedVimSubmode::Normal => "i to type · Esc done",
                EmbeddedVimSubmode::NormalPending => return "Esc cancels".into(),
                EmbeddedVimSubmode::Visual => return "Esc clears".into(),
                EmbeddedVimSubmode::Insert if one_line => "Enter done · Esc Vim Normal",
                EmbeddedVimSubmode::Insert => "Esc Vim Normal",
            });
            if self.submit_control().is_some() {
                hint.push_str(" · Ctrl+Enter submit");
            }
            return hint;
        }
        if self.shows_key_hints() {
            return self.key_hints();
        }
        self.status_msg.clone()
    }

    fn shows_key_hints(&self) -> bool {
        self.status_msg.is_empty() && self.mode.is_quiescent() && !self.picker_open()
    }

    /// The keys that work on the focused control, then the ones that work
    /// everywhere. The bar cuts whole hints from the end when it is narrow.
    fn key_hints(&self) -> String {
        let mut hints: Vec<&str> = Vec::new();
        let other_open = self.row_open().map(|(label, _)| format!("o {label}"));
        if let Some(c) = self.focused_control() {
            match &c.kind {
                TargetKind::VimField { .. } => hints.extend(["Enter to type", "e Vim Normal"]),
                TargetKind::ScrollRegion { .. } => {
                    hints.extend(["j/k scroll", "Ctrl+d/u half page", "gg/G top/end"]);
                }
                TargetKind::SidewaysBar { .. } => {
                    hints.extend(["h/l scroll", "0/$ start/end"]);
                }
                TargetKind::CollectionRow { .. } => {
                    let opens = c.on_activate.is_some();
                    match self.part {
                        RowPart::Check if other_open.is_some() => hints.push("Enter or x mark"),
                        RowPart::Check if opens => hints.extend(["Enter or x mark", "o open"]),
                        RowPart::Check => hints.push("Enter or x mark"),
                        part @ RowPart::Cell(_) if c.cell_edit(part).is_some() => {
                            hints.extend(["Enter edit", "x mark"]);
                        }
                        _ if opens && other_open.is_some() => {
                            hints.extend(["Enter open", "x mark"])
                        }
                        _ if opens => hints.extend(["Enter or o open", "x mark"]),
                        _ => hints.push("x mark"),
                    }
                    hints.extend(other_open.as_deref());
                    hints.push("v range");
                    if !c.parts().is_empty() {
                        hints.push("w/b along the row");
                    }
                }
                TargetKind::EnvItem { .. } => hints.push("Enter load"),
                TargetKind::TreeItem { .. } => hints.push("Enter or o choose"),
                TargetKind::Toggle => hints.push("Enter or x switch"),
                TargetKind::Choice => hints.push("Enter or x choose"),
                TargetKind::ColumnHeader { .. } => hints.push("Enter sort"),
                TargetKind::ModalDismiss => hints.push("Enter close"),
                _ if c.opens_picker => hints.push("Enter or o choose"),
                _ => hints.push("Enter press"),
            }
            if c.on_row_move.is_some() {
                hints.push("Alt+j/k move");
            }
            if c.on_row_delete.is_some() {
                hints.push("dd delete");
            }
        }
        if self.submit_control().is_some() {
            hints.push("Ctrl+Enter submit");
        }
        if self.form_stops().iter().any(|c| c.marks.error.is_some()) {
            hints.push("]e next error");
        }
        if !self.overlays.is_empty() {
            hints.push("Esc close");
        } else if self.part.column().is_none() && self.app.on_back(self.screen).is_some() {
            hints.push("Esc back");
        }
        if self.overlays.is_empty() && self.has_results() {
            hints.push("n/N next result");
        }
        hints.push("Ctrl+t text mode");
        if self.feedback.is_some() {
            hints.push("F8 feedback");
        }
        hints.extend(["f jump", "Space commands", "? help"]);
        hints.join(" · ")
    }

    fn toolbar_note(&self, name: &str, text: String, covered: bool, cx: &App) -> gpui::Div {
        let text = selection::passive(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .font_weight(FontWeight::NORMAL)
                .text_color(cx.theme().colors.fg_muted),
            text,
        );
        let note = selection::scope(div(), &self.bounds_book, PaneId::Toolbar, None);
        if covered {
            note.child(text)
        } else {
            note.child(probe_named_region(&self.bounds_book, name, None, text).min_w_0())
        }
    }

    fn render_capture_bar(&self, spec: &CaptureSpec<A::Msg>, cx: &App) -> AnyElement {
        let colors = &cx.theme().colors;
        let mut items = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_x(px(12.0))
            .gap_y(px(4.0));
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
            .child(
                items.child(
                    div()
                        .ml_auto()
                        .text_size(px(11.0))
                        .text_color(colors.fg_muted)
                        .whitespace_nowrap()
                        .child(scroll_hint),
                ),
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
                .w(stroke(if resizing { 3. } else { 1. }))
                .h_full()
                .flex_shrink_0()
                .bg(bg)
                .into_any_element(),
            SplitAxis::Vertical => div()
                .h(stroke(if resizing { 3. } else { 1. }))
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
        overlay_content_scrolls: &mut Vec<MountedScroll>,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let colors = &theme.colors;
        let book = self.bounds_book.clone();
        let top = self.overlays.top().is_some_and(|top| top.id == ov.id);
        let focused_id = if top {
            self.focused_id.clone()
        } else {
            String::new()
        };

        // GPUI draws equal priorities in insertion order. Stack order decides
        // which dialog receives clicks, regardless of the kinds of its parents.
        const OVERLAY_PRIORITY: usize = 70;

        // Two dialogs can both have confirm:accept. Give each panel its
        // own GPUI element state so the lower button cannot take the press.
        // The scrim also occludes the root capture listener.
        let scrim = || {
            let host = view.clone();
            div()
                .id(SharedString::from(format!(
                    "sable-layer:{}",
                    ov.id.as_str()
                )))
                .absolute()
                .inset_0()
                .flex()
                .bg(colors.scrim)
                .occlude()
                .capture_any_mouse_down(move |event, win, cx| {
                    host.update(cx, |s, cx| s.capture_press(event, win, cx));
                })
        };
        let choices = match &ov.spec.spec {
            ActiveOverlaySpec::Confirm(spec) => confirm_options(spec),
            _ => HashMap::new(),
        };
        let mut reg_chrome = |id: &str, label: &str, kind: TargetKind, yank: YankSpec| {
            self.controls.push(RegisteredControl {
                option: choices.get(id).cloned(),
                ..RegisteredControl::blank(
                    ControlId::new(id),
                    PaneId::Overlay,
                    "region:overlay".into(),
                    label.to_owned(),
                    label.to_lowercase(),
                    yank,
                    kind,
                )
            });
        };

        match &ov.spec.spec {
            ActiveOverlaySpec::CommandMenu { bar, .. } => {
                let Some(commands) = self.command_bars.iter().find(|b| b.id == *bar) else {
                    return div().into_any_element();
                };
                for cmd in commands.hidden() {
                    reg_chrome(
                        &cmd.id,
                        &cmd.label,
                        TargetKind::Action,
                        YankSpec::action_no_yank(),
                    );
                }
                let scroll = &ov.spec.panel_scroll;
                let clip = format!("menu:{bar}");
                for (ctrl, cmd) in self
                    .controls
                    .iter_mut()
                    .rev()
                    .zip(commands.hidden().iter().rev())
                {
                    ctrl.scroll_clip = Some(content_clip_id(&clip).into());
                    ctrl.on_activate = Some(cmd.msg.clone());
                }
                self.content_scrolls.insert(clip.clone(), scroll.clone());
                overlay_content_scrolls.push(MountedScroll::overlay(clip.clone()));
                let menu = self.command_menu_panel(commands, scroll, view, &clip, cx);
                let host = view.clone();
                deferred(
                    scrim()
                        .on_click(move |event, _, cx| {
                            host.update(cx, |s, cx| s.click_backdrop(event, cx));
                        })
                        .child(menu),
                )
                .with_priority(OVERLAY_PRIORITY)
                .into_any_element()
            }
            ActiveOverlaySpec::Confirm(spec) => {
                let mut seen = HashSet::from(["confirm:accept".into(), "confirm:cancel".into()]);
                for id in spec.options.iter().flat_map(ConfirmOption::target_ids) {
                    if !seen.insert(id.clone()) {
                        self.frame_errors.push(FrameError::DuplicateControlId(id));
                    }
                }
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
                            let oid = id.clone();
                            let sw = SableSwitch::new(
                                SharedString::from(id.clone()),
                                label.clone(),
                                *checked,
                            )
                            .on_change(move |_, _, cx| {
                                v.update(cx, |s, cx| {
                                    s.focused_id = oid.clone();
                                    s.dispatch_shell_or_app(m.clone(), cx);
                                })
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
                                .bg(colors.bg)
                                .p(px(2.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0));
                            if !selected.is_empty() && !choices.iter().any(|(l, _)| l == selected) {
                                self.frame_errors.push(FrameError::UnknownChoice {
                                    group: id.clone(),
                                    selected: selected.clone(),
                                });
                            }
                            for (i, (choice_lbl, msg)) in choices.iter().enumerate() {
                                if choice_lbl.trim().is_empty() {
                                    self.frame_errors.push(FrameError::BlankOptionKey {
                                        group: id.clone(),
                                        position: i + 1,
                                    });
                                    continue;
                                }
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
                                    pill = pill.text_color(colors.fg_alt);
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
                                            .text_color(colors.fg_alt)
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
                        .style(ButtonStyle::Secondary)
                        .on_click(move |_, _, cx| {
                            v_no.update(cx, |s, cx| {
                                s.dismiss_top_overlay(cx);
                            });
                        })
                        .focused(focused_id == "confirm:cancel"),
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
                        })
                        .focused(focused_id == "confirm:accept"),
                );
                // A review may contain a multi-page reply. The decision, recipient
                // and way out stay visible while the summary scrolls independently.
                let scroll = &ov.spec.panel_scroll;
                self.content_scrolls
                    .insert(CONFIRM_SUMMARY.into(), scroll.clone());
                overlay_content_scrolls.push(MountedScroll::overlay(CONFIRM_SUMMARY.into()));
                let summary = selection::scope(
                    div(),
                    &book,
                    PaneId::Overlay,
                    Some((CONFIRM_SUMMARY, scroll.clone())),
                )
                .id("sable-confirm-summary")
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(
                    book.text.track_region(div(), CONFIRM_SUMMARY).child(
                        SableElement::typeset(
                            crate::framework::TextRole::Body,
                            spec.summary.clone(),
                        )
                        .into_any(),
                    ),
                );
                let summary = crate::target::probe_scroll_bounds(
                    &book,
                    content_clip_id(CONFIRM_SUMMARY),
                    summary,
                )
                .min_h_0()
                .w_full()
                .flex()
                .flex_col();
                let scroll_hint = ContentScrollInfo::measure(scroll).overflows().then(|| {
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .text_color(colors.fg_alt)
                        .child("J / K scroll   ·   gg top   ·   G end")
                });
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px((book.viewport().w - 32.).clamp(0., 520.)))
                        .max_h(px((book.viewport().h - 24.).max(0.)))
                        .bg(colors.overlay)
                        .border(px(1.))
                        .border_color(colors.overlay_border)
                        .shadow(overlay_shadow(colors.shadow_overlay))
                        .rounded(px(8.0))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(18.))
                                .line_height(px(26.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg_strong)
                                .child(spec.title.clone()),
                        )
                        .child(summary)
                        .children(scroll_hint)
                        .children((!spec.options.is_empty()).then_some(opts_col))
                        .child(
                            div()
                                .flex_shrink_0()
                                .p(px(6.0))
                                .rounded(px(6.))
                                .bg(colors.bg_sunken)
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .justify_end()
                                .gap(px(8.0))
                                .child(cancel_btn)
                                .child(ok_btn),
                        ),
                );
                deferred(scrim().items_center().justify_center().child(panel))
                    .with_priority(OVERLAY_PRIORITY)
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
                    .focused(focused_id == full_id)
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
                        .on_click(move |_, _, cx| v_yk.update(cx, |s, cx| s.yank_payload(&yp, cx)))
                        .focused(focused_id == "drawer:act:yank"),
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
                            })
                            .focused(focused_id == "drawer:act:primary"),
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
                        })
                        .focused(focused_id == "drawer:close"),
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
                                .border(px(1.))
                                .border_color(colors.border)
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(colors.fg_alt)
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
                        .w(px(book.viewport().w.min(520.)))
                        .h_full()
                        .bg(colors.surface_raised)
                        .border_l(px(2.))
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
                                .flex_wrap()
                                .justify_between()
                                .gap(px(6.))
                                .pb(px(8.0))
                                .border_b(px(1.))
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
                deferred(scrim().flex_row().justify_end().child(panel))
                    .with_priority(OVERLAY_PRIORITY)
                    .into_any_element()
            }
            ActiveOverlaySpec::Picker(spec) => {
                reg_chrome(
                    "picker:input",
                    &spec.title,
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let filtered = spec.overlay_matches(&ov.spec.picker_query);
                let sel = if filtered.is_empty() {
                    0
                } else {
                    ov.spec.picker_selected.min(filtered.len() - 1)
                };
                let top = (book.viewport().h * 0.10).min(72.);
                let max_height = (book.viewport().h - top - 166.).clamp(40., 320.);
                let close = view.clone();
                reg_chrome(
                    "picker:cancel",
                    "Cancel",
                    TargetKind::Action,
                    YankSpec::navigation_only(),
                );
                let cancel = probe_only(
                    &book,
                    "picker:cancel",
                    SableButton::new("picker:cancel", "Cancel (Esc)")
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| {
                            close.update(cx, |s, cx| s.dismiss_top_overlay(cx));
                        }),
                );
                let query = &ov.spec.picker_query;
                let mut input = div()
                    .w_full()
                    .h(px(40.))
                    .px(px(10.))
                    .rounded(px(5.))
                    .bg(colors.bg_deep)
                    .border(px(1.))
                    .border_color(colors.accent)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(colors.accent)
                            .child("⌕"),
                    );
                let mut lane = div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .font_family(theme.metrics.font_mono.clone())
                    .text_size(px(12.5))
                    .whitespace_nowrap();
                let caret = div().flex_shrink_0().w(px(2.)).h(px(14.)).bg(colors.accent);
                if query.is_empty() {
                    lane = lane.child(caret).child(
                        div()
                            .text_color(colors.fg_alt)
                            .truncate()
                            .child(spec.placeholder.clone()),
                    );
                    input = input.child(lane);
                } else {
                    let clear = view.clone();
                    reg_chrome(
                        "picker:clear",
                        "Clear",
                        TargetKind::Action,
                        YankSpec::navigation_only(),
                    );
                    input = input
                        .child(
                            lane.child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis_start()
                                    .text_color(colors.fg_strong)
                                    .child(query.clone()),
                            )
                            .child(caret),
                        )
                        .child(probe_only(
                            &book,
                            "picker:clear",
                            SableButton::new("picker:clear", "Clear")
                                .style(ButtonStyle::Ghost)
                                .on_click(move |_, _, cx| {
                                    clear.update(cx, |s, cx| s.clear_picker_search(cx));
                                }),
                        ));
                }
                let input_box = probe_target(
                    &book,
                    "picker:input",
                    focused_id == "picker:input",
                    false,
                    cx,
                    input,
                );
                let mut list = div()
                    .id("sable-pick-scroll")
                    .w_full()
                    .max_h(px(max_height))
                    .overflow_y_scroll()
                    .track_scroll(&ov.spec.panel_scroll)
                    .flex()
                    .flex_col()
                    .gap(px(2.));
                if filtered.is_empty() {
                    let tip = if query.is_empty() {
                        "No items available."
                    } else {
                        "No matches. Clear the search or try another name."
                    };
                    list = list.child(probe_only(
                        &book,
                        "picker:empty",
                        div()
                            .p(px(10.))
                            .text_size(px(13.))
                            .text_color(colors.fg_strong)
                            .child(tip),
                    ));
                }
                for (idx, (entry, _)) in filtered.iter().enumerate() {
                    let is_sel = idx == sel && !ov.spec.picker_lost;
                    let label_indices =
                        sable_match(&entry.label, ov.spec.picker_query.trim()).unwrap_or_default();
                    // Shape the full label as one paragraph. Separate flex children
                    // for fuzzy hits clipped the last word against the shortcut.
                    let hit = gpui::HighlightStyle {
                        color: Some(colors.fg_strong),
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    };
                    let highlights = entry.label.char_indices().filter_map(|(i, ch)| {
                        label_indices
                            .binary_search(&i)
                            .is_ok()
                            .then_some((i..i + ch.len_utf8(), hit))
                    });
                    let lbl = div()
                        .flex_1()
                        .min_w_0()
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_size(px(12.5))
                        .text_color(colors.fg)
                        .child(
                            gpui::StyledText::new(entry.label.clone()).with_highlights(highlights),
                        );
                    let v_p = view.clone();
                    let pick_msg = entry.on_pick.clone();
                    let mut right = div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0));
                    if spec.active_key.as_deref() == Some(entry.key.as_str()) {
                        right = right.child(SableBadge::new("Selected", SableTone::Info));
                    }
                    if let Some(k) = &entry.keys_hint {
                        right = right.child(SableKbd::new(k.clone()));
                    }
                    let expired = match &entry.on_pick {
                        ShellOrAppMsg::Expired(reason) => Some(reason.as_str()),
                        _ => None,
                    };
                    let option_id = format!("picker:option:{}", entry.key);
                    reg_chrome(
                        &option_id,
                        expired.unwrap_or(&entry.label),
                        TargetKind::Action,
                        YankSpec::payload(entry.yank.clone()),
                    );
                    let row = div()
                        .id(SharedString::from(option_id.clone()))
                        .cursor_pointer()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(if is_sel {
                            colors.accent.alpha(0.20)
                        } else {
                            colors.surface_raised
                        })
                        .border_l(px(2.))
                        .border_color(if is_sel {
                            colors.accent
                        } else {
                            colors.surface_raised
                        })
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .on_click(move |_, _, cx| {
                            v_p.update(cx, |s, cx| s.accept_top_overlay(pick_msg.clone(), cx))
                        });
                    // A worker reply must not shift a different command under
                    // the pointer. Measure the same wrapping and paint the reason
                    // in that space, even across a resize.
                    let row = if let Some(reason) = expired {
                        row.relative()
                            .child(lbl.opacity(0.))
                            .child(right.opacity(0.))
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.5))
                                            .text_color(colors.fg_alt)
                                            .child(reason.to_owned()),
                                    ),
                            )
                    } else {
                        row.child(lbl).child(right)
                    };
                    list = list.child(
                        crate::target::probe_region(
                            &book,
                            option_id,
                            Some("clip:picker".to_owned()),
                            row,
                        )
                        .w_full()
                        .flex_shrink_0(),
                    );
                }
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px((book.viewport().w - 32.).clamp(0., 560.)))
                        .mt(px(top))
                        .bg(colors.overlay)
                        .border(px(1.))
                        .border_color(colors.overlay_border)
                        .shadow(overlay_shadow(colors.shadow_overlay))
                        .rounded(px(8.0))
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.fg_strong)
                                        .child(spec.title.clone()),
                                )
                                .child(cancel),
                        )
                        .child(input_box)
                        .child(crate::target::probe_scroll_bounds(
                            &book,
                            "clip:picker",
                            list,
                        ))
                        .child(div().text_size(px(12.)).text_color(colors.fg_alt).child(
                            if filtered.is_empty() {
                                "Ctrl+u clears the search".to_owned()
                            } else if ov.spec.picker_lost {
                                "That choice is gone  ·  ↑↓ choose again".to_owned()
                            } else if book.viewport().w < 400. {
                                format!(
                                    "{}/{}  ·  ↑↓ move  ·  Enter chooses",
                                    sel + 1,
                                    filtered.len()
                                )
                            } else {
                                format!(
                                    "{} of {}    ·    ↑ ↓ move    ·    Enter chooses",
                                    sel + 1,
                                    filtered.len()
                                )
                            },
                        )),
                );
                deferred(scrim().flex_col().items_center().child(panel))
                    .with_priority(OVERLAY_PRIORITY)
                    .into_any_element()
            }
            ActiveOverlaySpec::CustomModal(spec) => {
                reg_chrome(
                    "custom:close",
                    "Close",
                    TargetKind::ModalDismiss,
                    YankSpec::navigation_only(),
                );
                // Keep the title's wrapping width stable as Vim consumes Esc.
                let narrow = book.viewport().w < 380.;
                let v_cl = view.clone();
                let close_btn = probe_target(
                    &book,
                    "custom:close",
                    focused_id == "custom:close",
                    false,
                    cx,
                    SableButton::for_action(
                        "sable-custom-close",
                        "Close",
                        if !narrow && self.mode.is_quiescent() {
                            "Close (Esc)".into()
                        } else {
                            "Close".into()
                        },
                    )
                    .style(ButtonStyle::Ghost)
                    .on_click(move |_, _, cx| {
                        v_cl.update(cx, |s, cx| s.dismiss_top_overlay(cx));
                    })
                    .focused(focused_id == "custom:close"),
                );

                // Build a real UiFrame scoped to PaneId::Overlay so app controls get hints, focus, vim/table state, and bounds checks!
                let mut modal_controls: Vec<RegisteredControl<A::Msg>> = Vec::new();
                let mut modal_errors: Vec<FrameError> = Vec::new();
                let mut modal_order: HashMap<&'static str, Rc<[String]>> = HashMap::new();
                let mut modal_yank_hooks: HashMap<&'static str, YankSelectionHook> = HashMap::new();
                let active_search = match &self.mode {
                    _ if !top => String::new(),
                    ModalMode::Search { query, .. } => query.clone(),
                    _ => self.last_search.clone(),
                };

                let weak_d = view.downgrade();
                let dispatcher: MsgDispatcher<A::Msg> = Rc::new(move |msg, _win, cx| {
                    let _ = weak_d.update(cx, |this, cx| this.dispatch_from_focus(msg, cx));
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
                    let _ = weak_v.update(cx, |shell, cx| shell.click_vim_field(id, pos, cx));
                });

                let scrolls_before = overlay_content_scrolls.len();
                let body_scroll = format!("dialog:{}", ov.id.as_str());
                let body_clip = content_clip_id(&body_scroll);
                let body_el = {
                    let env = ShellRenderEnv {
                        bounds_book: self.bounds_book.clone(),
                        focus_handle: self.focus_handle.clone(),
                        focused_id: focused_id.clone(),
                        search_query: active_search,
                        search_match: self.search_match,
                        focus_stop: self.part.id_in(&focused_id),
                        part: self.part,
                        editing_cell: self.editing_cell.clone(),
                        mode: self.mode.clone(),
                        dispatcher,
                        set_focus,
                        activate_shell_button: Self::shell_button_callback(view),
                        toggle_row_mark: Self::mark_callback(view),
                        cycle_sort,
                        on_vim_click,
                        table_selections: &self.table_selections,
                        table_sorts: &self.table_sorts,
                        table_filters: &self.table_filters,
                        current_rows: &self.current_rows,
                        empty_filter_escape: self.empty_filter_escape,
                        refiltered: self.refiltered,
                        wanted: self.wanted_controls(),
                        search_origin: self.search_origin(),
                        registers_all: self.looks_for_field(),
                        table_scrolls: &mut self.table_scrolls,
                        content_scrolls: &mut self.content_scrolls,
                        vim_fields: &ov.spec.vim_fields,
                        cell_editor: self.cell_editor.clone(),
                        visual_ids: self.last_rendered_visual_ids.iter().cloned().collect(),
                        open_range: self
                            .range_table
                            .map(|table| (table, self.last_rendered_visual_ids.as_slice())),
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
                    ui.feedback_active_layer = top;
                    ui.logs = Some(&mut self.logs);
                    ui.modal_app = Some(&self.app);
                    ui.tables_below = Some(&self.table_row_order);
                    ui.active_clip = Some(body_clip.clone());
                    (spec.render_body)(&mut ui)
                };
                // A body with its own scroll area keeps the rest in place.
                let own_scroll = overlay_content_scrolls.len() > scrolls_before;
                if own_scroll {
                    for ctrl in &mut modal_controls {
                        ctrl.scroll_clip.take_if(|clip| **clip == *body_clip);
                    }
                }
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
                            .text_color(colors.fg_alt)
                            .child(sub.clone()),
                    );
                }
                // A nested scroll area needs a definite height to resolve
                // its clip. The header and footer keep their natural size.
                let handle = &ov.spec.panel_scroll;
                let body = selection::scope(
                    div(),
                    &book,
                    PaneId::Overlay,
                    (!own_scroll).then(|| (body_scroll.as_str(), handle.clone())),
                )
                .id("sable-custom-body")
                .w_full()
                .min_h_0()
                .when(!spec.fits_content, |body| body.max_h(px(520.0)));
                let (body, thumb) = if own_scroll {
                    let height = (!spec.fits_content).then_some(spec.scroll_height_px);
                    let body = body
                        .when_some(height, |body, height| body.h(px(height)))
                        .flex()
                        .flex_col()
                        .overflow_hidden();
                    (body, None)
                } else {
                    self.content_scrolls
                        .insert(body_scroll.clone(), handle.clone());
                    let bar = margin_bar(&body_scroll, handle);
                    overlay_content_scrolls.push(MountedScroll::overlay(body_scroll));
                    let body = body.overflow_y_scroll().track_scroll(handle);
                    (body, bar)
                };
                let body = crate::target::probe_scroll(
                    &book,
                    &body_clip,
                    handle,
                    body.child(body_el.into_any()),
                )
                .relative()
                .w_full()
                .min_h_0()
                .flex()
                .flex_col()
                .children(thumb);
                let card = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .id("sable-custom-card")
                        .w(px(spec.width_px.min((book.viewport().w - 32.).max(0.))))
                        .max_h(px(if spec.fits_content {
                            book.viewport().h * 0.85
                        } else {
                            (book.viewport().h - 24.).clamp(0., 640.)
                        }))
                        .p(px(16.0))
                        .rounded(px(8.0))
                        .bg(colors.overlay)
                        .text_color(colors.fg)
                        .border(px(1.))
                        .border_color(colors.overlay_border)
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
                                .gap(px(6.0))
                                .flex_shrink_0()
                                .child(hdr_left.flex_1().min_w_0())
                                .child(
                                    close_btn
                                        .w(px(if narrow { 64. } else { 102. }))
                                        .flex_shrink_0(),
                                ),
                        )
                        .child(body),
                );
                deferred(
                    scrim()
                        .items_center()
                        .justify_center()
                        .on_click(move |event, _, cx| {
                            v_bg.update(cx, |s, cx| s.click_backdrop(event, cx));
                        })
                        .child(card),
                )
                .with_priority(OVERLAY_PRIORITY)
                .into_any_element()
            }
            ActiveOverlaySpec::Help { active_tab } => {
                let mut tabs = SableCluster::new();
                let compact = book.viewport().w < 540.;
                let labels = if compact {
                    ["Navigate", "Leader", "Local (,)"]
                } else {
                    ["Navigation & selection", "Leader (SPC)", "Screen local (,)"]
                };
                for (tid, lbl) in ["nav", "edit", "local"].into_iter().zip(labels) {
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
                    .focused(focused_id == full_id)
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
                        })
                        .focused(focused_id == "help:close"),
                );
                let scroll_id = format!("help:{active_tab}");
                let scroll = self
                    .content_scrolls
                    .entry(scroll_id.clone())
                    .or_default()
                    .clone();
                let help_clip = content_clip_id(&scroll_id);
                overlay_content_scrolls.push(MountedScroll::overlay(scroll_id));
                let mut list = div()
                    .id("sable-help-scroll")
                    .w_full()
                    .max_h(px(420.0).min(px(book.viewport().h - 180.)))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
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
                    self.leader_help()
                } else {
                    let mut navigation: Vec<(String, String)> = vec![
                        (
                            "Enter".into(),
                            "Do what a click on the focused control does".into(),
                        ),
                        ("o".into(), "Open row details, a picker or a fold".into()),
                        (
                            "x".into(),
                            "Mark a row, or switch a toggle or choice".into(),
                        ),
                        (
                            "h j k l".into(),
                            "Move to the neighbor in that direction".into(),
                        ),
                        (
                            "{ }".into(),
                            "Move to the previous or next section, table or card".into(),
                        ),
                        (
                            "gg G".into(),
                            "Go to the first or last item, or to either end of the text".into(),
                        ),
                        ("Ctrl+d Ctrl+u".into(), "Move half a page".into()),
                        (
                            "Ctrl+e Ctrl+y".into(),
                            "Scroll a line without moving focus".into(),
                        ),
                        ("Ctrl+h j k l".into(), "Move to the next pane".into()),
                        (
                            "H J K L".into(),
                            "Scroll the area without moving focus".into(),
                        ),
                        (
                            "f".into(),
                            "Jump to any visible control by its tag. F moves the focus only".into(),
                        ),
                        (
                            ";y ;x ;d".into(),
                            "Copy, switch or delete by tag, keeping the focus".into(),
                        ),
                        (
                            "v".into(),
                            "Start a range. Enter marks its rows, or unmarks them if all are marked"
                                .into(),
                        ),
                        (
                            "o y Esc".into(),
                            "In a range, go to its other end, copy it or drop it".into(),
                        ),
                        (
                            "gv vie".into(),
                            "Select the last range again, or every row".into(),
                        ),
                        ("]m [m".into(), "Go to the next or previous marked row".into()),
                        ("X".into(), "Clear all marks of the table".into()),
                        ("yy".into(), "Copy the focused item".into()),
                        (
                            "dd".into(),
                            if self.deletes_rows() {
                                "Delete the focused item, or empty the field".into()
                            } else {
                                "Empty the focused field".into()
                            },
                        ),
                        ("cc".into(), "Clear the focused field or cell and type".into()),
                        ("p".into(), "Paste into the focused field or cell".into()),
                        (
                            "Ctrl+a Ctrl+x".into(),
                            "Raise or lower a number, or go to the next or previous option".into(),
                        ),
                        (".".into(), "Repeat the last change on the focused control".into()),
                        ("u Ctrl+r".into(), "Undo or redo a change, marks included".into()),
                        (
                            "Alt+j Alt+k".into(),
                            "Move the focused item down or up in its list".into(),
                        ),
                        (
                            "w b 0 $".into(),
                            "Move along a table row, over its checkbox and cells".into(),
                        ),
                        (
                            "s".into(),
                            "Sort by the focused cell's column".into(),
                        ),
                        (
                            "i a A".into(),
                            "Type in a field, as Enter does. e opens it in Vim Normal".into(),
                        ),
                        (
                            "Tab Shift+Tab".into(),
                            "Go to the next or previous control in a form".into(),
                        ),
                        ("gi".into(), "Type in the last field you edited".into()),
                        ("]e [e".into(), "Go to the next or previous field with an error".into()),
                        ("]r [r".into(), "Go to the next or previous empty required field".into()),
                        ("Ctrl+Enter".into(), "Press the main button of a form".into()),
                        ("Ctrl+t".into(), "Select and copy any text on screen".into()),
                        (
                            "/ n N".into(),
                            "Search, then go to the next or previous match".into(),
                        ),
                        (
                            "zz zt zb za".into(),
                            "Center the row, put it at the top or bottom, or fold a branch".into(),
                        ),
                        ("Space".into(), "Open the command menu".into()),
                        (
                            "Ctrl++ Ctrl+- Ctrl+0".into(),
                            "Zoom in, zoom out or go back to 100%".into(),
                        ),
                        (
                            ", :".into(),
                            "Run a command of this screen, or type one".into(),
                        ),
                        ("Esc".into(), "Step back, close a dialog or leave the page".into()),
                    ];
                    if self.has_capture() {
                        navigation.push(("Space c".into(), "Resume capture mode after Esc".into()));
                    }
                    if self.overlays.frames().len() == 1 && self.has_results() {
                        let what = "Go to the next or previous result on this page";
                        navigation.insert(0, ("n N".into(), what.into()));
                    }
                    if self.feedback.is_some() {
                        navigation.insert(0, ("F8".into(), "Pin feedback to this view".into()));
                    }
                    navigation
                };
                for (keys, description) in rows {
                    let row = div()
                        .w_full()
                        .flex()
                        .flex_shrink_0()
                        .py(px(4.))
                        .border_b(px(1.))
                        .border_color(colors.border);
                    let text = div()
                        .min_w_0()
                        .whitespace_normal()
                        .text_size(px(12.0))
                        .line_height(px(17.))
                        .text_color(colors.fg)
                        .child(description);
                    list = list.child(if compact {
                        row.flex_col()
                            .items_start()
                            .gap(px(3.))
                            .child(SableKbd::new(keys))
                            .child(text.w_full())
                    } else {
                        row.flex_row()
                            .items_start()
                            .gap(px(10.))
                            .justify_between()
                            .child(SableKbd::new(keys))
                            .child(text.flex_1().text_right())
                    });
                }
                let panel = probe_only(
                    &book,
                    "region:overlay",
                    div()
                        .w(px(620.0).min(px(book.viewport().w - 20.)))
                        .bg(colors.overlay)
                        .text_color(colors.fg)
                        .border(px(1.))
                        .border_color(colors.overlay_border)
                        .shadow(overlay_shadow(colors.shadow_overlay))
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
                                        .child(if compact {
                                            "Shortcuts"
                                        } else {
                                            "Keyboard shortcuts"
                                        }),
                                )
                                .child(close_btn),
                        )
                        .child(tabs)
                        .child(crate::target::probe_scroll_bounds(&book, help_clip, list))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(colors.fg_alt)
                                .child("J / K scroll   ·   gg top   ·   G end"),
                        ),
                );
                deferred(scrim().items_center().justify_center().child(panel))
                    .with_priority(OVERLAY_PRIORITY)
                    .into_any_element()
            }
        }
    }
}

// Drawn in the dialog's margin so that it never reflows the body.
fn margin_bar(id: &str, handle: &ScrollHandle) -> Option<gpui::Div> {
    ContentScrollInfo::measure(handle).overflows().then(|| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-11.))
            .child(ScrollBar::vertical(id, handle.clone()))
    })
}

type MsgDispatcher<Msg> = Rc<dyn Fn(Msg, &mut Window, &mut App)>;
type FocusCallback = Rc<dyn Fn(String, &mut App)>;
type SortCallback = Rc<dyn Fn(&'static str, &'static str, &mut App)>;
type VimClickCallback = Rc<dyn Fn(String, gpui::Point<gpui::Pixels>, &mut App)>;

impl<A: ModalApp> ModalShell<A> {
    fn point_in_toast(&self, x: f32, y: f32) -> bool {
        self.bounds_book.regions().iter().any(|(name, obs)| {
            let r = obs.bounds;
            name.starts_with("toast:") && x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()
        })
    }

    fn render_toasts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let toasts = self.app.toasts();
        if toasts.is_empty() {
            return None;
        }
        let visible = select_visible_toasts(&toasts, ToastCard::is_hold, MAX_VISIBLE_TOASTS);
        let vp = self.bounds_book.viewport();
        let margin_x = if vp.w > 0. && vp.w < 360. { 8. } else { 12. };
        let max_w = if vp.w > 0. {
            (vp.w - margin_x * 2.).clamp(120., 320.)
        } else {
            320.
        };
        let bottom_offset = 32.;
        let max_h = if vp.h > 0. {
            (vp.h - bottom_offset - 8.).max(32.)
        } else {
            280.
        };
        let colors = cx.theme().colors.clone();
        let mono = cx.theme().metrics.font_mono.clone();

        let mut stack = div()
            .absolute()
            .bottom(px(bottom_offset))
            .right(px(margin_x))
            .w(px(max_w))
            .max_h(px(max_h))
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_end()
            .items_end()
            .gap(px(6.));

        if visible.hidden_holds > 0 {
            let chip = div()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(12.))
                .bg(colors.overlay)
                .border(stroke(1.))
                .border_color(colors.overlay_border)
                .shadow(overlay_shadow(colors.shadow_overlay))
                .text_size(px(11.))
                .line_height(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.fg_alt)
                .whitespace_nowrap()
                .child(format!("+{} more", visible.hidden_holds));
            stack = stack.child(
                probe_named_region(&self.bounds_book, "toast:overflow", None, chip).flex_shrink_0(),
            );
        }

        for card in visible.items {
            let (tone_color, border_color, msg_color) = match card.tone {
                ToastTone::Neutral => (colors.fg_muted, colors.overlay_border, colors.fg),
                ToastTone::Accent => (colors.accent, colors.overlay_border, colors.fg_strong),
                ToastTone::Danger => (colors.danger, colors.danger, colors.fg_strong),
            };
            let mut body_col = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(msg_color)
                        .child(card.message.clone()),
                );
            if let Some(detail) = &card.detail {
                body_col = body_col.child(
                    div()
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .text_color(colors.fg_alt)
                        .child(detail.clone()),
                );
            }

            let mut row = div()
                .w_full()
                .px(px(10.))
                .py(px(8.))
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .child(body_col);

            if card.countdown.is_some() || card.action.is_some() {
                let mut right = div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.));
                if let Some(cd) = card.countdown {
                    right = right.child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .text_color(colors.fg_alt)
                            .whitespace_nowrap()
                            .child(cd.display_secs()),
                    );
                }
                if let Some(act) = &card.action {
                    let msg = act.msg.clone();
                    let btn_id = SharedString::from(format!("sable-toast-action-{}", card.id));
                    let action_region = format!("toast:action:{}", card.id);
                    let btn = div()
                        .id(btn_id)
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(4.))
                        .bg(colors.surface_raised)
                        .border(stroke(1.))
                        .border_color(colors.overlay_border)
                        .text_size(px(11.5))
                        .line_height(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg_strong)
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            cx.stop_propagation();
                            shell.dispatch_app_msg(msg.clone(), cx);
                        }))
                        .child(act.label.clone());
                    right = right.child(probe_named_region(
                        &self.bounds_book,
                        &action_region,
                        None,
                        btn,
                    ));
                }
                row = row.child(right);
            }

            let card_id = SharedString::from(format!("sable-toast-{}", card.id));
            let card_region = format!("toast:{}", card.id);
            let mut card_el = div()
                .id(card_id)
                .w_full()
                .rounded(px(6.))
                .bg(colors.overlay)
                .border(stroke(1.))
                .border_color(border_color)
                .shadow(overlay_shadow(colors.shadow_overlay))
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(row);

            if let Some(cd) = card.countdown {
                let progress_region = format!("toast:progress:{}", card.id);
                let fill = div().size_full().bg(tone_color);
                card_el = card_el.child(
                    div().w_full().h(px(3.)).bg(colors.bg_sunken).child(
                        probe_named_region(&self.bounds_book, &progress_region, None, fill)
                            .h_full()
                            .w(gpui::relative(cd.progress())),
                    ),
                );
            }

            stack = stack.child(
                probe_named_region(&self.bounds_book, &card_region, None, card_el)
                    .w_full()
                    .flex_shrink_0(),
            );
        }

        Some(deferred(stack).with_priority(70).into_any_element())
    }
}

impl<A: ModalApp> Render for ModalShell<A> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(any(test, feature = "testkit"))]
        crate::key_log::bound(self.current_screen_spec().title, || {
            self.app.local_keymap(self.screen)
        });
        #[cfg(any(test, feature = "testkit"))]
        crate::key_log::bound_everywhere(|| self.app.leader_keymap());
        #[cfg(any(test, feature = "testkit"))]
        crate::key_log::said(
            self.current_screen_spec().title,
            &self.displayed_status(),
            || {
                let mut texts = vec![
                    self.bounds_book.text.screen_text(),
                    self.overlay_heading().unwrap_or_default(),
                ];
                texts.extend(self.active_controls().map(|control| control.label.clone()));
                texts
            },
        );
        // Text without a size of its own is sized in rems.
        window.set_rem_size(px(16.));
        self.remember_row();
        if !matches!(
            self.mode,
            ModalMode::UiNormal {
                pending: Some(PendingUiChord::LocalLeader(_)),
                ..
            }
        ) {
            self.pending_local = None;
        }
        if self.leader_prefix().is_none() {
            self.pending_leader.clear();
        }
        let title = self.app.window_title();
        if title != self.title {
            window.set_window_title(title.as_deref().unwrap_or(&self.default_title));
            self.title = title;
        }
        if self.mode.hint_session().is_none() {
            self.hints.clear();
        }
        let reading_areas = self.track_text_layout(window, cx);
        // Epoch-stamped BoundsBook: advance frame epoch & evict stale prior-frame rects!
        let painted_bars = self.bounds_book.text.bars();
        self.bounds_book
            .text
            .focus_bar(self.focused_id.strip_prefix("scroll-x:"));
        self.bounds_book.begin_frame();
        let previous = self.bounds_book.viewport();
        self.bounds_book.record_viewport(window.viewport_size());
        if self.bounds_book.viewport() != previous
            && let Some(top) = self.overlays.top()
            && matches!(top.spec.spec, ActiveOverlaySpec::Picker(_))
        {
            top.spec
                .panel_scroll
                .scroll_to_item(top.spec.picker_selected);
        }
        let scale_changed = self.display_scale != window.scale_factor();
        // A wheel gesture or a change of document can retire an End request.
        if let Some(id) = &self.explicit_end
            && (!self
                .active_content_scrolls
                .iter()
                .any(|scroll| scroll.id == *id)
                || self.content_scrolls.get(id).is_none_or(|handle| {
                    let scroll = ContentScrollInfo::measure(handle);
                    scroll.max_offset_px - scroll.offset_px >= SCROLL_EDGE_EPS_PX
                }))
        {
            self.explicit_end = None;
        }
        if scale_changed || self.bounds_book.viewport() != previous {
            self.display_scale = window.scale_factor();
            // A viewport change can rewrap a proof even on one display.
            // Keep its last line visible if the reader had reached the
            // end. Live logs have their own anchor and follow policy.
            for (id, handle) in &self.content_scrolls {
                let scroll = ContentScrollInfo::measure(handle);
                if !self.logs.contains_key(id)
                    && (self.explicit_end.as_ref() == Some(id)
                        || (scale_changed && scroll.overflows()))
                    && (scroll.max_offset_px - scroll.offset_px).abs() < SCROLL_EDGE_EPS_PX
                {
                    handle.scroll_to_bottom();
                }
            }
        }
        if !self.focus_handle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }

        let view = cx.entity();
        let weak_disp = view.downgrade();
        let dispatcher: MsgDispatcher<A::Msg> = Rc::new(move |msg, _, cx| {
            if let Some(ent) = weak_disp.upgrade() {
                ent.update(cx, |shell, cx| shell.dispatch_from_focus(msg, cx));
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
                ent.update(cx, |shell, cx| shell.click_vim_field(id, pos, cx));
            }
        });

        let previous_index = self.row_around_focus();
        let range_origin = self.range_anchor().and_then(|anchor| {
            let id = self.active_table_id()?;
            let key = self.table_row_order.get(id)?.get(anchor)?;
            Some((id, key.clone()))
        });
        // Paint the range on the same keys even when this layout changes their order.
        let visual_vec = self.current_visual_keys();
        self.range_table = (!visual_vec.is_empty())
            .then(|| self.active_table_id())
            .flatten();
        self.last_rendered_visual_ids = visual_vec.clone();
        let visual_ids: HashSet<String> = visual_vec.into_iter().collect();
        // Remember the table across a change in its rows, whether caused
        // by a filter, a dialog, or a worker removing a row.
        let row_table = self.row_destination();
        let focused_key = self.focused_row().map(|(_, key)| key.to_owned());
        // Hold the old callback until we know whether the new layout
        // still has that field or the same editable row and column.
        let outgoing_edit = self.edited();
        self.empty_filter_escape = self.table_hidden_by_filter();
        // Reuse the rule that ranked the hits for this frame's highlights.
        self.search_match = self.current_search_rule();
        self.controls.clear();
        self.frame_errors.clear();
        let search_query = match &self.mode {
            ModalMode::Search { query, .. } => query.clone(),
            _ => self.last_search.clone(),
        };

        // Render toolbar chrome controls (only on base layer when no overlay masks them)
        let viewport_w = self.bounds_book.viewport().w;
        let compact_buttons = viewport_w < 400.;
        let mut toolbar = SableToolbar::new().compact(compact_buttons);
        let mut toolbar_controls: Vec<RegisteredControl<A::Msg>> = Vec::new();
        let mut overlay_open = !self.overlays.is_empty();
        let toolbar_text = self.app.toolbar_text().filter(|text| !text.is_empty());
        // Preserve every tab stop on narrow desktops. Keep the full
        // names for search, hints and the command palette.
        let compact_tabs = self.screens.len() > 1
            && self
                .screens
                .iter()
                .map(|sc| {
                    let count = self.app.screen_count(sc.id).map_or(0, count_chars);
                    48. + (sc.title.chars().count() + count) as f32 * 7.
                })
                .sum::<f32>()
                + toolbar_text.as_ref().map_or(0., |text| {
                    (text.chars().count() as f32 * 6. + 16.).min(TOOLBAR_TEXT_ROOM)
                })
                + 220.
                > viewport_w;
        let names_open_tab = viewport_w > 460.;
        let shows_counts = !compact_tabs
            || self
                .screens
                .iter()
                .map(|sc| {
                    let count = self.app.screen_count(sc.id).map_or(0, count_chars);
                    let title = if names_open_tab && sc.id == self.screen {
                        sc.title.chars().count() + 3
                    } else {
                        0
                    };
                    30. + (count + title) as f32 * 7.
                })
                .sum::<f32>()
                + 200.
                <= viewport_w;
        let tabs = self.screens.iter().filter(|_| self.has_tabs());
        for (idx, sc) in tabs.enumerate() {
            let tid = format!("nav:screen:{}", sc.slug);
            let lbl = format!("{} · {}", idx + 1, sc.title);
            let caption = if compact_tabs {
                if sc.id == self.screen && names_open_tab {
                    lbl.clone()
                } else {
                    (idx + 1).to_string()
                }
            } else {
                lbl.clone()
            };
            let v = view.clone();
            let sid = sc.id;
            let count = self
                .app
                .screen_count(sid)
                .filter(|_| shows_counts)
                .map(|n| {
                    let name = format!("count:{}", sc.slug);
                    self.toolbar_note(&name, n.to_string(), overlay_open, cx)
                        .flex_shrink_0()
                });
            // A count that changes under a press leaves the tab the same.
            let btn = SableButton::for_action(&tid, &lbl, caption.into())
                .style(if sc.id == self.screen {
                    ButtonStyle::Primary
                } else {
                    ButtonStyle::Ghost
                })
                .suffix(count)
                .tab()
                .compact(compact_buttons)
                .focused(!overlay_open && self.focused_id == tid)
                .on_click(move |_, _, cx| v.update(cx, |s, cx| s.switch_screen(sid, cx)));
            toolbar = toolbar.child(
                probe_target(
                    &self.bounds_book,
                    tid.clone(),
                    !overlay_open && self.focused_id == tid,
                    false,
                    cx,
                    btn,
                )
                .min_w_0(),
            );
            if !overlay_open {
                toolbar_controls.push(RegisteredControl::blank(
                    ControlId::new(tid),
                    PaneId::Toolbar,
                    "region:toolbar".into(),
                    lbl.clone(),
                    lbl.to_lowercase(),
                    YankSpec::navigation_only(),
                    TargetKind::Action,
                ));
            }
        }
        let v_pal = view.clone();
        let v_thm = view.clone();
        let v_hlp = view.clone();
        let colors_tb = cx.theme().colors.clone();
        // Allocate the three actions their intrinsic widths. Only the tab
        // captions and optional experiment labels can give up space.
        toolbar = toolbar.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .justify_end()
                .children(toolbar_text.map(|text| {
                    self.toolbar_note("toolbar", text, overlay_open, cx)
                        .min_w_0()
                        .px(px(8.))
                })),
        );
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
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(11.0))
                    .text_color(colors_tb.fg_muted)
                    .child(ux_f1)
                    .child(ux_f2)
                    .child(ux_f3),
            );
        }
        toolbar = toolbar
            .child(
                probe_target(
                    &self.bounds_book,
                    "nav:btn:palette",
                    !overlay_open && self.focused_id == "nav:btn:palette",
                    false,
                    cx,
                    SableButton::new("sable-tb-pal", "SPC SPC")
                        .compact(compact_buttons)
                        .style(ButtonStyle::Secondary)
                        .prefix("⌕")
                        .on_click(move |_, _, cx| {
                            v_pal.update(cx, |s, cx| s.open_command_palette(cx))
                        })
                        .focused(!overlay_open && self.focused_id == "nav:btn:palette"),
                )
                .flex_shrink_0(),
            )
            .child(
                probe_target(
                    &self.bounds_book,
                    "nav:btn:theme",
                    !overlay_open && self.focused_id == "nav:btn:theme",
                    false,
                    cx,
                    SableButton::new("sable-tb-thm", "Theme")
                        .compact(compact_buttons)
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| {
                            v_thm.update(cx, |s, cx| s.run_shell_command("toggle-theme", cx))
                        })
                        .focused(!overlay_open && self.focused_id == "nav:btn:theme"),
                )
                .flex_shrink_0(),
            )
            .child(
                probe_target(
                    &self.bounds_book,
                    "nav:btn:help",
                    !overlay_open && self.focused_id == "nav:btn:help",
                    false,
                    cx,
                    SableButton::new("sable-tb-hlp", "?")
                        .style(ButtonStyle::Ghost)
                        .on_click(move |_, _, cx| v_hlp.update(cx, |s, cx| s.open_help_overlay(cx)))
                        .focused(!overlay_open && self.focused_id == "nav:btn:help"),
                )
                .flex_shrink_0(),
            );
        if !overlay_open {
            for (id, lbl) in [
                ("nav:btn:palette", "Command Palette"),
                ("nav:btn:theme", "Theme"),
                ("nav:btn:help", "Help"),
            ] {
                toolbar_controls.push(RegisteredControl::blank(
                    ControlId::new(id),
                    PaneId::Toolbar,
                    "region:toolbar".into(),
                    lbl.into(),
                    lbl.to_lowercase(),
                    YankSpec::navigation_only(),
                    TargetKind::Action,
                ));
            }
        }

        // Render app panes via disjointly borrowed UiFrame (never holds &mut self.app!)
        let mut requested_vim_fields: Vec<(String, String, bool)> = Vec::new();
        let mut requested_tables: Vec<&'static str> = Vec::new();
        let mut requested_content_scrolls: Vec<MountedScroll> = Vec::new();
        let mut new_table_order: HashMap<&'static str, Rc<[String]>> = HashMap::new();
        let mut new_table_yank_hooks: HashMap<&'static str, YankSelectionHook> = HashMap::new();
        let mut base_controls: Vec<RegisteredControl<A::Msg>> = toolbar_controls;
        let mut frame_errors: Vec<FrameError> = Vec::new();

        let show_sb =
            !self.maximized && self.current_screen_spec().has_sidebar && self.show_sidebar;
        let show_aside = !self.maximized && self.show_aside;
        let show_bottom = !self.maximized && self.is_bottom_visible();
        let screen = self.screen;

        let focus_stop = self.focus_stop();
        let saved_stop = self.overlays.frames().first().map(|frame| {
            let saved = &frame.saved_focus;
            saved.part.id_in(&saved.target_id)
        });
        let (sb_el, main_el, bot_el, aside_el, command_bars) = {
            let env = ShellRenderEnv {
                bounds_book: self.bounds_book.clone(),
                focus_handle: self.focus_handle.clone(),
                focused_id: if overlay_open || self.reading.is_some() {
                    String::new()
                } else {
                    self.focused_id.clone()
                },
                search_match: self.search_match,
                search_query: if overlay_open {
                    String::new()
                } else {
                    search_query
                },
                focus_stop: if overlay_open || self.reading.is_some() {
                    String::new()
                } else {
                    focus_stop.clone()
                },
                part: self.part,
                editing_cell: self.editing_cell.clone(),
                mode: self.mode.clone(),
                dispatcher,
                set_focus,
                activate_shell_button: Self::shell_button_callback(&view),
                toggle_row_mark: Self::mark_callback(&view),
                cycle_sort,
                on_vim_click,
                table_selections: &self.table_selections,
                table_sorts: &self.table_sorts,
                table_filters: &self.table_filters,
                current_rows: &self.current_rows,
                empty_filter_escape: self.empty_filter_escape,
                refiltered: self.refiltered,
                wanted: self.wanted_controls(),
                search_origin: self.search_origin(),
                registers_all: self.looks_for_field(),
                table_scrolls: &mut self.table_scrolls,
                content_scrolls: &mut self.content_scrolls,
                vim_fields: &self.vim_fields,
                cell_editor: self.cell_editor.clone(),
                visual_ids,
                open_range: self
                    .range_table
                    .map(|table| (table, self.last_rendered_visual_ids.as_slice())),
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
            ui.feedback_active_layer = !overlay_open;
            ui.window = Some(window);
            ui.last_columns = self.last_columns.get(&self.screen);
            if saved_stop.is_some() {
                ui.next_focus = saved_stop.as_deref();
            } else if let Some(request) = self.pending_focus.as_ref().filter(|r| r.layer.is_none())
            {
                ui.next_focus = Some(&request.id);
                ui.next_column = request
                    .column
                    .as_ref()
                    .map(|(pane, name)| (*pane, name.as_str()));
            }
            ui.logs = Some(&mut self.logs);
            if self.reading.is_some() && !overlay_open {
                ui.parked_focus = Some(&focus_stop);
                ui.reading_areas = reading_areas;
            }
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
            (sb, main, bot, aside, ui.command_bars)
        };

        let mut need_refresh = self.reconcile_command_bars(command_bars);
        overlay_open = !self.overlays.is_empty();

        // The app can drop a split during a window resize. Use the new
        // layout for the keyboard target and panel before its first paint.
        let bottom_mounted = bot_el.is_some();
        // The app decides whether a pane fits, so only this frame can tell.
        let missing = match self.split_requested.take() {
            Some(PaneId::Bottom) if !bottom_mounted => Some("lower"),
            Some(PaneId::Sidebar) if sb_el.is_none() => Some("side"),
            Some(PaneId::Inspector) if aside_el.is_none() => Some("detail"),
            _ => None,
        };
        if let Some(name) = missing {
            self.set_status(format!("No {name} pane at this window size"));
        }
        if let ModalMode::Resize { horizontal_slot } = self.mode {
            let slots = Self::split_slots(sb_el.is_some(), aside_el.is_some(), bottom_mounted);
            if slots.is_empty() {
                self.mode = self.rest_mode();
                self.set_status("No open panes to resize".into());
            } else {
                self.mode = ModalMode::Resize {
                    horizontal_slot: SplitLayout::target_for_axis(
                        SplitAxis::Horizontal,
                        self.active_pane,
                        horizontal_slot,
                        &slots,
                    ),
                };
            }
        }

        // Initialize newly requested editors and table selections
        let (changed, mut mounted) = Self::sync_fields(
            &mut self.vim_fields,
            requested_vim_fields,
            &self.register_store,
            &self.field_gone,
            &mut frame_errors,
            cx,
        );
        need_refresh |= changed;
        for tid in requested_tables {
            self.table_selections.entry(tid).or_default();
        }
        let previous_rows = std::mem::replace(&mut self.table_row_order, new_table_order);
        let refiltered = self.refiltered.take();
        let restored_row = self.restored_row.take();
        let restored_rows = std::mem::take(&mut self.restored_rows);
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
                        .max_h(gpui::relative(0.5))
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
        if let Some(layer) = self.overlays.top_mut() {
            layer.spec.opening = false;
        }
        let overlays_snap = self.overlays.frames().to_vec();
        let mut overlay_els: Vec<AnyElement> = Vec::new();
        let mut overlay_tables: Vec<&'static str> = Vec::new();
        let mut overlay_content_scrolls: Vec<MountedScroll> = Vec::new();
        for mut ov in overlays_snap {
            let mut overlay_vim_fields = Vec::new();
            if self.overlays.top().is_some_and(|top| top.id == ov.id) {
                self.controls.clear();
                overlay_content_scrolls.clear();
            }
            overlay_els.push(self.render_overlay(
                &ov,
                &view,
                &mut overlay_vim_fields,
                &mut overlay_tables,
                &mut overlay_content_scrolls,
                cx,
            ));
            let (changed, new) = Self::sync_fields(
                &mut ov.spec.vim_fields,
                overlay_vim_fields,
                &self.register_store,
                &self.field_gone,
                &mut self.frame_errors,
                cx,
            );
            if changed || new {
                self.overlays.replace(&ov.id, ov.spec);
            }
            need_refresh |= changed;
            mounted |= new;
        }
        for tid in overlay_tables {
            self.table_selections.entry(tid).or_default();
        }
        for scroll in overlay_content_scrolls {
            requested_content_scrolls.retain(|below| below.id != scroll.id);
            requested_content_scrolls.push(scroll);
        }
        self.active_content_scrolls = requested_content_scrolls;
        self.mount_sideways_bars(&painted_bars);
        // Focus can move below because the update dropped its control. Only
        // a key or click of the user shows that they saw the change.
        let unread_change = self.unread_change && self.pending_step.is_none();
        if let Some((id, label)) = self.replaced_action.take()
            && self
                .focused_control()
                .is_some_and(|c| c.id == id && c.label != label)
        {
            self.fall_back_to_close(cx);
            need_refresh = true;
        }
        let leads: Vec<_> = (self.logs.values_mut())
            .filter_map(|log| log.lead.take())
            .collect();
        for stop in leads {
            self.set_focus_id_no_reveal(stop);
        }
        self.settle_reveals();
        need_refresh |= self.settle_part();
        self.settle_value();
        need_refresh |= self.reconcile_range(range_origin);
        self.sync_scroll_regions(window, cx);
        self.sync_sideways_bars(painted_bars, window, cx);
        self.track_hint_layout(window, cx);

        if let Some(lost) = outgoing_edit
            && self.edited().is_none()
            && let Some(value) = {
                self.hold_gone_field(cx);
                self.hold_lost_typing(cx);
                self.retyping = false;
                self.finish_editor(None, cx)
            }
        {
            // A resize can remove the editor without a key or blur event.
            // Finish composition before focus moves. Apply the app message
            // after this frame in case it opens a dialog or changes screens.
            let entity = cx.entity().downgrade();
            window.defer(cx, move |_, cx| {
                let _ = entity.update(cx, |shell, cx| shell.store(lost, value, cx));
            });
            need_refresh = true;
        }
        if let Some(left) = self.left_field.take()
            && self.locate(&left).is_none()
        {
            self.field_gone.set(true);
        }
        self.commanded = false;
        if let Some(control) = self.focused_control()
            && (control.pane != self.active_pane || *control.region != *self.active_region)
        {
            self.set_focus_id_no_reveal(self.focus_stop());
            need_refresh = true;
        }

        if let Some(pending) = self.pending_vim_field.take() {
            if pending.layer.as_ref() == self.overlays.top().map(|f| &f.id)
                && self.try_enter_vim_field_by_id(&pending.id, pending.click, cx)
                && pending.insert
            {
                self.start_vim_edit(Some(TYPE_AT_END), cx);
            }
            need_refresh = true;
        }

        if let Some(PendingFocus { layer, id, .. }) = self.pending_focus.take() {
            if self.can_focus_control()
                && self.overlays.top().map(|f| &f.id) == layer.as_ref()
                && self.locate(&id).is_some()
            {
                self.set_focus_id_no_reveal(id);
            }
            // The view may have used focus_destination() or active_column()
            // to lay out this frame. Repaint even if the target never mounted.
            need_refresh = true;
        }

        if !self.step_waits && !self.waiting_keys.is_empty() && !self.replays_keys {
            let entity = cx.entity().downgrade();
            window.defer(cx, move |window, cx| Self::replay_keys(&entity, window, cx));
        }
        if let Some(step) = self.pending_step.take() {
            self.finish_step(step, cx);
            need_refresh = true;
        }

        if std::mem::take(&mut self.press_saved)
            && let Some((id, _)) = self.pressed_action.take()
        {
            self.pressed_action = self.action_message(id.as_str()).map(|msg| (id, msg));
        }
        if let Some(id) = self.pending_press.take() {
            let entity = cx.entity().downgrade();
            window.defer(cx, move |_, cx| {
                let _ = entity.update(cx, |shell, cx| {
                    if matches!(&shell.press_target, PressTarget::Surface(_, _, Some(t)) if t.as_str() == id)
                    {
                        shell.activate_pressed(id, cx);
                    }
                });
            });
        }

        // Save can disappear while a request runs, then return under the
        // same ID as Retry. A second press still belongs to the old action.
        if let PressTarget::Surface(screen, overlay, id) = &self.press_target
            && (*screen != self.current_screen_spec().slug
                || overlay.as_ref() != self.overlays.top().map(|f| &f.id)
                || id
                    .as_ref()
                    .is_some_and(|id| !self.controls.iter().any(|c| c.id == *id)))
        {
            self.press_target = PressTarget::Expired;
        }

        // Prefer the exact row or command if it survived the trip. The
        // saved table is only a fallback when that target disappeared.
        if self
            .return_table
            .is_some_and(|id| !self.table_row_order.contains_key(id))
            || (self.focus_restored
                && self.focused_control().is_some_and(|c| {
                    c.row_table().is_some() || matches!(c.kind, TargetKind::TableAction { .. })
                }))
        {
            self.return_table = None;
        }
        let empty_table = row_table.filter(|id| {
            self.table_row_order
                .get(id)
                .is_some_and(|rows| rows.is_empty())
        });
        // When a row leaves on its own, stay beside it. A typed filter is a
        // new list and starts at its first result.
        let neighbor = row_table
            .filter(|id| refiltered != Some(*id))
            .and_then(|id| {
                let key = restored_row
                    .as_deref()
                    .or(focused_key.as_deref())
                    .or_else(|| self.focused_id.strip_prefix(&format!("{id}:row:")))?;
                let rows: Vec<&str> = previous_rows
                    .get(id)
                    .map(|rows| rows.iter().map(String::as_str).collect())
                    .filter(|rows: &Vec<&str>| rows.contains(&key))
                    .unwrap_or_else(|| restored_rows.iter().map(String::as_str).collect());
                let at = rows.iter().position(|k| *k == key)?;
                let mut own = self.controls.iter().filter(|c| c.table_id == Some(id));
                let same = own.find(|c| c.table_row_key.as_deref() == Some(key));
                if same.is_some() {
                    return same;
                }
                let mounted: HashMap<&str, &RegisteredControl<A::Msg>> = self
                    .controls
                    .iter()
                    .filter(|c| c.table_id == Some(id))
                    .filter_map(|c| Some((c.table_row_key.as_deref()?, c)))
                    .collect();
                rows[at..]
                    .iter()
                    .chain(rows[..at].iter().rev())
                    .find_map(|k| mounted.get(k).copied())
            });
        let way_in = || row_table.and_then(|table| self.way_into(table));
        let result = neighbor.or_else(way_in).or_else(|| {
            row_table
                .and_then(|id| {
                    self.controls
                        .iter()
                        .find(|c| c.table_id == Some(id) && c.table_row_key.is_some())
                })
                .or_else(|| {
                    let id = empty_table?;
                    self.controls
                        .iter()
                        .find(|c| c.kind.resets_table() == Some(id))
                })
        });
        // A temporary fallback (often Clear) can still be mounted after a
        // correction. Restore row navigation unless focus moved explicitly.
        let restore = self.waiting_key.is_none()
            && self.return_table.is_some()
            && result.is_some_and(|c| c.id.as_str() != self.focused_id);
        let lost = self.focused_control().is_none();
        let mut came_back = false;
        let replacement = if lost && !overlay_open && !self.focused_id.is_empty() {
            let column = self
                .last_columns
                .get(&self.screen)
                .and_then(|columns| columns.get(&self.active_pane))
                .map(String::as_str);
            self.app
                .replacement_focus(self.screen, &self.focused_id, column)
                .and_then(|id| self.control_named(&id))
        } else {
            None
        };
        if (restore || lost)
            && let Some(first) = replacement
                .or(result)
                .or_else(|| {
                    // Never move row commands to another table just because
                    // this one has no matches.
                    let id = empty_table?;
                    self.controls
                        .iter()
                        .find(|c| c.table_id == Some(id))
                        .or_else(|| self.controls.iter().find(|c| c.table_id.is_none()))
                })
                .or_else(|| {
                    self.app
                        .default_focus(self.screen)
                        .filter(|_| !overlay_open)
                        .and_then(|pref| self.control_named(pref))
                })
                .or_else(|| {
                    let mut own = self
                        .controls
                        .iter()
                        .filter(|c| c.pane == PaneId::Main || c.pane == PaneId::Overlay);
                    let first = own.next()?;
                    let way_in = first.table_id.and_then(|table| self.way_into(table));
                    if way_in.is_some() {
                        return way_in;
                    }
                    // The keys of a table work on its rows, not its headings.
                    first
                        .table_col_key
                        .and_then(|_| {
                            own.find(|c| c.table_id == first.table_id && c.table_row_key.is_some())
                        })
                        .or(Some(first))
                })
                .or_else(|| self.controls.first())
        {
            // A vanished target (for example, content that now fits) cannot
            // supply a useful column for the next directional movement.
            let waiting = empty_table.filter(|_| replacement.is_none());
            let stop = self.stop_on_arrival(first.id.as_str());
            let follows = row_table.and_then(|t| self.tail_of(t)?.follows_from_within());
            let tail_focus = row_table.and_then(|table| self.tail_of(table)?.focus.clone());
            self.set_focus_id_no_reveal(stop);
            if let Some(follows) = follows
                && let Some(tail) = row_table.and_then(|table| self.tail_of(table))
            {
                tail.keep_following(follows);
                came_back = !follows && tail.focus == tail_focus;
            }
            self.return_table = waiting;
            need_refresh = true;
        }
        // The first result may appear during a search, e.g. when widening
        // the window brings an action out of More. Only replace a missing hit.
        if let ModalMode::Search { query } = &self.mode
            && !query.trim().is_empty()
            && !self.search_preview_matches(query.trim())
        {
            let hits = self.search_hits(query.trim());
            if let Some(id) = self.first_search_hit(&hits) {
                self.set_focus_id_no_reveal(self.stop_on_arrival(&id));
                self.set_status(String::new());
                need_refresh = true;
            }
        }
        self.check_waiting_key();
        let (stays, brought) = self.bring_focus();
        let at_top = self.settle_tops(window, cx);
        need_refresh |= stays || brought;
        self.unread_change |= unread_change;
        let restored = std::mem::take(&mut self.focus_restored);
        // The next frame scrolls to the row with the focus.
        self.focus_restored = stays;
        let index = self.row_around_focus();
        let held = previous_index.zip(index).is_some_and(|(before, after)| {
            self.focused_row()
                .and_then(|(table, _)| self.logs.get(&format!("clip:table:{table}")))
                .is_some_and(|log| log.held_still(before, after))
        });
        // A row that was not laid out had no place to scroll to until now.
        let found = self
            .focused_row()
            .and_then(|(table, _)| self.logs.get(&format!("clip:table:{table}")))
            .is_some_and(|log| log.window.borrow().found_cursor);
        let moved = !self.focus_detached && (previous_index != index && !held || found);
        self.settle_tails();
        let log = self.focused_control().and_then(|c| c.row_table());
        let log = log.and_then(|table| self.logs.get(&format!("clip:table:{table}")));
        let shows_end = log.is_some_and(|log| log.shows_end);
        self.reveal_rows_around(window, cx);
        let places_row = log.is_some_and(|log| log.window.borrow().is_revealing());
        let left_end = log
            .and_then(|log| log.tail.as_ref())
            .is_some_and(|tail| tail.has_left_end());
        if shows_end && left_end {
            // This frame scrolls to the end, so the next one reveals the row.
            self.focus_restored = true;
            need_refresh = true;
        }
        let reveals = (moved || restored || need_refresh) && !came_back;
        if reveals
            && !shows_end
            && !at_top
            && self.reading.is_none()
            && let Some(index) = self.focused_row_index()
            && let Some(id) = self.focused_control().and_then(|c| c.table_id)
            && let Some(handle) = self.table_scrolls.get(id)
            && let Some(log) = self.logs.get(&format!("clip:table:{id}"))
            && let Some(child) = log.window.borrow().child_of(index)
        {
            handle.scroll_to_item(child);
        }
        let focused_table = self.focused_row().map(|(table, _)| table);
        if let Some(table) = refiltered
            && focused_table != Some(table)
            && let Some(handle) = self.table_scrolls.get(table)
        {
            handle.scroll_to_top_of_item(0);
        }
        self.hold_zoomed_lines(window, cx);
        if let Some(id) = self.region_for_layout() {
            let entity = cx.entity().downgrade();
            window.defer(cx, move |_, cx| {
                let _ = entity.update(cx, |shell, cx| shell.reveal_region(&id, cx));
            });
        } else if !shows_end && !places_row && !at_top {
            self.track_focus_layout(window, cx, reveals, held || came_back);
        } else if places_row && self.focused_control().is_some_and(|c| c.inside.is_some()) {
            self.show_control_after_reveal(window, cx);
        }
        // The frame used rules from the previous controls. Paint again if
        // a reply or a new width changed what they should be.
        let stale = self.current_search_rule() != self.search_match
            || self.table_hidden_by_filter() != self.empty_filter_escape;
        if need_refresh || mounted || stale {
            // GPUI ignores refresh requests while drawing. Schedule a frame
            // for freshly mounted editors and newly resolved focus.
            window.defer(cx, |window, _| window.refresh());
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
        let mode_badge = self.mode_badge();
        let capture_cue =
            if self.normal_hints_available() && self.capture_suspended && self.has_capture() {
                "SPC c capture · "
            } else {
                ""
            };
        if self.status_marks.is_some() && self.status_marks != self.focused_table() {
            self.set_status(String::new());
        }
        self.expire_status(cx);
        let status: SharedString = self.displayed_status().into();
        let statusbar = SableStatusbar::new(
            mode_badge,
            status.clone(),
            self.reading.as_ref().map_or_else(
                || format!("{capture_cue}{reg_preview} · {}", self.active_pane.label()),
                selection::Reading::status,
            ),
        )
        .hints(self.shows_key_hints())
        .message_first(self.reading.is_none() && !self.shows_key_hints());

        let mut shell = SableAppShell::new()
            .toolbar(toolbar)
            .statusbar(statusbar)
            .child(row);
        if matches!(self.mode, ModalMode::Capture)
            && let Some(spec) = self.app.capture(self.screen)
        {
            self.capture_scroll_target = spec
                .scroll_target_id()
                .and_then(|id| self.capture_scroll_clip(id));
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
            // Dialogs, hints and key panels are painted outside the page.
            .font_family(cx.theme().metrics.font_sans.clone())
            .on_key_down(move |ev, win, cx| {
                v_key.update(cx, |this, cx| this.on_key_down(ev, win, cx));
            })
            .child(shell);
        root = root.capture_any_mouse_down(cx.listener(Self::capture_press));
        if self.mode.hint_session().is_some() {
            // A deliberate wheel gesture starts a fresh tag. An asynchronous
            // repaint still keeps the original prefix and its bound action.
            root = root.on_scroll(cx.listener(|shell, _, _, cx| {
                if let ModalMode::Hint(session) = &mut shell.mode
                    && !session.prefix.is_empty()
                {
                    session.prefix.clear();
                    shell.set_status(String::new());
                    cx.notify();
                }
            }));
        }
        if self.reading.is_none() {
            root = Self::text_pointer_events(root, cx);
        }

        for ov_el in overlay_els {
            root = root.child(ov_el);
        }
        if let Some(toast_layer) = self.render_toasts(cx) {
            root = root.child(toast_layer);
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
                .border(px(1.))
                .border_color(colors.accent)
                .shadow(overlay_shadow(colors.shadow_overlay))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0));
            // Reserve the status bar, input and panel padding. Each row
            // takes 18 px of text, 8 px of padding and a 4 px gap.
            let capacity = ((self.bounds_book.viewport().h - 80.) / 30.)
                .floor()
                .max(1.) as usize;
            let start = sel
                .saturating_sub(capacity / 2)
                .min(completions.len().saturating_sub(capacity));
            for (idx, comp) in completions.iter().enumerate().skip(start).take(capacity) {
                let is_sel = idx == sel && self.use_completion(line, &comp.command);
                popup = popup.child(
                    div()
                        .w_full()
                        .px(px(8.0))
                        .py(px(4.0))
                        .line_height(px(18.))
                        .gap(px(8.))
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
                                .flex_shrink_0()
                                .max_w(px((self.bounds_book.viewport().w - 80.).max(80.)))
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(if is_sel { colors.fg_strong } else { colors.fg })
                                .child(format!(":{}", comp.command)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(colors.fg_alt)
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
                    .line_height(px(19.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .text_color(colors.fg_strong)
                    .child(format!(":{line}█")),
            );
            root = root.child(
                deferred(
                    Self::key_panel(cx)
                        .absolute()
                        .bottom(px(28.0))
                        .left(px(12.0))
                        .right(px(12.0))
                        .child(popup),
                )
                .with_priority(68),
            );
        }
        if let ModalMode::Search { query } = &self.mode {
            let colors = &cx.theme().colors;
            let mono = cx.theme().metrics.font_mono.clone();
            // The status strip sits below dialog controls even at short
            // heights. Keep the query in front of the overlay scrim.
            root = root.child(
                deferred(
                    Self::key_panel(cx)
                        .absolute()
                        .bottom(px(0.))
                        .left(px(0.))
                        .right(px(0.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.0))
                        .bg(colors.bg_deep)
                        .text_color(colors.fg_strong)
                        .text_size(px(12.5))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(mono)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_start()
                                .child(format!("/{query}█")),
                        )
                        .child(
                            div()
                                .text_color(colors.fg_alt)
                                .max_w(px(170.))
                                .truncate()
                                .child(status),
                        ),
                )
                .with_priority(75),
            );
        }
        if let ModalMode::Hint(session) = &self.mode {
            root = root.child(HintOverlay::new(session.clone(), self.bounds_book.clone()));
        }
        if self.mode.is_quiescent()
            && let Some((dir, clip_rect)) = self.focused_scroll_edge()
        {
            let label = match dir {
                Dir2D::Up => "↑ Focus above · zz to return",
                _ => "↓ Focus below · zz to return",
            };
            let colors = &cx.theme().colors;
            let pill_y = match dir {
                Dir2D::Up => (clip_rect.y + 6.).max(2.),
                _ => (clip_rect.bottom() - 26.).max(clip_rect.y + 2.),
            };
            let pill = div()
                .id("sable-focus-edge-pill")
                .px(px(10.))
                .py(px(3.))
                .rounded(px(12.))
                .bg(colors.overlay)
                .border_color(colors.overlay_border)
                .border(stroke(1.))
                .shadow(overlay_shadow(colors.shadow_overlay))
                .text_size(px(11.5))
                .line_height(px(15.))
                .text_color(colors.fg_alt)
                .whitespace_nowrap()
                .child(label);
            root = root.child(
                deferred(
                    div()
                        .absolute()
                        .top(px(pill_y))
                        .left(px(clip_rect.x + 8.))
                        .w(px((clip_rect.w - 16.).max(80.)))
                        .flex()
                        .justify_center()
                        .child(pill),
                )
                .with_priority(60),
            );
        }
        if let ModalMode::Resize { horizontal_slot } = self.mode {
            let colors = &cx.theme().colors;
            let h_info = horizontal_slot.map_or_else(
                || "H: none".into(),
                |s| format!("H: {} {:.0}px", s.label(), self.splits.size(s)),
            );
            let v_info = if bottom_mounted {
                format!("V: Bottom {:.0}px", self.splits.size(SplitSlot::Bottom))
            } else {
                "V: hidden".into()
            };
            let panel = Self::key_panel(cx).flex().gap(px(6.));
            let panel = if self.bounds_book.viewport().w < 760. {
                panel.flex_col()
            } else {
                panel.flex_row().items_center().justify_between()
            };
            root = root.child(
                deferred(
                    panel
                        .absolute()
                        .bottom(px(34.0))
                        .left(px(16.0))
                        .right(px(16.0))
                        .px(px(12.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(colors.surface_raised)
                        .border(px(2.))
                        .border_color(colors.accent)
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
                        .child(
                            div()
                                .text_size(px(12.0))
                                .line_height(px(17.))
                                .text_color(colors.fg_alt)
                                .child("h/l width · j/k height · Tab cycle · = reset · Esc done"),
                        ),
                )
                .with_priority(65),
            );
        }
        if let ModalMode::UiNormal {
            pending: Some(chord),
            ..
        } = &self.mode
        {
            let panel = match chord {
                PendingUiChord::Leader(prefix) => {
                    let entries = self.leader_menu(prefix);
                    let lbl = if prefix.is_empty() {
                        "SPC".into()
                    } else {
                        format!("SPC {}", prefix.join(" "))
                    };
                    Some(SableWhichKey::new(lbl, entries))
                }
                PendingUiChord::LocalLeader(_) => {
                    let entries: Vec<WhichKeyEntry> = self
                        .pending_local
                        .iter()
                        .flatten()
                        .filter(|b| matches!(b.msg, ShellOrAppMsg::App(_)))
                        .map(|b| WhichKeyEntry {
                            key: b.key.to_string(),
                            label: b.label.to_owned(),
                            group: false,
                        })
                        .collect();
                    Some(SableWhichKey::new(",", entries))
                }
                PendingUiChord::HintVerb => Some(SableWhichKey::new(";", hint_verb_entries())),
                PendingUiChord::ScrollOrFoldZ => Some(SableWhichKey::new("z", z_chord_entries())),
                PendingUiChord::BracketNext | PendingUiChord::BracketPrev => {
                    let way = if *chord == PendingUiChord::BracketNext {
                        "Next"
                    } else {
                        "Previous"
                    };
                    let entry = |key: &str, what: &str| WhichKeyEntry {
                        key: key.into(),
                        label: format!("{way} {what}"),
                        group: false,
                    };
                    Some(SableWhichKey::new(
                        chord.display(),
                        vec![entry("e", "error"), entry("r", "empty required field")],
                    ))
                }
                _ => None,
            };
            if let Some(panel) = panel {
                root = root.child(
                    deferred(
                        Self::key_panel(cx)
                            .absolute()
                            .bottom(px(26.))
                            .left_0()
                            .right_0()
                            .child(panel),
                    )
                    .with_priority(75),
                );
            }
        }
        if matches!(self.mode, ModalMode::VimEdit { .. })
            && self
                .active_vim_entity()
                .is_some_and(|e| e.read(cx).literal_pending())
        {
            let panel = SableWhichKey::new(
                "Ctrl+q",
                vec![
                    WhichKeyEntry {
                        key: "Tab".into(),
                        label: "Insert a literal tab".into(),
                        group: false,
                    },
                    WhichKeyEntry {
                        key: "Esc".into(),
                        label: "Cancel".into(),
                        group: false,
                    },
                ],
            );
            root = root.child(
                deferred(
                    Self::key_panel(cx)
                        .absolute()
                        .bottom(px(26.))
                        .left_0()
                        .right_0()
                        .child(panel),
                )
                .with_priority(75),
            );
        }
        if let Some(layer) = self.text_overlay(cx) {
            root = root.child(layer);
        }
        if self.feedback.as_ref().is_some_and(|f| f.active) {
            let view = cx.entity();
            root = root.child(crate::target::anchored_layer(100, move |cx| {
                view.update(cx, |s, cx| s.render_feedback(cx))
                    .unwrap_or_else(|| div().into_any_element())
            }));
        }
        // GPUI clears pending presses during capture and runs clicks in
        // reverse paint order during bubbling. Register above deferred
        // dialogs (70), below the independent feedback layer (100).
        let release = cx.listener(Self::guard_release);
        let guard = gpui::canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        release(event, window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        root.child(deferred(guard).with_priority(80))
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

impl ShellControlRequest {
    fn timeout(&self) -> Duration {
        // A key sequence waits for a painted frame after each token. Keep
        // the request atomic with respect to parsing, even for a long paste
        // simulation. The driver leaves additional time for the response.
        let keys = match self {
            Self::Keys { seq } => seq.split_whitespace().count(),
            _ => 0,
        };
        Duration::from_secs(5) + Duration::from_millis(250 * keys as u64)
    }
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
                        let timeout = req.timeout();
                        let (tx, rx) = mpsc::sync_channel(1);
                        if req_tx.send_blocking((req, tx)).is_err() {
                            ShellControlResponse {
                                ok: false,
                                error: Some("shell closed".into()),
                                digest: None,
                                state: None,
                            }
                        } else {
                            rx.recv_timeout(timeout).unwrap_or_else(|_| {
                                ShellControlResponse {
                                    ok: false,
                                    error: Some(format!("No response in {timeout:?}. Check state before repeating input.")),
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
    /// Optional app-local font faces to register before resolving theme families.
    pub font_files: Vec<PathBuf>,
    /// Preferred UI family. An unavailable family leaves the system default intact.
    pub font_sans: Option<String>,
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
    /// Where F8 saves notes about this app. F8 does nothing without it. A `SABLE_FEEDBACK_DIR`
    /// that is not empty replaces it at launch.
    pub feedback_dir: Option<PathBuf>,
    /// The version that each note names.
    pub app_version: Option<String>,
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
            font_files: Vec::new(),
            font_sans: None,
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
            feedback_dir: None,
            app_version: None,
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
            let fonts: Vec<_> = opts
                .font_files
                .iter()
                .filter_map(|path| {
                    std::fs::read(path)
                        .inspect_err(|err| {
                            eprintln!("sable: could not load {} ({err})", path.display())
                        })
                        .ok()
                        .map(std::borrow::Cow::Owned)
                })
                .collect();
            if !fonts.is_empty()
                && let Err(err) = cx.text_system().add_fonts(fonts)
            {
                eprintln!("sable: could not register fonts ({err})");
            }
            crate::theme::install_with_family(cx, themes, opts.font_sans);
            let bounds = Bounds::centered(
                None,
                size(gpui::px(opts.width_px), gpui::px(opts.height_px)),
                cx,
            );
            let win_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some(opts.app_id.clone()),
                focus: !opts.no_focus,
                ..Default::default()
            };
            let sock = opts.control_sock.clone();
            let slug = opts.initial_screen_slug.clone();
            let show_ux_toggles = opts.show_ux_toggles;

            let review_dir = std::env::var_os("SABLE_FEEDBACK_DIR").filter(|dir| !dir.is_empty());
            let is_reviewed = review_dir.is_some();
            let feedback_dir = review_dir.map(PathBuf::from).or(opts.feedback_dir);
            cx.open_window(win_opts, move |window, cx| {
                if is_reviewed {
                    window.set_window_title(&opts.app_id);
                }
                let view = cx.new(|cx| {
                    let mut shell = ModalShell::new(app, Some(window), cx);
                    shell.set_show_ux_toggles(show_ux_toggles);
                    shell.default_title.clone_from(&opts.app_id);
                    if let Some(dir) = feedback_dir {
                        let mut feedback = feedback::Feedback::new(dir, opts.app_id);
                        feedback.app_version = opts.app_version;
                        feedback.camera = Some(feedback::picture::of_this_window);
                        shell.feedback = Some(feedback);
                    }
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

/// The most that the app's text in the top bar can take from the tab titles.
const TOOLBAR_TEXT_ROOM: f32 = 180.;

fn count_chars(count: usize) -> usize {
    count.to_string().len() + 1
}

const TYPE_AT_END: &str = "<Esc>GA";

fn split_status(name: &str, open: bool) -> String {
    format!("{name} pane {}", if open { "open" } else { "closed" })
}
