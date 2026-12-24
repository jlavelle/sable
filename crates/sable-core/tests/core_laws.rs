use proptest::prelude::*;
use sable_core::{
    core::{
        DEFAULT_HINT_KEYS, Dir2D, EmbeddedVimSubmode, FieldCoupling, HintAction, HintSession,
        HintStepOutcome, ModalMode, PendingUiChord, Rect2D, assign_hints_2d, sable_match,
        spatial_neighbor, spatial_neighbor_in_pane, spatial_neighbor_with_want,
    },
    shell::{
        FocusSnapshot, LayerStack, PaneId, RowPart, ScrollAlign, SelectionSet, SplitAxis,
        SplitLayout, SplitSlot, complete_ex_commands, compute_align_offset_y,
        compute_reveal_offset_y, is_rect_visible_in_clip,
    },
    yank::YankPayload,
};

const VIEWPORT: Rect2D = Rect2D::new(0.0, 0.0, 1360.0, 860.0);

fn overlay_id_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("help"),
        Just("drawer:item"),
        Just("confirm:deploy"),
        Just("palette"),
    ]
}

proptest! {
    #[test]
    fn prop_hint_labels_prefix_free_and_bijective(count in 1usize..120) {
        let targets: Vec<(usize, Rect2D)> = (0..count)
            .map(|i| {
                let row = (i / 6) as f32;
                let col = (i % 6) as f32;
                (i, Rect2D::new(col * 210.0 + 16.0, row * 38.0 + 12.0, 84.0, 24.0))
            })
            .collect();

        let assigned = assign_hints_2d(&targets, VIEWPORT, DEFAULT_HINT_KEYS);
        prop_assert_eq!(assigned.len(), count);

        for (i, a) in assigned.iter().enumerate() {
            prop_assert!(!a.label.is_empty());
            if count <= 81 {
                prop_assert_eq!(a.label.chars().count(), 2, "expected uniform 2-char label for <=81 targets");
            }
            for (j, b) in assigned.iter().enumerate() {
                if i != j {
                    prop_assert!(
                        !b.label.starts_with(&a.label),
                        "label {:?} is a prefix of {:?}",
                        a.label,
                        b.label
                    );
                }
            }
        }
    }

    #[test]
    fn prop_upper_hints_invariant_when_lower_controls_change(
        upper_per_band in prop::collection::vec(1usize..=8, 1..=5),
        lower_count_a in 0usize..=18,
        lower_count_b in 0usize..=18,
    ) {
        let band_h = VIEWPORT.h / 9.0;
        let mut base_upper: Vec<(String, Rect2D)> = Vec::new();
        for (band_idx, &n_items) in upper_per_band.iter().enumerate() {
            let y = band_idx as f32 * band_h + 18.0;
            for col_idx in 0..n_items {
                let x = 24.0 + col_idx as f32 * 150.0;
                base_upper.push((format!("upper:{band_idx}:{col_idx}"), Rect2D::new(x, y, 90.0, 24.0)));
            }
        }
        if upper_per_band.len() < 5 {
            base_upper.push(("upper:warn-switch".into(), Rect2D::new(1180.0, 4.0 * band_h + 20.0, 140.0, 24.0)));
        }

        let mut layout_a = base_upper.clone();
        for i in 0..lower_count_a {
            let y = 4.0 * band_h + 52.0 + (i / 4) as f32 * 34.0;
            let col = i % 4;
            layout_a.push((
                format!("lower_a:{i}"),
                Rect2D::new(30.0 + col as f32 * 180.0, y, 120.0, 24.0),
            ));
        }

        let mut layout_b = base_upper.clone();
        for i in 0..lower_count_b {
            let y = 4.0 * band_h + 52.0 + (i / 3) as f32 * 36.0;
            let col = i % 3;
            layout_b.push((
                format!("lower_b:{i}"),
                Rect2D::new(40.0 + col as f32 * 220.0, y, 140.0, 24.0),
            ));
        }

        let hints_a = assign_hints_2d(&layout_a, VIEWPORT, DEFAULT_HINT_KEYS);
        let hints_b = assign_hints_2d(&layout_b, VIEWPORT, DEFAULT_HINT_KEYS);

        for (upper_id, _) in &base_upper {
            let la = &hints_a.iter().find(|h| &h.id == upper_id).unwrap().label;
            let lb = &hints_b.iter().find(|h| &h.id == upper_id).unwrap().label;
            prop_assert_eq!(la, lb, "upper control {} shifted label from {} to {} when lower controls changed", upper_id, la, lb);
        }
    }

    #[test]
    fn prop_hint_typing_resolves_every_target_and_backspace_undoes(
        count in 2usize..60,
        pick_seed in 0usize..1000,
    ) {
        let targets: Vec<(usize, Rect2D)> = (0..count)
            .map(|i| (i, Rect2D::new((i % 6) as f32 * 190.0 + 20.0, (i / 6) as f32 * 70.0 + 16.0, 70.0, 24.0)))
            .collect();

        let mut session = HintSession::new(&targets, VIEWPORT, DEFAULT_HINT_KEYS, HintAction::Yank);
        let chosen = session.items[pick_seed % count].clone();
        let chars: Vec<char> = chosen.label.chars().collect();

        prop_assert_eq!(session.step_char('z'), HintStepOutcome::InvalidKey);
        prop_assert!(session.prefix.is_empty());

        for &ch in &chars[..chars.len() - 1] {
            let out = session.step_char(ch);
            let is_narrowed = matches!(out, HintStepOutcome::Narrowed { remaining } if remaining >= 1);
            prop_assert!(is_narrowed, "expected Narrowed, got {out:?}");
            let saved = session.prefix.clone();
            prop_assert_eq!(session.step_char('z'), HintStepOutcome::InvalidKey);
            prop_assert_eq!(&session.prefix, &saved);
        }

        if chars.len() > 1 {
            let before_last = session.prefix.clone();
            session.backspace();
            let popped: String = before_last.chars().take(before_last.chars().count() - 1).collect();
            prop_assert_eq!(&session.prefix, &popped);
            let restore_ch = before_last.chars().last().unwrap();
            let _ = session.step_char(restore_ch);
        }

        let final_out = session.step_char(*chars.last().unwrap());
        prop_assert_eq!(
            final_out,
            HintStepOutcome::Resolved {
                id: chosen.id,
                action: HintAction::Yank,
            }
        );
    }

    #[test]
    fn prop_spatial_horizontal_always_prefers_same_y_level(
        origin_x in 20.0f32..400.0,
        origin_y in 20.0f32..600.0,
        same_row_dx in 200.0f32..1800.0,
        off_row_dy in 20.0f32..300.0,
        off_row_dx in 2.0f32..80.0,
    ) {
        let origin = Rect2D::new(origin_x, origin_y, 110.0, 24.0);
        let far_same_y = Rect2D::new(origin.right() + same_row_dx, origin_y, 100.0, 24.0);
        let close_below = Rect2D::new(origin.right() + off_row_dx, origin.bottom() + off_row_dy, 100.0, 24.0);
        let close_above = Rect2D::new(origin.right() + off_row_dx, (origin_y - 24.0 - off_row_dy).max(0.0), 100.0, 24.0);

        let mut candidates = vec![
            ("origin", origin),
            ("far_same_y", far_same_y),
            ("close_below", close_below),
        ];
        if origin_y > 40.0 + off_row_dy {
            candidates.push(("close_above", close_above));
        }

        let picked = spatial_neighbor_with_want(Some(&"origin"), origin, Dir2D::Right, None, &candidates);
        prop_assert_eq!(picked, Some("far_same_y"));
    }

    #[test]
    fn prop_spatial_vertical_always_prefers_same_x_level_and_preserves_curswant(
        col_idx in 0usize..3,
        wide_gap_y in 80.0f32..400.0,
    ) {
        let col_x = [40.0f32, 480.0, 920.0][col_idx];
        let top_card_btn = Rect2D::new(col_x, 180.0, 90.0, 24.0);
        let full_width_row = Rect2D::new(20.0, 180.0 + wide_gap_y, 1300.0, 32.0);
        let sibling_cards: Vec<(usize, Rect2D)> = vec![
            (0, Rect2D::new(40.0, 180.0, 90.0, 24.0)),
            (1, Rect2D::new(480.0, 180.0, 90.0, 24.0)),
            (2, Rect2D::new(920.0, 180.0, 90.0, 24.0)),
            (99, full_width_row),
        ];

        let want_x = Some(top_card_btn.center().0);
        let down = spatial_neighbor_with_want(Some(&col_idx), top_card_btn, Dir2D::Down, want_x, &sibling_cards);
        prop_assert_eq!(down, Some(99));

        let up = spatial_neighbor_with_want(Some(&99usize), full_width_row, Dir2D::Up, want_x, &sibling_cards);
        prop_assert_eq!(up, Some(col_idx));
    }

    #[test]
    fn prop_escape_converges_within_three_presses(
        mode_kind in 0usize..12,
        coupling_idx in 0usize..3,
        drilled in any::<bool>(),
        has_count in any::<bool>(),
    ) {
        let coupling = [FieldCoupling::TwoTier, FieldCoupling::Seamless, FieldCoupling::DirectInsert][coupling_idx];
        let sample_hints = HintSession::new(
            &[("btn:a".to_owned(), Rect2D::new(20.0, 20.0, 80.0, 24.0))],
            VIEWPORT,
            DEFAULT_HINT_KEYS,
            HintAction::Activate,
        );
        let start = match mode_kind {
            0 => ModalMode::UiNormal {
                count: has_count.then_some(3),
                pending: Some(PendingUiChord::Leader(vec!["w".into()])),
                drilled_in: drilled,
            },
            1 => ModalMode::UiNormal {
                count: has_count.then_some(2),
                pending: Some(PendingUiChord::LocalLeader(vec![])),
                drilled_in: drilled,
            },
            2 => ModalMode::UiNormal {
                count: None,
                pending: Some(PendingUiChord::HintVerb),
                drilled_in: false,
            },
            3 => ModalMode::UiNormal {
                count: None,
                pending: Some(PendingUiChord::ScrollOrFoldZ),
                drilled_in: false,
            },
            4 => ModalMode::UiVisual { anchor: 4 },
            5 => ModalMode::Hint(sample_hints),
            6 => ModalMode::Search { query: "api".into() },
            7 => ModalMode::Command { line: "filter fail".into(), selected: 0 },
            8 => ModalMode::VimEdit { submode: EmbeddedVimSubmode::Insert },
            9 => ModalMode::VimEdit { submode: EmbeddedVimSubmode::Visual },
            10 => ModalMode::VimEdit { submode: EmbeddedVimSubmode::NormalPending },
            _ => ModalMode::VimEdit { submode: EmbeddedVimSubmode::Normal },
        };

        let s1 = start.on_escape(coupling);
        let s2 = s1.on_escape(coupling);
        let s3 = s2.on_escape(coupling);
        prop_assert!(s2.is_quiescent() || s3.is_quiescent(), "did not converge: {start:?} -> {s1:?} -> {s2:?} -> {s3:?}");
        prop_assert_eq!(s3.on_escape(coupling), ModalMode::quiescent());
    }

    #[test]
    fn prop_layer_stack_push_pop_roundtrip_and_no_duplicates(
        ops in prop::collection::vec((any::<bool>(), overlay_id_strategy(), 0usize..20, proptest::option::of(prop::sample::select(vec!["gate", "train"]))), 1..40),
    ) {
        let mut stack: LayerStack<String, usize> = LayerStack::new();
        let mut expected_frames: Vec<(String, FocusSnapshot)> = Vec::new();

        for (is_push, id, target_n, column) in ops {
            let id_s = id.to_owned();
            if is_push {
                let mut snap = FocusSnapshot::new(format!("t:{target_n}"), PaneId::Main, "region:main");
                snap.part = column.map_or(RowPart::Whole, RowPart::Cell);
                let pushed = stack.push(id_s.clone(), target_n, snap.clone(), "ov:init");
                let already = expected_frames.iter().any(|(k, _)| *k == id_s);
                prop_assert_eq!(pushed, !already);
                if !already {
                    expected_frames.push((id_s, snap));
                }
            } else {
                let popped = stack.pop();
                let exp = expected_frames.pop();
                match (popped, exp) {
                    (Some(f), Some((ek, es))) => {
                        prop_assert_eq!(f.id, ek);
                        prop_assert_eq!(f.saved_focus, es);
                    }
                    (None, None) => {}
                    (a, b) => prop_assert!(false, "pop mismatch: {a:?} vs {b:?}"),
                }
            }
            let unique_count: std::collections::HashSet<&str> =
                stack.frames().iter().map(|f| f.id.as_str()).collect();
            prop_assert_eq!(unique_count.len(), stack.len());
            prop_assert_eq!(stack.len(), expected_frames.len());
            prop_assert_eq!(
                stack.top().map(|f| f.id.as_str()),
                expected_frames.last().map(|(k, _)| k.as_str())
            );
        }
    }

    #[test]
    fn prop_selection_set_subset_invariant_and_range_ops(
        initial_n in 0usize..15,
        ops in prop::collection::vec((0u8..4, 0usize..20, 0usize..20), 1..50),
    ) {
        let mut items: Vec<String> = (0..initial_n).map(|i| format!("row-{i}")).collect();
        let mut sel = SelectionSet::new();

        for (op, a, b) in ops {
            match op {
                0 => {
                    let target = format!("row-{a}");
                    sel.toggle(&target, &items);
                }
                1 => {
                    let range = SelectionSet::effective_range(&items, a, b);
                    sel.apply_range(&range);
                }
                2 => {
                    if !items.is_empty() {
                        let idx = a % items.len();
                        items.remove(idx);
                        sel.reconcile(&items);
                    }
                }
                _ => {
                    sel.clear();
                }
            }
            prop_assert!(sel.is_subset_of(&items), "selection {:?} escaped existing {:?}", sel.sorted_ids(), items);
        }
    }

    #[test]
    fn prop_a_range_marks_all_of_its_rows_or_unmarks_them_all(
        marked in prop::collection::vec(any::<bool>(), 1..15),
        a in 0usize..20,
        b in 0usize..20,
    ) {
        let items: Vec<String> = (0..marked.len()).map(|i| format!("row-{i}")).collect();
        let mut sel = SelectionSet::new();
        for (id, _) in items.iter().zip(&marked).filter(|(_, marked)| **marked) {
            sel.toggle(id, &items);
        }
        let start = sel.clone();
        let range = SelectionSet::effective_range(&items, a, b);
        let was_all_marked = range.iter().all(|id| start.contains(id));
        prop_assert_eq!(sel.unmarks_range(&range), was_all_marked);

        sel.apply_range(&range);
        prop_assert!(range.iter().all(|id| sel.contains(id) != was_all_marked));
        sel.apply_range(&range);
        prop_assert!(range.iter().all(|id| sel.contains(id) == was_all_marked));

        let outside = items.iter().filter(|id| !range.contains(id));
        prop_assert!(outside.clone().all(|id| sel.contains(id) == start.contains(id)));
    }

    #[test]
    fn prop_viewport_clip_and_scroll_math_clamped(
        clip_y in 80.0f32..200.0,
        clip_h in 180.0f32..500.0,
        target_y in -400.0f32..1200.0,
        target_h in 20.0f32..60.0,
        cur_off in -800.0f32..=0.0,
        max_off in 0.0f32..1000.0,
    ) {
        let clip = Rect2D::new(200.0, clip_y, 700.0, clip_h);
        let rect = Rect2D::new(210.0, target_y, 680.0, target_h);

        if target_y + target_h <= clip_y || target_y >= clip_y + clip_h {
            prop_assert!(!is_rect_visible_in_clip(rect, clip), "completely outside rect must be culled");
        }
        if target_y >= clip_y && target_y + target_h <= clip_y + clip_h {
            prop_assert!(is_rect_visible_in_clip(rect, clip), "fully contained rect must be visible");
        }

        if let Some(next_y) = compute_reveal_offset_y(
            target_y,
            target_y + target_h,
            clip_y,
            clip_y + clip_h,
            cur_off,
            max_off,
            12.0,
        ) {
            prop_assert!(next_y.is_finite());
            prop_assert!(next_y >= -max_off - 0.01 && next_y <= 0.01);
        }

        for align in [ScrollAlign::Center, ScrollAlign::Top, ScrollAlign::Bottom] {
            let aligned = compute_align_offset_y(align, target_y, target_h, clip_y, clip_h, cur_off, max_off);
            prop_assert!(aligned.is_finite());
            prop_assert!(aligned >= -max_off - 0.01 && aligned <= 0.01);
        }
    }

    #[test]
    fn prop_ex_command_completion_sound_and_ranked(
        query in prop::string::string_regex("[a-z ]{0,10}").unwrap(),
    ) {
        let app_cmds = vec![
            ("deploy".to_owned(), "Deploy selected items".to_owned()),
            ("triage".to_owned(), "Switch to triage screen".to_owned()),
        ];
        let results = complete_ex_commands(&query, &app_cmds);
        let q_trim = query.trim().to_lowercase();
        for comp in &results {
            let char_count = comp.command.chars().count();
            for &idx in &comp.matched_indices {
                prop_assert!(idx < char_count, "matched index {idx} out of bounds for {:?}", comp.command);
            }
            if !q_trim.is_empty() {
                prop_assert_eq!(comp.matched_indices.len(), q_trim.chars().count());
            }
        }
        if !q_trim.is_empty() && results.len() >= 2 {
            let first_prefix = results[0].command.to_lowercase().starts_with(&q_trim);
            let any_prefix = results.iter().any(|c| c.command.to_lowercase().starts_with(&q_trim));
            if any_prefix {
                prop_assert!(first_prefix, "prefix match should rank first for query {q_trim:?}: {results:?}");
            }
        }
    }
}

