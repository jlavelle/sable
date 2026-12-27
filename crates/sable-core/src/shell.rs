use std::collections::HashSet;

use serde::Serialize;

use crate::core::{Rect2D, sable_match};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum PaneId {
    Toolbar,
    Sidebar,
    Main,
    Bottom,
    Inspector,
    Overlay,
}

impl PaneId {
    pub fn label(self) -> &'static str {
        match self {
            Self::Toolbar => "Toolbar",
            Self::Sidebar => "Sidebar",
            Self::Main => "Main",
            Self::Bottom => "Bottom",
            Self::Inspector => "Inspector",
            Self::Overlay => "Overlay",
        }
    }

    pub fn region_target_id(self) -> &'static str {
        match self {
            Self::Toolbar => "region:toolbar",
            Self::Sidebar => "region:sidebar",
            Self::Main => "region:main",
            Self::Bottom => "region:bottom",
            Self::Inspector => "region:inspector",
            Self::Overlay => "region:overlay",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

impl SplitAxis {
    pub fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum SplitSlot {
    Sidebar,
    Aside,
    Bottom,
}

impl SplitSlot {
    pub const ALL: [Self; 3] = [Self::Sidebar, Self::Aside, Self::Bottom];

    pub fn axis(self) -> SplitAxis {
        match self {
            Self::Sidebar | Self::Aside => SplitAxis::Horizontal,
            Self::Bottom => SplitAxis::Vertical,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sidebar => "Sidebar",
            Self::Aside => "Inspector",
            Self::Bottom => "Bottom",
        }
    }

    pub fn pane(self) -> PaneId {
        match self {
            Self::Sidebar => PaneId::Sidebar,
            Self::Aside => PaneId::Inspector,
            Self::Bottom => PaneId::Bottom,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SplitDim {
    pub slot: SplitSlot,
    pub size_px: f32,
    pub default_px: f32,
    pub min_px: f32,
    pub max_px: f32,
    pub step_px: f32,
}

impl SplitDim {
    pub const fn new(
        slot: SplitSlot,
        default_px: f32,
        min_px: f32,
        max_px: f32,
        step_px: f32,
    ) -> Self {
        Self {
            slot,
            size_px: default_px,
            default_px,
            min_px,
            max_px,
            step_px,
        }
    }

    pub fn clamp(self, value: f32) -> f32 {
        value.clamp(self.min_px, self.max_px)
    }

    pub fn set_size(&mut self, value: f32) -> f32 {
        self.size_px = self.clamp(value);
        self.size_px
    }

    pub fn resize_steps(&mut self, steps: i32) -> f32 {
        self.set_size(self.size_px + (steps as f32) * self.step_px)
    }

    pub fn reset(&mut self) {
        self.size_px = self.clamp(self.default_px);
    }

    pub fn is_valid(self) -> bool {
        self.min_px <= self.max_px
            && self.size_px.is_finite()
            && self.size_px >= self.min_px
            && self.size_px <= self.max_px
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SplitLayout {
    pub sidebar: SplitDim,
    pub aside: SplitDim,
    pub bottom: SplitDim,
}

impl Default for SplitLayout {
    fn default() -> Self {
        Self {
            sidebar: SplitDim::new(SplitSlot::Sidebar, 210.0, 160.0, 340.0, 28.0),
            aside: SplitDim::new(SplitSlot::Aside, 360.0, 240.0, 560.0, 32.0),
            bottom: SplitDim::new(SplitSlot::Bottom, 260.0, 140.0, 440.0, 28.0),
        }
    }
}

impl SplitLayout {
    pub fn dim(&self, slot: SplitSlot) -> SplitDim {
        match slot {
            SplitSlot::Sidebar => self.sidebar,
            SplitSlot::Aside => self.aside,
            SplitSlot::Bottom => self.bottom,
        }
    }

    pub fn dim_mut(&mut self, slot: SplitSlot) -> &mut SplitDim {
        match slot {
            SplitSlot::Sidebar => &mut self.sidebar,
            SplitSlot::Aside => &mut self.aside,
            SplitSlot::Bottom => &mut self.bottom,
        }
    }

    pub fn size(&self, slot: SplitSlot) -> f32 {
        self.dim(slot).size_px
    }

    pub fn set_size(&mut self, slot: SplitSlot, value: f32) -> f32 {
        self.dim_mut(slot).set_size(value)
    }

    pub fn resize_slot(&mut self, slot: SplitSlot, steps: i32) -> f32 {
        self.dim_mut(slot).resize_steps(steps)
    }

    pub fn target_for_axis(
        axis: SplitAxis,
        active_pane: PaneId,
        preferred_horizontal: Option<SplitSlot>,
        visible: &[SplitSlot],
    ) -> Option<SplitSlot> {
        match axis {
            SplitAxis::Horizontal => {
                if let Some(pref) = preferred_horizontal
                    && pref.axis() == SplitAxis::Horizontal
                    && visible.contains(&pref)
                {
                    return Some(pref);
                }
                if active_pane == PaneId::Inspector && visible.contains(&SplitSlot::Aside) {
                    return Some(SplitSlot::Aside);
                }
                if active_pane == PaneId::Sidebar && visible.contains(&SplitSlot::Sidebar) {
                    return Some(SplitSlot::Sidebar);
                }
                if visible.contains(&SplitSlot::Aside) {
                    Some(SplitSlot::Aside)
                } else if visible.contains(&SplitSlot::Sidebar) {
                    Some(SplitSlot::Sidebar)
                } else {
                    None
                }
            }
            SplitAxis::Vertical => {
                if visible.contains(&SplitSlot::Bottom) {
                    Some(SplitSlot::Bottom)
                } else {
                    None
                }
            }
        }
    }

    pub fn cycle_horizontal(
        current: Option<SplitSlot>,
        visible: &[SplitSlot],
    ) -> Option<SplitSlot> {
        let horiz: Vec<SplitSlot> = visible
            .iter()
            .copied()
            .filter(|s| s.axis() == SplitAxis::Horizontal)
            .collect();
        if horiz.is_empty() {
            return None;
        }
        match current.and_then(|c| horiz.iter().position(|s| *s == c)) {
            Some(idx) => Some(horiz[(idx + 1) % horiz.len()]),
            None => Some(horiz[0]),
        }
    }

    pub fn resize_axis(
        &mut self,
        axis: SplitAxis,
        steps: i32,
        active_pane: PaneId,
        preferred_horizontal: Option<SplitSlot>,
        visible: &[SplitSlot],
    ) -> Option<(SplitSlot, f32)> {
        let slot = Self::target_for_axis(axis, active_pane, preferred_horizontal, visible)?;
        let next = self.resize_slot(slot, steps);
        Some((slot, next))
    }

    pub fn reset_all(&mut self) {
        self.sidebar.reset();
        self.aside.reset();
        self.bottom.reset();
    }

    pub fn invariants_ok(&self) -> bool {
        self.sidebar.is_valid() && self.aside.is_valid() && self.bottom.is_valid()
    }
}

/// What the focus ring surrounds inside a table row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowPart {
    Check,
    #[default]
    Whole,
    Cell(&'static str),
}

impl RowPart {
    pub fn column(self) -> Option<&'static str> {
        match self {
            Self::Cell(column) => Some(column),
            Self::Check | Self::Whole => None,
        }
    }

    /// The ID of this part, given its row's.
    pub fn id_in(self, row: &str) -> String {
        match (self, row.split_once(":row:")) {
            (Self::Check, Some((table, key))) => format!("{table}:check:{key}"),
            (Self::Cell(column), Some((table, key))) => format!("{table}:cell:{key}:{column}"),
            _ => row.to_owned(),
        }
    }

    /// The part of a row with this ID.
    pub fn find(parts: &[Self], row: &str, id: &str) -> Option<Self> {
        let (_, key) = row.split_once(":row:")?;
        let mut parts = parts.iter().copied().filter(|_| id.contains(key));
        parts.find(|part| part.id_in(row) == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FocusSnapshot {
    pub target_id: String,
    pub pane: PaneId,
    pub region: String,
    pub want_x: Option<f32>,
    pub want_y: Option<f32>,
    pub part: RowPart,
    /// Keep row commands in this table if the saved target disappears.
    pub return_table: Option<&'static str>,
    /// The key of the focused row, or of the row around the focused control.
    pub row: Option<String>,
    /// Row keys around a focused row, in view order. If the row leaves while
    /// a layer is open, focus can still return beside it.
    pub rows: Vec<String>,
}

impl FocusSnapshot {
    pub fn new(target_id: impl Into<String>, pane: PaneId, region: impl Into<String>) -> Self {
        Self {
            target_id: target_id.into(),
            pane,
            region: region.into(),
            want_x: None,
            want_y: None,
            part: RowPart::Whole,
            return_table: None,
            row: None,
            rows: Vec::new(),
        }
    }
}

/// One frame on the shell-owned modal `LayerStack`.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerFrame<Id, Spec> {
    pub id: Id,
    pub spec: Spec,
    pub saved_focus: FocusSnapshot,
    pub overlay_focus: String,
}

/// Generic LIFO overlay stack guaranteeing unique layer IDs and lossless focus restoration.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerStack<Id, Spec> {
    frames: Vec<LayerFrame<Id, Spec>>,
}

impl<Id, Spec> Default for LayerStack<Id, Spec> {
    fn default() -> Self {
        Self { frames: Vec::new() }
    }
}

impl<Id: PartialEq, Spec> LayerStack<Id, Spec> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn frames(&self) -> &[LayerFrame<Id, Spec>] {
        &self.frames
    }

    pub fn top(&self) -> Option<&LayerFrame<Id, Spec>> {
        self.frames.last()
    }

    pub fn top_mut(&mut self) -> Option<&mut LayerFrame<Id, Spec>> {
        self.frames.last_mut()
    }

    pub fn contains(&self, id: &Id) -> bool {
        self.frames.iter().any(|f| f.id == *id)
    }

    /// Pushes a new layer if `id` is not already on the stack. Returns `false` on duplicate `id`.
    pub fn push(
        &mut self,
        id: Id,
        spec: Spec,
        saved_focus: FocusSnapshot,
        overlay_focus: impl Into<String>,
    ) -> bool {
        if self.contains(&id) {
            return false;
        }
        self.frames.push(LayerFrame {
            id,
            spec,
            saved_focus,
            overlay_focus: overlay_focus.into(),
        });
        true
    }

    /// Replaces the spec of an existing layer in place without disturbing its saved focus.
    pub fn replace(&mut self, id: &Id, spec: Spec) -> bool {
        if let Some(frame) = self.frames.iter_mut().find(|f| f.id == *id) {
            frame.spec = spec;
            true
        } else {
            false
        }
    }

    pub fn pop(&mut self) -> Option<LayerFrame<Id, Spec>> {
        self.frames.pop()
    }

    /// Where focus lands when each layer closes.
    pub fn returns_mut(&mut self) -> impl Iterator<Item = &mut FocusSnapshot> {
        self.frames.iter_mut().map(|frame| &mut frame.saved_focus)
    }

    /// Change where focus lands when the layer covering `id` closes.
    pub fn retarget_return(&mut self, id: &Id, from: &str, to: &str) {
        if let Some(pos) = self.frames.iter().position(|f| f.id == *id)
            && let Some(above) = self.frames.get_mut(pos + 1)
            && above.saved_focus.target_id == from
        {
            above.saved_focus.target_id = to.to_owned();
        }
    }

    pub fn remove(&mut self, id: &Id) -> Option<LayerFrame<Id, Spec>> {
        let pos = self.frames.iter().position(|f| f.id == *id)?;
        let removed = self.frames.remove(pos);
        if let Some(above) = self.frames.get_mut(pos) {
            above.saved_focus = removed.saved_focus.clone();
        }
        Some(removed)
    }

    pub fn clear(&mut self) -> Option<FocusSnapshot> {
        let first = self.frames.first().map(|f| f.saved_focus.clone());
        self.frames.clear();
        first
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionSet {
    marked: HashSet<String>,
}

impl SelectionSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.marked.is_empty()
    }

    pub fn len(&self) -> usize {
        self.marked.len()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.marked.contains(id)
    }

    pub fn clear(&mut self) {
        self.marked.clear();
    }

    pub fn set_member(&mut self, id: &str, selected: bool, valid_ids: &[String]) {
        if selected {
            if valid_ids.iter().any(|v| v == id) {
                self.marked.insert(id.to_owned());
            }
        } else {
            self.marked.remove(id);
        }
    }

    pub fn toggle(&mut self, id: &str, valid_ids: &[String]) -> bool {
        if self.marked.remove(id) {
            return false;
        }
        if valid_ids.iter().any(|v| v == id) {
            self.marked.insert(id.to_owned());
            true
        } else {
            false
        }
    }

    pub fn effective_range(visible_ids: &[String], anchor: usize, cursor: usize) -> Vec<String> {
        if visible_ids.is_empty() {
            return Vec::new();
        }
        let max_idx = visible_ids.len() - 1;
        let lo = anchor.min(cursor).min(max_idx);
        let hi = anchor.max(cursor).min(max_idx);
        visible_ids[lo..=hi].to_vec()
    }

    /// Whether [`Self::apply_range`] would unmark these rows, which it does
    /// only when every one of them is marked.
    pub fn unmarks_range(&self, range: &[String]) -> bool {
        !range.is_empty() && range.iter().all(|id| self.marked.contains(id))
    }

    /// Give every row of the range the same mark and leave the others alone.
    pub fn apply_range(&mut self, range: &[String]) {
        if self.unmarks_range(range) {
            for id in range {
                self.marked.remove(id);
            }
        } else {
            self.marked.extend(range.iter().cloned());
        }
    }

    /// Mark every row of the range, whichever were marked before.
    pub fn mark_range(&mut self, range: &[String]) {
        self.marked.extend(range.iter().cloned());
    }

    pub fn reconcile(&mut self, existing_ids: &[String]) {
        let valid: HashSet<&str> = existing_ids.iter().map(String::as_str).collect();
        self.marked.retain(|id| valid.contains(id.as_str()));
    }

    pub fn visible_marked(&self, visible_ids: &[String]) -> Vec<String> {
        visible_ids
            .iter()
            .filter(|id| self.marked.contains(id.as_str()))
            .cloned()
            .collect()
    }

    pub fn is_subset_of(&self, existing_ids: &[String]) -> bool {
        let valid: HashSet<&str> = existing_ids.iter().map(String::as_str).collect();
        self.marked.iter().all(|id| valid.contains(id.as_str()))
    }

    pub fn sorted_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = self.marked.iter().cloned().collect();
        out.sort();
        out
    }

    pub fn iter(&self) -> impl Iterator<Item = &String> {
        self.marked.iter()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn indicator(self) -> &'static str {
        match self {
            Self::Asc => "▲",
            Self::Desc => "▼",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableSort {
    pub column: String,
    pub dir: SortDir,
}

impl TableSort {
    pub fn cycle(current: Option<&Self>, column: &str) -> Option<Self> {
        match current {
            Some(s) if s.column == column && s.dir == SortDir::Asc => Some(Self {
                column: column.to_owned(),
                dir: SortDir::Desc,
            }),
            Some(s) if s.column == column && s.dir == SortDir::Desc => None,
            _ => Some(Self {
                column: column.to_owned(),
                dir: SortDir::Asc,
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAlign {
    Center,
    Top,
    Bottom,
}

pub fn is_rect_visible_in_clip(rect: Rect2D, clip: Rect2D) -> bool {
    if rect.w <= 0.0 || rect.h <= 0.0 || clip.w <= 0.0 || clip.h <= 0.0 {
        return false;
    }
    let inter_x = rect.right().min(clip.right()) - rect.x.max(clip.x);
    let inter_y = rect.bottom().min(clip.bottom()) - rect.y.max(clip.y);
    let min_x = (rect.w * 0.35).min(8.0);
    let min_y = (rect.h * 0.35).min(8.0);
    inter_x >= min_x && inter_y >= min_y
}

pub fn compute_reveal_offset_y(
    target_top: f32,
    target_bottom: f32,
    clip_top: f32,
    clip_bottom: f32,
    cur_offset_y: f32,
    max_offset_y: f32,
    padding: f32,
) -> Option<f32> {
    let max_off = max_offset_y.max(0.0);
    let pad = padding
        .max(0.0)
        .min(((clip_bottom - clip_top) * 0.25).max(0.0));
    // Aligning both edges of a target taller than its viewport would
    // alternate between them on every frame.
    let too_tall = target_bottom - target_top > clip_bottom - clip_top - 2.0 * pad;
    let delta = if too_tall || target_top < clip_top + pad {
        (clip_top + pad) - target_top
    } else if target_bottom > clip_bottom - pad {
        (clip_bottom - pad) - target_bottom
    } else {
        return None;
    };
    let next = (cur_offset_y + delta).clamp(-max_off, 0.0);
    if (next - cur_offset_y).abs() < 0.5 {
        None
    } else {
        Some(next)
    }
}

pub fn compute_align_offset_y(
    align: ScrollAlign,
    target_top: f32,
    target_h: f32,
    clip_top: f32,
    clip_h: f32,
    cur_offset_y: f32,
    max_offset_y: f32,
) -> f32 {
    let max_off = max_offset_y.max(0.0);
    let delta = match align {
        ScrollAlign::Center => (clip_top + clip_h * 0.5) - (target_top + target_h * 0.5),
        ScrollAlign::Top => (clip_top + 6.0) - target_top,
        ScrollAlign::Bottom => (clip_top + clip_h - 6.0) - (target_top + target_h),
    };
    (cur_offset_y + delta).clamp(-max_off, 0.0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExCompletion {
    pub command: String,
    pub description: String,
    pub matched_indices: Vec<usize>,
}

/// Built-in universal Ex commands available in every `sable` application.
pub const UNIVERSAL_EX_COMMANDS: &[(&str, &str)] = &[
    ("filter ", "Filter active table/list rows (empty resets)"),
    ("filter clear", "Clear active table/list filter"),
    ("clear", "Clear the search and filters"),
    ("theme", "Toggle between the dark and light theme"),
    ("dark", "Switch to the dark theme"),
    ("light", "Switch to the light theme"),
    ("sidebar", "Toggle left sidebar split"),
    ("aside", "Toggle right inspector split"),
    ("bottom", "Toggle bottom horizontal split"),
    ("maximize", "Maximize the main pane, or restore the others"),
    ("reset-splits", "Reset all H/V split proportions"),
    ("capture", "Resume capture mode on the current screen"),
    ("help", "Open keybinding help modal"),
];

/// Ranks universal + app-provided Ex command completions against `input` using `sable_match`.
pub fn complete_ex_commands(input: &str, app_commands: &[(String, String)]) -> Vec<ExCompletion> {
    let mut catalog: Vec<(String, String)> = UNIVERSAL_EX_COMMANDS
        .iter()
        .map(|(c, d)| ((*c).to_owned(), (*d).to_owned()))
        .collect();
    for (cmd, desc) in app_commands {
        if !catalog.iter().any(|(existing, _)| existing == cmd) {
            catalog.push((cmd.clone(), desc.clone()));
        }
    }

    let q = input.trim();
    if q.is_empty() {
        return catalog
            .into_iter()
            .take(10)
            .map(|(command, description)| ExCompletion {
                command,
                description,
                matched_indices: Vec::new(),
            })
            .collect();
    }

    let q_lower = q.to_lowercase();
    let mut scored: Vec<((u8, usize, usize), ExCompletion)> = Vec::new();
    for (idx, (command, description)) in catalog.into_iter().enumerate() {
        let Some(indices) = sable_match(&command, &q_lower) else {
            continue;
        };
        let cmd_lower = command.to_lowercase();
        let tier = if cmd_lower == q_lower {
            0
        } else if cmd_lower.starts_with(&q_lower) {
            1
        } else if cmd_lower.contains(&q_lower) {
            2
        } else {
            3
        };
        let span = indices
            .last()
            .zip(indices.first())
            .map_or(0, |(hi, lo)| hi - lo);
        scored.push((
            (tier, span, idx),
            ExCompletion {
                command,
                description,
                matched_indices: indices,
            },
        ));
    }
    scored.sort_by_key(|(rank, _)| *rank);
    scored.into_iter().take(8).map(|(_, c)| c).collect()
}
