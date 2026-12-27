use std::collections::{HashMap, HashSet};

/// One binding registered in the universal leader or local-leader tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingSpec {
    pub id: String,
    pub label: String,
    pub leader: Option<String>,
}

impl BindingSpec {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            leader: None,
        }
    }

    pub fn leader(mut self, chord: impl Into<String>) -> Self {
        self.leader = Some(chord.into());
        self
    }
}

/// One row displayed in a WhichKey popup for the current leader prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhichKeyEntry {
    pub key: String,
    pub label: String,
    pub group: bool,
}

/// Computes the WhichKey entries immediately under `prefix` from `bindings` and `groups`.
pub fn leader_entries(
    bindings: &[BindingSpec],
    prefix: &[&str],
    groups: &HashMap<String, String>,
) -> Vec<WhichKeyEntry> {
    let mut entries: Vec<WhichKeyEntry> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for b in bindings {
        let Some(chord) = &b.leader else {
            continue;
        };
        let parts: Vec<&str> = chord.split_whitespace().collect();
        if parts.len() <= prefix.len() || &parts[..prefix.len()] != prefix {
            continue;
        }
        let next_tok = parts[prefix.len()];
        if !seen_keys.insert(next_tok.to_owned()) {
            continue;
        }
        if parts.len() == prefix.len() + 1 {
            entries.push(WhichKeyEntry {
                key: next_tok.to_owned(),
                label: b.label.clone(),
                group: false,
            });
        } else {
            let group_path = if prefix.is_empty() {
                next_tok.to_owned()
            } else {
                format!("{} {next_tok}", prefix.join(" "))
            };
            let label = groups
                .get(&group_path)
                .cloned()
                .unwrap_or_else(|| format!("+{next_tok}"));
            entries.push(WhichKeyEntry {
                key: next_tok.to_owned(),
                label,
                group: true,
            });
        }
    }
    entries
}

use serde::Serialize;

use crate::shell::SplitSlot;
use vim_engine_rs::jump::jump_labels;

pub const DEFAULT_HINT_KEYS: &str = "asdfghjkl";
pub const LEVEL_OVERLAP_TOLERANCE_PX: f32 = 4.0;
pub const HORIZONTAL_FALLBACK_MAX_Y_GAP_PX: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FieldCoupling {
    Seamless,
    TwoTier,
    DirectInsert,
}