#[test]
fn layer_stack_remove_non_top_propagates_saved_focus_to_overlay_above() {
    let mut stack: LayerStack<&str, u8> = LayerStack::new();
    let base = FocusSnapshot::new("base:row:1", PaneId::Main, "region:main");
    let ov_a = FocusSnapshot::new("ov_a:btn", PaneId::Overlay, "region:overlay");
    assert!(stack.push("a", 1, base.clone(), "ov_a:btn"));
    assert!(stack.push("b", 2, ov_a, "ov_b:btn"));
    assert!(stack.remove(&"a").is_some());
    let popped_b = stack.pop().expect("b remains on stack");
    assert_eq!(popped_b.saved_focus, base);
}

#[test]
fn overflow_same_line_hints_stay_monotonic_left_to_right() {
    // Fill band 0 (9 toolbar buttons), then place 5 sort buttons at y=90 (also band 0 -> overflow to band 1)
    let mut targets: Vec<(String, Rect2D)> = (0..9)
        .map(|i| {
            (
                format!("bar:{i}"),
                Rect2D::new(16.0 + i as f32 * 145.0, 8.0, 120.0, 24.0),
            )
        })
        .collect();
    for i in 0..5 {
        targets.push((
            format!("sort:{i}"),
            Rect2D::new(720.0 + i as f32 * 64.0, 62.0, 56.0, 22.0),
        ));
    }
    let hints = assign_hints_2d(&targets, VIEWPORT, DEFAULT_HINT_KEYS);
    let keys: Vec<char> = DEFAULT_HINT_KEYS.chars().collect();
    let sort_labels: Vec<(usize, usize)> = (0..5)
        .map(|i| {
            let lbl = &hints
                .iter()
                .find(|h| h.id == format!("sort:{i}"))
                .unwrap()
                .label;
            let mut chs = lbl.chars();
            let r_ch = chs.next().unwrap();
            let c_ch = chs.next().unwrap();
            let r = keys.iter().position(|&c| c == r_ch).unwrap();
            let c = keys.iter().position(|&c| c == c_ch).unwrap();
            (r, c)
        })
        .collect();
    for pair in sort_labels.windows(2) {
        assert!(
            pair[0] < pair[1],
            "overflow sort buttons must stay strictly left-to-right: {sort_labels:?}"
        );
    }
}

#[test]
fn regression_toolbar_and_observability_grid_l_stays_on_row() {
    let obs_tab = Rect2D::new(340.0, 6.0, 150.0, 24.0);
    let f1_toggle = Rect2D::new(1120.0, 6.0, 125.0, 24.0);
    let pr_below = Rect2D::new(495.0, 88.0, 180.0, 24.0);
    let toolbar_scene = vec![
        ("obs_tab", obs_tab),
        ("pr_below", pr_below),
        ("f1_toggle", f1_toggle),
    ];
    assert_eq!(
        spatial_neighbor(Some(&"obs_tab"), obs_tab, Dir2D::Right, &toolbar_scene),
        Some("f1_toggle")
    );

    let grid_scene = vec![
        ("top_form", Rect2D::new(180.0, 6.0, 150.0, 24.0)),
        ("top_help", Rect2D::new(2510.0, 6.0, 28.0, 24.0)),
        ("gw_insp", Rect2D::new(24.0, 185.0, 64.0, 24.0)),
        ("gw_rest", Rect2D::new(96.0, 185.0, 80.0, 24.0)),
        ("wk_insp", Rect2D::new(880.0, 185.0, 64.0, 24.0)),
        ("wk_rest", Rect2D::new(952.0, 185.0, 80.0, 24.0)),
        ("db_insp", Rect2D::new(1736.0, 185.0, 64.0, 24.0)),
        ("db_rest", Rect2D::new(1808.0, 185.0, 80.0, 24.0)),
        ("warn_sw", Rect2D::new(2350.0, 430.0, 160.0, 24.0)),
    ];

    let expected_chain = [
        "gw_insp", "gw_rest", "wk_insp", "wk_rest", "db_insp", "db_rest",
    ];
    for pair in expected_chain.windows(2) {
        let from = pair[0];
        let to = pair[1];
        let rect = grid_scene.iter().find(|(id, _)| *id == from).unwrap().1;
        assert_eq!(
            spatial_neighbor(Some(&from), rect, Dir2D::Right, &grid_scene),
            Some(to),
            "expected l from {from} to focus {to}"
        );
    }
    let rightmost_rect = grid_scene
        .iter()
        .find(|(id, _)| *id == "db_rest")
        .unwrap()
        .1;
    assert_eq!(
        spatial_neighbor(Some(&"db_rest"), rightmost_rect, Dir2D::Right, &grid_scene),
        None,
        "l at rightmost card button must not jump up to toolbar or down to lower switch"
    );
}