impl FieldCoupling {
    pub fn cycle(self) -> Self {
        match self {
            Self::Seamless => Self::TwoTier,
            Self::TwoTier => Self::DirectInsert,
            Self::DirectInsert => Self::Seamless,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Seamless => "Seamless (j/k Boundary Spill)",
            Self::TwoTier => "Two-Tier (UI -> Vim -> Insert)",
            Self::DirectInsert => "Direct-Insert (1-Esc Exit)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Seamless => "Seamless",
            Self::TwoTier => "TwoTier",
            Self::DirectInsert => "DirectInsert",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum NavTopology {
    Spatial2D,
    Structural,
    DrillDown,
}

impl NavTopology {
    pub fn cycle(self) -> Self {
        match self {
            Self::Spatial2D => Self::Structural,
            Self::Structural => Self::DrillDown,
            Self::DrillDown => Self::Spatial2D,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Spatial2D => "Spatial 2D (Same-Level + curswant)",
            Self::Structural => "Structural (Pane + Container)",
            Self::DrillDown => "Drill-Down (Region RET / Esc)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Spatial2D => "Spatial2D",
            Self::Structural => "Structural",
            Self::DrillDown => "DrillDown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum HintSemantics {
    MultiVerb,
    TridactylSmart,
    FocusFirst,
}

impl HintSemantics {
    pub fn cycle(self) -> Self {
        match self {
            Self::MultiVerb => Self::TridactylSmart,
            Self::TridactylSmart => Self::FocusFirst,
            Self::FocusFirst => Self::MultiVerb,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MultiVerb => "Multi-Verb (f=Act, F=Focus, ;y/;x/;d/;i/;f)",
            Self::TridactylSmart => "Tridactyl (f=Act, F=Focus)",
            Self::FocusFirst => "Focus-First (f=Focus, F=Act)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::MultiVerb => "MultiVerb(;)",
            Self::TridactylSmart => "f:Act/F:Focus",
            Self::FocusFirst => "f:Focus/F:Act",
        }
    }

    pub fn primary_action(self, uppercase_trigger: bool) -> HintAction {
        match (self, uppercase_trigger) {
            (Self::FocusFirst, false) => HintAction::Focus,
            (Self::FocusFirst, true) => HintAction::Activate,
            (_, false) => HintAction::Activate,
            (_, true) => HintAction::Focus,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum HintAction {
    Activate,
    Focus,
    Yank,
    ToggleMark,
    Delete,
    Inspect,
    RapidActivate,
}

impl HintAction {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Activate => "HINT·ACT",
            Self::Focus => "HINT·FOCUS",
            Self::Yank => "HINT·YANK",
            Self::ToggleMark => "HINT·MARK",
            Self::Delete => "HINT·DROP",
            Self::Inspect => "HINT·INSPECT",
            Self::RapidActivate => "HINT·RAPID",
        }
    }

    pub fn is_persistent(self) -> bool {
        matches!(self, Self::RapidActivate)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UxConfig {
    pub field_coupling: FieldCoupling,
    pub nav_topology: NavTopology,
    pub hint_semantics: HintSemantics,
}

impl Default for UxConfig {
    fn default() -> Self {
        Self {
            field_coupling: FieldCoupling::Seamless,
            nav_topology: NavTopology::Spatial2D,
            hint_semantics: HintSemantics::MultiVerb,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Rect2D {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect2D {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// Shared visible area. Edge contact alone has no usable pixels.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = self.right().min(other.right()) - x;
        let h = self.bottom().min(other.bottom()) - y;
        (w > 0. && h > 0.).then(|| Self::new(x, y, w, h))
    }

    pub fn badge_anchor(self) -> (f32, f32) {
        (
            self.x + self.w.min(48.0) * 0.5,
            self.y + self.h.min(28.0) * 0.5,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir2D {
    Left,
    Down,
    Up,
    Right,
}

impl Dir2D {
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
        }
    }
}

fn interval_gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a0 - b1).max(b0 - a1).max(0.0)
}

pub fn spatial_neighbor<Id: Clone + PartialEq>(
    origin_id: Option<&Id>,
    origin: Rect2D,
    dir: Dir2D,
    candidates: &[(Id, Rect2D)],
) -> Option<Id> {
    spatial_neighbor_with_want(origin_id, origin, dir, None, candidates)
}

/// Lexicographic 2D neighbor lookup:
/// Tier 0 strictly prefers candidates on the same orthogonal level (`y_gap <= 4px` for `h`/`l`,
/// `x_gap <= 4px` for `j`/`k`), ranked by primary distance along `dir` and `want_ortho` (`curswant`).
/// Tier 1 fallback applies only when no same-level candidate exists in `dir`.
pub fn spatial_neighbor_with_want<Id: Clone + PartialEq>(
    origin_id: Option<&Id>,
    origin: Rect2D,
    dir: Dir2D,
    want_ortho: Option<f32>,
    candidates: &[(Id, Rect2D)],
) -> Option<Id> {
    let (ox, oy) = origin.center();
    let ref_x = want_ortho
        .unwrap_or(origin.x + origin.w.min(48.0) * 0.5)
        .clamp(origin.x, origin.right());
    let ref_y = want_ortho.unwrap_or(oy).clamp(origin.y, origin.bottom());
    let eps = 0.5_f32;

    // For vertical motion, find the nearest same-X row band first so j/k NEVER jumps over
    // an entire row of narrower controls (such as radio/segmented pills) to hit a wider control below.
    let min_vertical_tier0_y: Option<f32> = if !dir.is_horizontal() {
        candidates
            .iter()
            .filter_map(|(id, rect)| {
                if origin_id.is_some_and(|oid| oid == id) || rect.w <= 0.0 || rect.h <= 0.0 {
                    return None;
                }
                let x_gap = interval_gap(origin.x, origin.right(), rect.x, rect.right());
                if x_gap > LEVEL_OVERLAP_TOLERANCE_PX {
                    return None;
                }
                let (_, cy) = rect.center();
                let advances = if dir == Dir2D::Down {
                    cy > oy + eps
                } else {
                    cy < oy - eps
                };
                if !advances {
                    return None;
                }
                Some(if dir == Dir2D::Down {
                    (rect.y - origin.bottom()).max(0.0)
                } else {
                    (origin.y - rect.bottom()).max(0.0)
                })
            })
            .reduce(f32::min)
    } else {
        None
    };

    let mut best: Option<((u8, f32), Id)> = None;

    for (id, rect) in candidates {
        if origin_id.is_some_and(|oid| oid == id) {
            continue;
        }
        if rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let (cx, cy) = rect.center();

        let key: Option<(u8, f32)> = match dir {
            Dir2D::Right | Dir2D::Left => {
                let y_gap = interval_gap(origin.y, origin.bottom(), rect.y, rect.bottom());
                let same_y = y_gap <= LEVEL_OVERLAP_TOLERANCE_PX;
                let advances = if dir == Dir2D::Right {
                    if same_y {
                        cx > ox + eps
                    } else {
                        rect.x >= origin.right() - LEVEL_OVERLAP_TOLERANCE_PX && cx > ox + eps
                    }
                } else if same_y {
                    cx < ox - eps
                } else {
                    rect.right() <= origin.x + LEVEL_OVERLAP_TOLERANCE_PX && cx < ox - eps
                };
                if !advances {
                    None
                } else {
                    let primary_x = if dir == Dir2D::Right {
                        (rect.x - origin.right()).max(0.0)
                    } else {
                        (origin.x - rect.right()).max(0.0)
                    };
                    let center_dx = (cx - ox).abs();
                    let want_dy = interval_gap(ref_y, ref_y, rect.y, rect.bottom())
                        + (cy - ref_y).abs() * 0.05;
                    if same_y {
                        Some((0, primary_x + center_dx * 0.02 + want_dy * 0.5))
                    } else if y_gap <= HORIZONTAL_FALLBACK_MAX_Y_GAP_PX {
                        Some((1, y_gap * 4.0 + primary_x + want_dy * 0.5))
                    } else {
                        None
                    }
                }
            }
            Dir2D::Down | Dir2D::Up => {
                let x_gap = interval_gap(origin.x, origin.right(), rect.x, rect.right());
                let same_x = x_gap <= LEVEL_OVERLAP_TOLERANCE_PX;
                let advances = if dir == Dir2D::Down {
                    if same_x {
                        cy > oy + eps
                    } else {
                        rect.y >= origin.bottom() - LEVEL_OVERLAP_TOLERANCE_PX && cy > oy + eps
                    }
                } else if same_x {
                    cy < oy - eps
                } else {
                    rect.bottom() <= origin.y + LEVEL_OVERLAP_TOLERANCE_PX && cy < oy - eps
                };
                if !advances {
                    None
                } else {
                    let primary_y = if dir == Dir2D::Down {
                        (rect.y - origin.bottom()).max(0.0)
                    } else {
                        (origin.y - rect.bottom()).max(0.0)
                    };
                    let center_dy = (cy - oy).abs();
                    let want_dx = interval_gap(ref_x, ref_x, rect.x, rect.right())
                        + (cx - ref_x).abs() * 0.02;
                    if same_x {
                        let on_nearest_row =
                            min_vertical_tier0_y.is_none_or(|min_y| primary_y <= min_y + 12.0);
                        if on_nearest_row {
                            Some((0, want_dx + primary_y * 0.1 + center_dy * 0.02))
                        } else {
                            Some((1, primary_y + center_dy * 0.02 + want_dx * 0.35))
                        }
                    } else {
                        Some((2, primary_y * 2.5 + x_gap + want_dx * 0.2))
                    }
                }
            }
        };

        if let Some(rank) = key
            && best.as_ref().is_none_or(|(best_rank, _)| rank < *best_rank)
        {
            best = Some((rank, id.clone()));
        }
    }

    best.map(|(_, id)| id)
}

/// Same-pane 2D neighbor lookup: for vertical `j`/`k` within a single pane, ALWAYS steps to the
/// immediately adjacent visual row (`primary_y <= min_y + 12px`) even if that row is narrower than
/// the origin (e.g., radio/segmented pills beneath a wide text field, or a shorter pill row above a
/// wide footer), and selects the target on that row closest to `want_ortho` (`curswant`).
/// For horizontal `h`/`l`, strictly filters to same-row controls (`y_gap <= 4px`) so `h`/`l` never jumps diagonally.
pub fn spatial_neighbor_in_pane<Id: Clone + PartialEq>(
    origin_id: Option<&Id>,
    origin: Rect2D,
    dir: Dir2D,
    want_ortho: Option<f32>,
    pane_candidates: &[(Id, Rect2D)],
) -> Option<Id> {
    if dir.is_horizontal() {
        // Inside a single pane, h/l ONLY moves along the SAME visual row (y_gap <= 4px).
        // Never jump diagonally to another row (e.g., from a dialog's choice strip into Confirm).
        let (ox, oy) = origin.center();
        let ref_y = want_ortho.unwrap_or(oy).clamp(origin.y, origin.bottom());
        let eps = 0.5_f32;
        return pane_candidates
            .iter()
            .filter(|(id, rect)| {
                if origin_id.is_some_and(|oid| oid == id) || rect.w <= 0.0 || rect.h <= 0.0 {
                    return false;
                }
                let y_gap = interval_gap(origin.y, origin.bottom(), rect.y, rect.bottom());
                if y_gap > LEVEL_OVERLAP_TOLERANCE_PX {
                    return false;
                }
                let (cx, _) = rect.center();
                if dir == Dir2D::Right {
                    cx > ox + eps
                } else {
                    cx < ox - eps
                }
            })
            .min_by(|(_, ra), (_, rb)| {
                let (cxa, cya) = ra.center();
                let (cxb, cyb) = rb.center();
                let pxa = if dir == Dir2D::Right {
                    (ra.x - origin.right()).max(0.0)
                } else {
                    (origin.x - ra.right()).max(0.0)
                };
                let pxb = if dir == Dir2D::Right {
                    (rb.x - origin.right()).max(0.0)
                } else {
                    (origin.x - rb.right()).max(0.0)
                };
                let dya =
                    interval_gap(ref_y, ref_y, ra.y, ra.bottom()) + (cya - ref_y).abs() * 0.05;
                let dyb =
                    interval_gap(ref_y, ref_y, rb.y, rb.bottom()) + (cyb - ref_y).abs() * 0.05;
                let sa = pxa + (cxa - ox).abs() * 0.02 + dya * 0.5;
                let sb = pxb + (cxb - ox).abs() * 0.02 + dyb * 0.5;
                sa.total_cmp(&sb)
            })
            .map(|(id, _)| id.clone());
    }
    let (_, oy) = origin.center();
    let ref_x = want_ortho
        .unwrap_or(origin.x + origin.w.min(48.0) * 0.5)
        .clamp(origin.x, origin.right());
    let eps = 0.5_f32;

    let mut advancing: Vec<(&Id, Rect2D, f32)> = Vec::new();
    for (id, rect) in pane_candidates {
        if origin_id.is_some_and(|oid| oid == id) || rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let (_, cy) = rect.center();
        let ok = if dir == Dir2D::Down {
            rect.y >= origin.bottom() - LEVEL_OVERLAP_TOLERANCE_PX && cy > oy + eps
        } else {
            rect.bottom() <= origin.y + LEVEL_OVERLAP_TOLERANCE_PX && cy < oy - eps
        };
        if !ok {
            continue;
        }
        let primary_y = if dir == Dir2D::Down {
            (rect.y - origin.bottom()).max(0.0)
        } else {
            (origin.y - rect.bottom()).max(0.0)
        };
        advancing.push((id, *rect, primary_y));
    }

    let min_y = advancing.iter().map(|(_, _, py)| *py).reduce(f32::min)?;

    // Nearest visual row band (within 12px of min_y), ranked by horizontal distance to curswant ref_x
    advancing
        .into_iter()
        .filter(|(_, _, py)| *py <= min_y + 12.0)
        .min_by(|(_, ra, pya), (_, rb, pyb)| {
            let (cxa, cya) = ra.center();
            let (cxb, cyb) = rb.center();
            let dxa = interval_gap(ref_x, ref_x, ra.x, ra.right()) + (cxa - ref_x).abs() * 0.02;
            let dxb = interval_gap(ref_x, ref_x, rb.x, rb.right()) + (cxb - ref_x).abs() * 0.02;
            let sa = dxa + *pya * 0.1 + (cya - oy).abs() * 0.02;
            let sb = dxb + *pyb * 0.1 + (cyb - oy).abs() * 0.02;
            sa.total_cmp(&sb)
        })
        .map(|(id, _, _)| id.clone())
}

#[derive(Clone, Debug, PartialEq)]
pub struct HintAssignment<Id> {
    pub id: Id,
    pub label: String,
    pub rect: Rect2D,
}

/// Optimal order-preserving assignment of `m <= k` sorted horizontal ideals into `0..k`.
fn match_columns_order_preserving(ideals: &[usize], k: usize) -> Vec<usize> {
    let m = ideals.len();
    if m == 0 {
        return Vec::new();
    }
    let inf = u32::MAX / 4;
    let mut dp = vec![vec![inf; k + 1]; m + 1];
    let mut take = vec![vec![false; k + 1]; m + 1];
    dp[0].fill(0);
    for i in 1..=m {
        for j in i..=k {
            let skip_cost = dp[i][j - 1];
            let use_cost = dp[i - 1][j - 1].saturating_add(ideals[i - 1].abs_diff(j - 1) as u32);
            if use_cost <= skip_cost {
                dp[i][j] = use_cost;
                take[i][j] = true;
            } else {
                dp[i][j] = skip_cost;
            }
        }
    }
    let mut chosen = vec![0usize; m];
    let mut i = m;
    let mut j = k;
    while i > 0 && j > 0 {
        if take[i][j] {
            chosen[i - 1] = j - 1;
            i -= 1;
            j -= 1;
        } else {
            j -= 1;
        }
    }
    chosen
}

/// Assigns 2D spatially-anchored uniform 2-char labels `(row_band_key, col_slot_key)`
/// so adding/removing controls in lower or disjoint screen bands does not shift labels above.
/// Assigns 2D spatially-anchored uniform 2-char labels `(row_band_key, col_slot_key)`
/// in strict top-down causal `sub_y` line order:
/// - Same-line controls keep left-to-right home-row key order via order-preserving matching.
/// - Any mutation strictly below line `sub_y` cannot alter any label at or above `sub_y`.
pub fn assign_hints_2d<Id: Clone>(
    targets: &[(Id, Rect2D)],
    viewport: Rect2D,
    alphabet: &str,
) -> Vec<HintAssignment<Id>> {
    let mut seen = HashSet::new();
    let keys: Vec<char> = alphabet.chars().filter(|&c| seen.insert(c)).collect();
    let k = keys.len();
    let visible: Vec<(Id, Rect2D)> = targets
        .iter()
        .filter(|(_, r)| r.w > 0.0 && r.h > 0.0)
        .cloned()
        .collect();

    if visible.is_empty() || k < 2 {
        return Vec::new();
    }

    let vw = viewport.w.max(320.0);
    let vh = viewport.h.max(240.0);

    if visible.len() > k * k {
        let mut sorted = visible;
        sorted.sort_by(|(_, a), (_, b)| {
            let (ax, ay) = a.badge_anchor();
            let (bx, by) = b.badge_anchor();
            let ba = (ay / 12.0).round() as i32;
            let bb = (by / 12.0).round() as i32;
            ba.cmp(&bb)
                .then_with(|| ax.partial_cmp(&bx).unwrap_or(std::cmp::Ordering::Equal))
        });
        let fallback = jump_labels(sorted.len(), alphabet);
        return sorted
            .into_iter()
            .zip(fallback)
            .map(|((id, rect), label)| HintAssignment { id, label, rect })
            .collect();
    }

    struct Meta {
        orig_idx: usize,
        sub_y: i32,
        ax: f32,
        r_band: usize,
        c_ideal: usize,
    }

    let mut metas: Vec<Meta> = visible
        .iter()
        .enumerate()
        .map(|(orig_idx, (_, rect))| {
            let (ax, ay) = rect.badge_anchor();
            let sub_y = (ay / 12.0).round() as i32;
            let r_band = (((ay - viewport.y).max(0.0) / vh) * k as f32)
                .floor()
                .clamp(0.0, (k - 1) as f32) as usize;
            let c_ideal = (((ax - viewport.x).max(0.0) / vw) * k as f32)
                .floor()
                .clamp(0.0, (k - 1) as f32) as usize;
            Meta {
                orig_idx,
                sub_y,
                ax,
                r_band,
                c_ideal,
            }
        })
        .collect();

    metas.sort_by(|a, b| {
        a.sub_y
            .cmp(&b.sub_y)
            .then_with(|| a.ax.partial_cmp(&b.ax).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut used = vec![vec![false; k]; k];
    let mut assigned_cell: Vec<Option<(usize, usize)>> = vec![None; visible.len()];

    let mut line_start = 0usize;
    while line_start < metas.len() {
        let line_y = metas[line_start].sub_y;
        let mut line_end = line_start + 1;
        while line_end < metas.len() && metas[line_end].sub_y == line_y {
            line_end += 1;
        }
        let line = &metas[line_start..line_end];
        let r_band = line[0].r_band;

        let free_cols: Vec<usize> = (0..k).filter(|&c| !used[r_band][c]).collect();
        let direct_n = line.len().min(free_cols.len());

        if direct_n > 0 {
            let mapped_ideals: Vec<usize> = line[..direct_n]
                .iter()
                .map(|m| {
                    free_cols
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, fc)| fc.abs_diff(m.c_ideal))
                        .map_or(0, |(pos, _)| pos)
                })
                .collect();
            let picked_positions = match_columns_order_preserving(&mapped_ideals, free_cols.len());
            for (m, pos) in line[..direct_n].iter().zip(picked_positions) {
                let col = free_cols[pos];
                used[r_band][col] = true;
                assigned_cell[m.orig_idx] = Some((r_band, col));
            }
        }

        let mut remaining_overflow = &line[direct_n..];
        while !remaining_overflow.is_empty() {
            // Pick the best row band (preferring downward rows >= r_band, nearest first) with free slots
            let best_row = (0..k)
                .filter(|&r| used[r].iter().any(|&taken| !taken))
                .min_by_key(|&r| (usize::from(r < r_band), r.abs_diff(r_band), r));
            let Some(target_r) = best_row else {
                break;
            };
            let row_free: Vec<usize> = (0..k).filter(|&c| !used[target_r][c]).collect();
            let batch_n = remaining_overflow.len().min(row_free.len());
            let batch = &remaining_overflow[..batch_n];
            let mapped_ideals: Vec<usize> = batch
                .iter()
                .map(|m| {
                    row_free
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, fc)| fc.abs_diff(m.c_ideal))
                        .map_or(0, |(pos, _)| pos)
                })
                .collect();
            let picked_positions = match_columns_order_preserving(&mapped_ideals, row_free.len());
            for (m, pos) in batch.iter().zip(picked_positions) {
                let col = row_free[pos];
                used[target_r][col] = true;
                assigned_cell[m.orig_idx] = Some((target_r, col));
            }
            remaining_overflow = &remaining_overflow[batch_n..];
        }

        line_start = line_end;
    }

    visible
        .into_iter()
        .enumerate()
        .filter_map(|(idx, (id, rect))| {
            let (r, c) = assigned_cell[idx]?;
            let mut label = String::with_capacity(4);
            label.push(keys[r]);
            label.push(keys[c]);
            Some(HintAssignment { id, label, rect })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HintStepOutcome<Id> {
    Narrowed { remaining: usize },
    InvalidKey,
    Resolved { id: Id, action: HintAction },
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HintSession<Id> {
    pub items: Vec<HintAssignment<Id>>,
    pub prefix: String,
    pub action: HintAction,
}

impl<Id: Clone> HintSession<Id> {
    pub fn new(
        targets: &[(Id, Rect2D)],
        viewport: Rect2D,
        alphabet: &str,
        action: HintAction,
    ) -> Self {
        Self {
            items: assign_hints_2d(targets, viewport, alphabet),
            prefix: String::new(),
            action,
        }
    }

    pub fn matching(&self) -> Vec<&HintAssignment<Id>> {
        self.items
            .iter()
            .filter(|item| item.label.starts_with(&self.prefix))
            .collect()
    }

    pub fn step_char(&mut self, ch: char) -> HintStepOutcome<Id> {
        let mut candidate = self.prefix.clone();
        candidate.push(ch);

        if let Some(exact) = self.items.iter().find(|item| item.label == candidate) {
            let id = exact.id.clone();
            if self.action.is_persistent() {
                self.prefix.clear();
            } else {
                self.prefix = candidate;
            }
            return HintStepOutcome::Resolved {
                id,
                action: self.action,
            };
        }

        let remaining = self
            .items
            .iter()
            .filter(|item| item.label.starts_with(&candidate))
            .count();

        if remaining == 0 {
            HintStepOutcome::InvalidKey
        } else {
            self.prefix = candidate;
            HintStepOutcome::Narrowed { remaining }
        }
    }

    pub fn backspace(&mut self) -> HintStepOutcome<Id> {
        self.prefix.pop();
        HintStepOutcome::Narrowed {
            remaining: self.matching().len(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingUiChord {
    GotoG,
    ScrollOrFoldZ,
    Yank,
    Delete,
    Retype,
    BracketPrev,
    BracketNext,
    HintVerb,
    Leader(Vec<String>),
    LocalLeader(Vec<String>),
}

impl PendingUiChord {
    pub fn display(&self) -> String {
        match self {
            Self::GotoG => "g".into(),
            Self::ScrollOrFoldZ => "z".into(),
            Self::Yank => "y".into(),
            Self::Delete => "d".into(),
            Self::Retype => "c".into(),
            Self::BracketPrev => "[".into(),
            Self::BracketNext => "]".into(),
            Self::HintVerb => ";".into(),
            Self::Leader(keys) if keys.is_empty() => "SPC".into(),
            Self::Leader(keys) => format!("SPC {}", keys.join(" ")),
            Self::LocalLeader(keys) if keys.is_empty() => ",".into(),
            Self::LocalLeader(keys) => format!(", {}", keys.join(" ")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum EmbeddedVimSubmode {
    Normal,
    NormalPending,
    Visual,
    Insert,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModalMode {
    UiNormal {
        count: Option<usize>,
        pending: Option<PendingUiChord>,
        drilled_in: bool,
    },
    UiVisual {
        anchor: usize,
    },
    Hint(HintSession<String>),
    Search {
        query: String,
    },
    Command {
        line: String,
        selected: usize,
    },
    Resize {
        horizontal_slot: Option<SplitSlot>,
    },
    VimEdit {
        submode: EmbeddedVimSubmode,
    },
    Capture,
}

impl Default for ModalMode {
    fn default() -> Self {
        Self::quiescent()
    }
}

impl ModalMode {
    pub const fn quiescent() -> Self {
        Self::UiNormal {
            count: None,
            pending: None,
            drilled_in: false,
        }
    }

    pub const fn is_quiescent(&self) -> bool {
        matches!(
            self,
            Self::UiNormal {
                count: None,
                pending: None,
                drilled_in: false,
            }
        )
    }

    /// The user has begun a command on what has the focus now, or on a label
    /// or match that is shown.
    pub const fn in_command(&self) -> bool {
        self.awaits_key() || matches!(self, Self::UiVisual { .. } | Self::Search { .. })
    }

    /// A key such as `,`, a count or `d` waits for the next one, or `:` for a
    /// command.
    pub const fn awaits_key(&self) -> bool {
        matches!(
            self,
            Self::Hint(_)
                | Self::Command { .. }
                | Self::UiNormal { count: Some(_), .. }
                | Self::UiNormal {
                    pending: Some(_),
                    ..
                }
        )
    }

    pub fn hint_session(&self) -> Option<&HintSession<String>> {
        match self {
            Self::Hint(s) => Some(s),
            _ => None,
        }
    }

    pub fn hint_session_mut(&mut self) -> Option<&mut HintSession<String>> {
        match self {
            Self::Hint(s) => Some(s),
            _ => None,
        }
    }

    pub fn badge_text(&self) -> &'static str {
        match self {
            Self::UiNormal {
                drilled_in: true, ..
            } => "NORMAL·IN",
            Self::UiNormal { .. } => "NORMAL",
            Self::UiVisual { .. } => "VISUAL",
            Self::Hint(session) => session.action.badge_label(),
            Self::Search { .. } => "SEARCH /",
            Self::Command { .. } => "COMMAND :",
            Self::Resize { .. } => "RESIZE",
            Self::VimEdit {
                submode: EmbeddedVimSubmode::Insert,
            } => "INSERT",
            Self::VimEdit {
                submode: EmbeddedVimSubmode::Visual,
            } => "VIM·VISUAL",
            Self::VimEdit {
                submode: EmbeddedVimSubmode::NormalPending,
            } => "VIM·PENDING",
            Self::VimEdit {
                submode: EmbeddedVimSubmode::Normal,
            } => "VIM·NORMAL",
            Self::Capture => "CAPTURE",
        }
    }

    pub fn on_escape(&self, coupling: FieldCoupling) -> Self {
        match self {
            Self::UiNormal {
                count,
                pending,
                drilled_in,
            } => {
                if count.is_some() || pending.is_some() {
                    Self::UiNormal {
                        count: None,
                        pending: None,
                        drilled_in: *drilled_in,
                    }
                } else {
                    Self::quiescent()
                }
            }
            Self::UiVisual { .. }
            | Self::Hint(_)
            | Self::Search { .. }
            | Self::Command { .. }
            | Self::Resize { .. }
            | Self::Capture => Self::quiescent(),
            Self::VimEdit { submode } => match (coupling, submode) {
                (FieldCoupling::DirectInsert, EmbeddedVimSubmode::Insert) => Self::quiescent(),
                (
                    _,
                    EmbeddedVimSubmode::Insert
                    | EmbeddedVimSubmode::Visual
                    | EmbeddedVimSubmode::NormalPending,
                ) => Self::VimEdit {
                    submode: EmbeddedVimSubmode::Normal,
                },
                (_, EmbeddedVimSubmode::Normal) => Self::quiescent(),
            },
        }
    }
}

pub fn hint_verb_entries() -> Vec<WhichKeyEntry> {
    vec![
        WhichKeyEntry {
            key: "y".into(),
            label: "yank target (keep focus)".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "x".into(),
            label: "mark / toggle (keep focus)".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "d".into(),
            label: "delete / archive (keep focus)".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "i".into(),
            label: "inspect in drawer".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "r".into(),
            label: "rapid multi-hint chain (Esc done)".into(),
            group: false,
        },
    ]
}

/// Typed exhaustive shell commands: single source of truth for SPC WhichKey,
/// Command Palette, Help (`?`), and `ModalShell::run_shell_command` (zero `_ => {}` catch-all!).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShellCmd {
    Palette,
    TabLast,
    WinLeft,
    WinDown,
    WinUp,
    WinRight,
    WinCycle,
    WinMaximize,
    WinResizeMode,
    WinEqualize,
    WinToggleBottom,
    WinToggleAside,
    WinToggleSidebar,
    View1,
    View2,
    View3,
    ViewNext,
    ViewPrev,
    SearchOpen,
    SearchClear,
    ToggleTheme,
    ZoomIn,
    ZoomOut,
    ZoomNormal,
    UxField,
    UxNav,
    UxHint,
    ResumeCapture,
    HelpKeys,
}

impl ShellCmd {
    pub const ALL: &'static [Self] = &[
        Self::Palette,
        Self::TabLast,
        Self::WinLeft,
        Self::WinDown,
        Self::WinUp,
        Self::WinRight,
        Self::WinCycle,
        Self::WinMaximize,
        Self::WinResizeMode,
        Self::WinEqualize,
        Self::WinToggleBottom,
        Self::WinToggleAside,
        Self::WinToggleSidebar,
        Self::View1,
        Self::View2,
        Self::View3,
        Self::ViewNext,
        Self::ViewPrev,
        Self::SearchOpen,
        Self::SearchClear,
        Self::ToggleTheme,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomNormal,
        Self::UxField,
        Self::UxNav,
        Self::UxHint,
        Self::ResumeCapture,
        Self::HelpKeys,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Palette => "palette",
            Self::TabLast => "tab-last",
            Self::WinLeft => "win-left",
            Self::WinDown => "win-down",
            Self::WinUp => "win-up",
            Self::WinRight => "win-right",
            Self::WinCycle => "win-cycle",
            Self::WinMaximize => "win-maximize",
            Self::WinResizeMode => "win-resize-mode",
            Self::WinEqualize => "win-equalize",
            Self::WinToggleBottom => "win-toggle-bottom",
            Self::WinToggleAside => "win-toggle-aside",
            Self::WinToggleSidebar => "win-toggle-sidebar",
            Self::View1 => "view-1",
            Self::View2 => "view-2",
            Self::View3 => "view-3",
            Self::ViewNext => "view-next",
            Self::ViewPrev => "view-prev",
            Self::SearchOpen => "search-open",
            Self::SearchClear => "search-clear",
            Self::ToggleTheme => "toggle-theme",
            Self::ZoomIn => "zoom-in",
            Self::ZoomOut => "zoom-out",
            Self::ZoomNormal => "zoom-normal",
            Self::UxField => "ux-field",
            Self::UxNav => "ux-nav",
            Self::UxHint => "ux-hint",
            Self::ResumeCapture => "capture-resume",
            Self::HelpKeys => "help-keys",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|c| c.id() == id)
    }

    /// Commands that change or leave the page. A dialog covering the page
    /// keeps them out of reach.
    pub const fn acts_on_page(self) -> bool {
        !matches!(
            self,
            Self::Palette
                | Self::SearchOpen
                | Self::ToggleTheme
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomNormal
                | Self::UxField
                | Self::UxNav
                | Self::UxHint
                | Self::HelpKeys
        )
    }

    pub const fn changes_screen(self) -> bool {
        matches!(
            self,
            Self::TabLast
                | Self::View1
                | Self::View2
                | Self::View3
                | Self::ViewNext
                | Self::ViewPrev
        )
    }

    pub const fn is_ux_toggle(self) -> bool {
        matches!(self, Self::UxField | Self::UxNav | Self::UxHint)
    }

    /// The keys after Space. The zoom has a key of its own, because it also
    /// works while typing.
    pub const fn leader(self) -> Option<&'static str> {
        Some(match self {
            Self::Palette => "space",
            Self::TabLast => "tab",
            Self::WinLeft => "w h",
            Self::WinDown => "w j",
            Self::WinUp => "w k",
            Self::WinRight => "w l",
            Self::WinCycle => "w w",
            Self::WinMaximize => "w m",
            Self::WinResizeMode => "w r",
            Self::WinEqualize => "w =",
            Self::WinToggleBottom => "w s",
            Self::WinToggleAside => "w v",
            Self::WinToggleSidebar => "w b",
            Self::View1 => "v 1",
            Self::View2 => "v 2",
            Self::View3 => "v 3",
            Self::ViewNext => "v n",
            Self::ViewPrev => "v p",
            Self::SearchOpen => "s /",
            Self::SearchClear => "s c",
            Self::ToggleTheme => "t t",
            Self::ZoomIn | Self::ZoomOut | Self::ZoomNormal => return None,
            Self::UxField => "t 1",
            Self::UxNav => "t 2",
            Self::UxHint => "t 3",
            Self::ResumeCapture => "c",
            Self::HelpKeys => "h k",
        })
    }

    /// The keys as they are written on screen, such as `SPC w m`.
    pub fn keys(self) -> String {
        match self {
            Self::ZoomIn => "Ctrl++".into(),
            Self::ZoomOut => "Ctrl+-".into(),
            Self::ZoomNormal => "Ctrl+0".into(),
            _ => format!("SPC {}", self.leader().unwrap_or_default()),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Palette => "Command palette",
            Self::TabLast => "Switch to previous screen",
            Self::WinLeft => "Focus pane left",
            Self::WinDown => "Focus pane down",
            Self::WinUp => "Focus pane up",
            Self::WinRight => "Focus pane right",
            Self::WinCycle => "Cycle next pane",
            Self::WinMaximize => "Maximize pane",
            Self::WinResizeMode => "Resize splits (</>, h/j/k/l, Tab, =, Esc)",
            Self::WinEqualize => "Equalize H & V splits",
            Self::WinToggleBottom => "Toggle bottom split",
            Self::WinToggleAside => "Toggle inspector split",
            Self::WinToggleSidebar => "Toggle sidebar split",
            Self::View1 => "Switch to Screen 1",
            Self::View2 => "Switch to Screen 2",
            Self::View3 => "Switch to Screen 3",
            Self::ViewNext => "Next screen",
            Self::ViewPrev => "Previous screen",
            Self::SearchOpen => "Search active pane",
            Self::SearchClear => "Clear search & filters",
            Self::ToggleTheme => "Toggle dark/light theme",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
            Self::ZoomNormal => "Zoom to 100%",
            Self::UxField => "Cycle Axis 1: Field-Mode",
            Self::UxNav => "Cycle Axis 2: 2D Navigation",
            Self::UxHint => "Cycle Axis 3: Hint f/F/;",
            Self::ResumeCapture => "Resume capture mode",
            Self::HelpKeys => "Open keybinding help (?)",
        }
    }
}

/// An action that more than one screen offers. It has one name and one key
/// in the `,` menu of every screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SharedAction {
    Wrap,
    Narrow,
    Save,
    Review,
}

impl SharedAction {
    pub const ALL: &'static [Self] = &[Self::Wrap, Self::Narrow, Self::Save, Self::Review];

    pub const fn key(self) -> char {
        match self {
            Self::Wrap => 'w',
            Self::Narrow => 'n',
            Self::Save => 's',
            Self::Review => 'r',
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Wrap => "Wrap long lines",
            Self::Narrow => "Narrow or widen the text",
            Self::Save => "Save",
            Self::Review => "Review",
        }
    }

    /// Its key belongs to it even on a screen that does not offer it.
    pub const fn is_reserved(self) -> bool {
        matches!(self, Self::Wrap | Self::Narrow)
    }

    pub fn reserving(key: char) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.is_reserved() && action.key() == key)
    }
}

pub fn universal_leader_groups() -> HashMap<String, String> {
    HashMap::from([
        ("w".into(), "window/split".into()),
        ("v".into(), "screen".into()),
        ("s".into(), "search".into()),
        ("t".into(), "toggle".into()),
        ("h".into(), "help".into()),
    ])
}

pub fn z_chord_entries() -> Vec<WhichKeyEntry> {
    vec![
        WhichKeyEntry {
            key: "z".into(),
            label: "center focused row in viewport".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "t".into(),
            label: "scroll focused row to top".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "b".into(),
            label: "scroll focused row to bottom".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "a".into(),
            label: "toggle focused tree fold".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "o".into(),
            label: "open focused tree fold".into(),
            group: false,
        },
        WhichKeyEntry {
            key: "c".into(),
            label: "close focused tree fold".into(),
            group: false,
        },
    ]
}

pub fn universal_leader_bindings() -> Vec<BindingSpec> {
    ShellCmd::ALL
        .iter()
        .filter_map(|cmd| Some(BindingSpec::new(cmd.id(), cmd.label()).leader(cmd.leader()?)))
        .collect()
}

/// The keys after Space that belong to Sable, with their labels. An app
/// cannot bind them, whether or not the current screen offers them.
pub fn reserved_leader_keys() -> Vec<(String, String)> {
    let commands = ShellCmd::ALL
        .iter()
        .filter_map(|cmd| Some((cmd.leader()?.to_owned(), cmd.label().to_owned())));
    let screens = (1..=9).map(|n| (n.to_string(), format!("Switch to Screen {n}")));
    commands
        .chain(screens)
        .chain([("m".into(), "Commands of this screen".into())])
        .collect()
}

/// How `/` matches the targets on screen. Text the user can read wins over
/// a guess, so fuzzy matches count only when no target contains the query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMatch {
    #[default]
    Contains,
    Fuzzy,
}

impl SearchMatch {
    pub fn for_targets<'a>(targets: impl IntoIterator<Item = &'a str>, query: &str) -> Self {
        if targets
            .into_iter()
            .any(|text| Self::Contains.accepts(text, query))
        {
            Self::Contains
        } else {
            Self::Fuzzy
        }
    }

    /// A fuzzy word must match inside one word. Letters collected across a
    /// row would offer a target that never mentions the query.
    pub fn accepts(self, text: &str, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return false;
        }
        match self {
            Self::Contains => text.to_lowercase().contains(&query.to_lowercase()),
            Self::Fuzzy => query.split_whitespace().all(|part| {
                text.split_whitespace()
                    .any(|word| sable_match(word, part).is_some())
            }),
        }
    }
}

/// Case-insensitive unified matcher returning matched byte indices in
/// `haystack`. Used for Ex-command completion and pickers. A contiguous
/// match comes first. Otherwise letters can be skipped inside a word, but
/// each word that contributes must do so from its first letter. `bsl` finds
/// Basel and `rs` finds Resize splits, while `res` cannot reach Approve
/// selected. Queries with digits require a contiguous match so a record
/// number cannot span unrelated values.
pub fn sable_match(haystack: &str, query: &str) -> Option<Vec<usize>> {
    let q = query;
    if q.is_empty() {
        return Some(Vec::new());
    }
    let hay_lower: Vec<(usize, char)> =
        haystack.char_indices().map(|(i, c)| (i, fold(c))).collect();
    let q_chars: Vec<char> = q.chars().map(fold).collect();

    // Prefer contiguous substring match first so highlights & ranking stay crisp
    if q_chars.len() <= hay_lower.len() {
        for start in 0..=(hay_lower.len() - q_chars.len()) {
            if (0..q_chars.len()).all(|k| hay_lower[start + k].1 == q_chars[k]) {
                return Some((0..q_chars.len()).map(|k| hay_lower[start + k].0).collect());
            }
        }
    }

    if q_chars.iter().any(|c| c.is_numeric()) {
        return None;
    }
    let mut hits = Vec::with_capacity(q_chars.len());
    abbreviates(
        &hay_lower,
        &q_chars,
        0,
        false,
        &mut hits,
        &mut HashSet::new(),
    )
    .then(|| {
        hits.reverse();
        hits
    })
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn abbreviates(
    text: &[(usize, char)],
    letters: &[char],
    at: usize,
    in_word: bool,
    hits: &mut Vec<usize>,
    failed: &mut HashSet<(usize, usize, bool)>,
) -> bool {
    let Some(&letter) = letters.first() else {
        return true;
    };
    let Some(&(byte, ch)) = text.get(at) else {
        return false;
    };
    let starts = ch.is_alphanumeric() && (at == 0 || !text[at - 1].1.is_alphanumeric());
    let in_word = in_word && ch.is_alphanumeric() && !starts;
    let state = (at, letters.len(), in_word);
    if failed.contains(&state) {
        return false;
    }
    if ch == letter
        && (starts || in_word || ch.is_whitespace())
        && abbreviates(text, &letters[1..], at + 1, true, hits, failed)
    {
        hits.push(byte);
        return true;
    }
    let found = abbreviates(text, letters, at + 1, in_word, hits, failed);
    if !found {
        failed.insert(state);
    }
    found
}