proptest! {
    #[test]
    fn prop_split_layout_clamped_axis_orthogonal_and_reset_idempotent(
        ops in prop::collection::vec((0u8..4, -6i32..=6i32), 1..40),
    ) {
        let mut layout = SplitLayout::default();
        let all_visible = [SplitSlot::Sidebar, SplitSlot::Aside, SplitSlot::Bottom];
        prop_assert!(layout.invariants_ok());

        for (op, steps) in ops {
            match op {
                0 => {
                    let before_v = layout.size(SplitSlot::Bottom);
                    let res = layout.resize_axis(
                        SplitAxis::Horizontal,
                        steps,
                        PaneId::Sidebar,
                        Some(SplitSlot::Sidebar),
                        &all_visible,
                    );
                    prop_assert!(res.is_some());
                    prop_assert_eq!(layout.size(SplitSlot::Bottom), before_v, "horizontal resize must not affect vertical split");
                }
                1 => {
                    let before_v = layout.size(SplitSlot::Bottom);
                    let res = layout.resize_axis(
                        SplitAxis::Horizontal,
                        steps,
                        PaneId::Inspector,
                        Some(SplitSlot::Aside),
                        &all_visible,
                    );
                    prop_assert!(res.is_some());
                    prop_assert_eq!(layout.size(SplitSlot::Bottom), before_v, "aside resize must not affect vertical split");
                }
                2 => {
                    let before_sb = layout.size(SplitSlot::Sidebar);
                    let before_as = layout.size(SplitSlot::Aside);
                    let res = layout.resize_axis(
                        SplitAxis::Vertical,
                        steps,
                        PaneId::Bottom,
                        None,
                        &all_visible,
                    );
                    prop_assert!(res.is_some());
                    prop_assert_eq!(layout.size(SplitSlot::Sidebar), before_sb, "vertical resize must not affect sidebar");
                    prop_assert_eq!(layout.size(SplitSlot::Aside), before_as, "vertical resize must not affect aside");
                }
                _ => {
                    layout.reset_all();
                    let snap = layout.clone();
                    layout.reset_all();
                    prop_assert_eq!(layout.clone(), snap, "reset_all must be idempotent");
                }
            }
            prop_assert!(layout.invariants_ok(), "split layout violated bounds: {layout:?}");
        }
    }

    #[test]
    fn prop_spatial_in_pane_never_skips_narrower_row_or_jumps_diagonally(
        wide_w in 500.0f32..1100.0,
        pill_x in 20.0f32..180.0,
    ) {
        // Wide input on row 0, narrow pill on row 1, wide footer on row 2
        let input = Rect2D::new(20.0, 20.0, wide_w, 28.0);
        let pill_a = Rect2D::new(pill_x, 60.0, 70.0, 24.0);
        let pill_b = Rect2D::new(pill_x + 78.0, 60.0, 70.0, 24.0);
        let footer = Rect2D::new(20.0, 100.0, wide_w, 28.0);
        let pane = vec![
            ("input", input),
            ("pill_a", pill_a),
            ("pill_b", pill_b),
            ("footer", footer),
        ];

        // Vertical Down from wide input MUST land on the narrower pill row, never skip to footer
        let down = spatial_neighbor_in_pane(Some(&"input"), input, Dir2D::Down, None, &pane);
        prop_assert!(down == Some("pill_a") || down == Some("pill_b"), "got {down:?}");

        // Horizontal Right from rightmost pill MUST stop at row edge (never jump diagonally down to footer)
        let right = spatial_neighbor_in_pane(Some(&"pill_b"), pill_b, Dir2D::Right, None, &pane);
        prop_assert_eq!(right, None);
    }

    #[test]
    fn prop_yank_compose_lines_flattens_newlines_and_preserves_order(
        rows in prop::collection::vec("[a-zA-Z0-9 _:\n\r]{1,24}", 1..16),
    ) {
        let payloads: Vec<YankPayload> = rows
            .iter()
            .enumerate()
            .map(|(idx, s)| YankPayload::line(format!("#{idx}:{s}")))
            .collect();
        let composed = YankPayload::compose_lines(&payloads);
        let clip = composed.as_clipboard_text();
        let lines: Vec<&str> = clip.lines().collect();
        prop_assert_eq!(lines.len(), rows.len());
        for (idx, line) in lines.iter().enumerate() {
            prop_assert!(line.starts_with(&format!("#{idx}:")), "order broken at {idx}: {line:?}");
        }
        prop_assert!(sable_match(&clip, "#0:").is_some());
    }
}

#[test]
fn a_query_with_numbers_must_match_contiguously() {
    for (hay, query) in [
        ("#185 Eli 08:49", "#189"),
        ("#185 Eli 08:49", "184"),
        ("07:27 Bern 11", "07:21"),
        ("Cancel #185 in 6s", "186"),
    ] {
        assert_eq!(sable_match(hay, query), None);
    }
    assert_eq!(
        sable_match("Zürich 07:27", "07:27"),
        Some(vec![8, 9, 10, 11, 12])
    );
    assert_eq!(sable_match("Basel SBB", "bsl"), Some(vec![0, 2, 4]));
    for (text, query) in [
        ("Über Olten", "ü"),
        ("Neue Übersicht", "nü"),
        ("Zürich", "ZÜ"),
    ] {
        assert!(sable_match(text, query).is_some(), "{query}");
    }
}

#[test]
fn a_name_on_screen_wins_over_letters_scattered_across_a_row() {
    use sable_core::core::SearchMatch::{self, *};
    let rows = [
        "07:18 basel sbb ic 108 on time",
        "07:27 bern wankdorf ir 15 on time",
        "report type bags",
    ];
    assert_eq!(SearchMatch::for_targets(rows, "Bern"), Contains);
    assert_eq!(
        rows.map(|r| Contains.accepts(r, "Bern")),
        [false, true, false]
    );
    assert_eq!(SearchMatch::for_targets(rows, "bsl"), Fuzzy);
    assert_eq!(rows.map(|r| Fuzzy.accepts(r, "bsl")), [true, false, false]);
    for absent in ["rosa", "botm", "#189", ""] {
        assert!(!rows.iter().any(|r| Fuzzy.accepts(r, absent)), "{absent}");
    }
    assert!(Contains.accepts("Zürich", "ZÜR"));
}

#[test]
fn a_fuzzy_guess_starts_each_word_it_uses() {
    for (text, query, hit) in [
        ("Resize splits", "rs", Some(vec![0, 2])),
        ("Resize splits", "rsp", Some(vec![0, 7, 8])),
        ("Simulate reorder and claim", "src", Some(vec![0, 9, 21])),
        ("Approve selected PRs", "res", None),
        ("Switch to previous screen", "res", None),
        ("Reply to Maya", "re ma", Some(vec![0, 1, 5, 9, 10])),
    ] {
        assert_eq!(sable_match(text, query), hit, "{text} / {query}");
    }
    let long = "ab ".repeat(200);
    assert_eq!(sable_match(&long, &"b".repeat(60)), None);
}

#[test]
fn revealing_a_target_taller_than_its_viewport_settles_at_its_top() {
    for clip in [0., 10., 30.] {
        let mut offset = -40.;
        for frame in 0..4 {
            let top = 100. + offset;
            match compute_reveal_offset_y(top, top + 50., 0., clip, offset, 200., 6.) {
                Some(next) => {
                    assert_eq!(frame, 0, "{clip}");
                    offset = next;
                }
                None => assert!(frame > 0),
            }
        }
        assert!((100. + offset) >= 0. && (100. + offset) <= 6.);
    }
}
