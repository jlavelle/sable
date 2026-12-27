use std::collections::{BTreeMap, HashMap};

use proptest::prelude::*;
use sable::{
    core::{SharedAction, sable_match},
    framework::{
        CaptureError, CaptureKey, CaptureSpec, FrameError, KeymapError, LocalKeymap, ModalItem,
        PickerSpec, SableElement, ShellObservation, TableColumn, TableSpec, UiFrame, YankPayload,
        code_gutter_digits, code_gutter_width_px, format_bounded_digest, is_line_marked,
    },
    shell::{PaneId, SelectionSet, SortDir, SplitLayout},
};

#[derive(Clone, Debug)]
struct SampleRow {
    id: String,
    title: String,
    age_mins: u32,
}

impl ModalItem for SampleRow {
    type Key = String;

    fn item_key(&self) -> String {
        self.id.clone()
    }

    fn yank_item(&self) -> YankPayload {
        YankPayload::line(format!("{}\t{}", self.id, self.title))
    }

    fn search_haystack(&self) -> String {
        format!("{} {}", self.id, self.title).to_lowercase()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DemoMsg {
    Open(String),
    Rename(String, String),
    Pick(String),
    Dismiss,
    Toggle,
}

fn sample_rows() -> Vec<SampleRow> {
    vec![
        SampleRow {
            id: "ITEM-101".into(),
            title: "Alpha queue lease".into(),
            age_mins: 15,
        },
        SampleRow {
            id: "ITEM-102".into(),
            title: "Beta cache eviction".into(),
            age_mins: 90,
        },
        SampleRow {
            id: "ITEM-103".into(),
            title: "Gamma edge proxy".into(),
            age_mins: 45,
        },
    ]
}

fn demo_table_spec() -> TableSpec<SampleRow, DemoMsg> {
    TableSpec::new(
        "items",
        vec![
            TableColumn::new("id", "ID", |i: &SampleRow| i.id.clone())
                .sortable(|a, b| a.id.cmp(&b.id)),
            TableColumn::new("title", "Title", |i: &SampleRow| i.title.clone())
                .sortable(|a, b| a.title.cmp(&b.title))
                .editable(
                    |i| i.title.clone(),
                    |i, next| DemoMsg::Rename(i.id.clone(), next),
                ),
            TableColumn::new("age", "Age", |i: &SampleRow| format!("{}m", i.age_mins))
                .sortable(|a, b| a.age_mins.cmp(&b.age_mins)),
        ],
    )
}

fn synthetic_observation(status_msg: String, errors: Vec<String>) -> ShellObservation {
    let mut selection_counts = BTreeMap::new();
    selection_counts.insert("items".into(), 2);
    ShellObservation {
        viewport: [1440., 900.],
        display_scale: 1.,
        zoom_percent: 100,
        screen_id: "Items".into(),
        mode_kind: "UiNormal".into(),
        mode_badge: "NORMAL".into(),
        active_pane: PaneId::Main,
        focused_id: "items:row:ITEM-101".into(),
        editing_cell_row: None,
        focused_bounds: None,
        target_bounds: Default::default(),
        regions: Default::default(),
        gpui_shell_focused: true,
        bounds_missing_targets: Vec::new(),
        frame_errors: Vec::new(),
        overlay_stack: Vec::new(),
        visual_range: Vec::new(),
        range_unmarks: false,
        selection_counts,
        table_scroll_status: BTreeMap::new(),
        content_scroll: BTreeMap::new(),
        horizontal_scroll: BTreeMap::new(),
        non_yankable_actions: Vec::new(),
        splits: SplitLayout::default(),
        sidebar_visible: true,
        aside_visible: true,
        bottom_split_visible: false,
        theme: "nebula-dark".into(),
        local_commands: None,
        leader_menu: None,
        active_hints: HashMap::new(),
        active_hints_count: 0,
        visible_targets: Vec::new(),
        visible_target_count: 10,
        total_target_count: 22,
        subscriptions: Vec::new(),
        capture: None,
        capture_suspended: false,
        status_msg,
        invariants_ok: errors.is_empty(),
        invariant_errors: errors,
        app: serde_json::json!({}),
    }
}

proptest! {
    #[test]
    fn prop_bounded_digest_strictly_respects_budget(
        budget in 0usize..3000,
        status in "[a-zA-Z0-9 _:-]{0,200}",
        err_count in 0usize..6,
    ) {
        let errs: Vec<String> = (0..err_count)
            .map(|i| format!("[GHOST-TARGET] missing bounds for target-{i}"))
            .collect();
        let obs = synthetic_observation(status, errs);
        let digest = format_bounded_digest(&obs, budget);
        prop_assert!(
            digest.chars().count() <= budget,
            "digest len {} exceeded budget {budget}: {digest}",
            digest.chars().count()
        );
    }
}

#[test]
fn a_table_filter_requires_contiguous_text_even_if_search_accepts_an_abbreviation() {
    let rows = sample_rows();
    let spec = demo_table_spec();
    assert!(sable_match(&rows[0].search_haystack(), "aqe").is_some());
    assert!(spec.view_indices(&rows, "aqe", None).is_empty());
    assert_eq!(spec.view_indices(&rows, " QUEUE lease ", None), [0]);
    assert_eq!(spec.view_indices(&rows, "102   beta", None), [1]);
}

#[test]
fn table_spec_view_permutation_sort_and_selection_order() {
    let spec = demo_table_spec();
    let rows = sample_rows();
    let orig_ids: Vec<String> = rows.iter().map(ModalItem::item_key).collect();

    let desc_indices = spec.view_indices(&rows, "", Some(("age", SortDir::Desc)));
    assert_eq!(rows[desc_indices[0]].id, "ITEM-102");
    assert_eq!(rows[desc_indices[1]].id, "ITEM-103");
    assert_eq!(rows[desc_indices[2]].id, "ITEM-101");
    // Pure MVU: sorting never mutates app rows
    assert_eq!(
        rows.iter().map(ModalItem::item_key).collect::<Vec<_>>(),
        orig_ids
    );

    // Selection yank follows view order, not HashSet order
    let mut sel = SelectionSet::default();
    let valid: Vec<String> = desc_indices.iter().map(|&i| rows[i].item_key()).collect();
    sel.toggle(&rows[0].item_key(), &valid);
    sel.toggle(&rows[1].item_key(), &valid);
    let yanked = spec
        .yank_ordered_selection(&rows, &desc_indices, &sel)
        .expect("selected payload");
    let clip = yanked.as_clipboard_text();
    let lines: Vec<&str> = clip.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("ITEM-102"));
    assert!(lines[1].starts_with("ITEM-101"));
}

#[test]
fn ui_frame_error_paths() {
    let rows = sample_rows();
    let mut controls = Vec::new();
    let mut errors = Vec::new();
    let mut vim_fields = Vec::new();
    let mut tables = Vec::new();
    let mut content_scrolls = Vec::new();
    let mut row_order = HashMap::new();
    let mut yank_hooks = HashMap::new();

    let mut ui = UiFrame::headless(
        PaneId::Main,
        &mut controls,
        &mut errors,
        &mut vim_fields,
        &mut tables,
        &mut content_scrolls,
        &mut row_order,
        &mut yank_hooks,
    );
    let _ = ui.button(
        "btn:ok",
        "Deploy",
        YankPayload::inline("deploy"),
        DemoMsg::Toggle,
    );
    let _ = ui.button("btn:ok", "Dup", YankPayload::inline("dup"), DemoMsg::Toggle);
    let _ = ui.button(
        "btn:bad",
        "Empty",
        YankPayload::inline("   "),
        DemoMsg::Toggle,
    );
    let mut dup_rows = rows.clone();
    dup_rows.push(rows[0].clone());
    let _ = ui.collection("row", &dup_rows, |r| DemoMsg::Open(r.id.clone()));

    let options = [("", "Any"), ("  ", "None"), ("any", "Any")];
    let choose = |key: String| {
        assert_eq!(key, "any", "invalid options must not construct messages");
        DemoMsg::Toggle
    };
    let _ = ui.segmented("train", "Train", "any", &options, choose);
    let _ = ui.radio_group("line", "Line", "any", &options, choose);
    let _ = ui.dismiss_button("cancel", "Cancel");
    let _ = ui.live_log(
        "events",
        ["key", "key", "  "].map(|key| (key, SableElement::text("Message"))),
    );
    for key in ["key", "  "] {
        let failure = FrameError::InvalidLogKey {
            log: "events".into(),
            key: key.into(),
        };
        assert!(errors.contains(&failure));
        assert!(failure.to_string().contains("unique nonblank key"));
    }
    assert!(errors.contains(&FrameError::DismissOutsideModal("cancel".into())));
    for group in ["train", "line"] {
        for position in [1, 2] {
            let bad = FrameError::BlankOptionKey {
                group: group.into(),
                position,
            };
            assert!(errors.contains(&bad));
            let message = bad.to_string();
            assert!(message.starts_with("[FRAME-OPTION-KEY]"));
            assert!(message.contains(group) && message.contains("\"any\""));
        }
        assert!(
            controls
                .iter()
                .any(|c| c.id.as_str() == format!("{group}:any"))
        );
    }
    assert!(errors.contains(&FrameError::DuplicateControlId("btn:ok".into())));
    assert!(errors.contains(&FrameError::EmptyYankPayload("btn:bad".into())));
    assert!(errors.contains(&FrameError::DuplicateControlId(format!(
        "row:{}",
        rows[0].id
    ))));
    // Keep the valid button, three unique rows, two valid options and the scroll probe.
    assert!(controls.iter().any(|c| c.id.as_str() == "scroll:events"));
    assert_eq!(controls.len(), 7);
}

#[test]
fn unified_picker_and_local_keymap_error_paths() {
    let rows = sample_rows();
    let picker = PickerSpec::from_items(
        "Items",
        "Filter...",
        &rows,
        |r| DemoMsg::Pick(r.id.clone()),
        DemoMsg::Dismiss,
    );
    let hits = picker.filter("eviction");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0.on_pick, DemoMsg::Pick("ITEM-102".into()));

    let mut km: LocalKeymap<DemoMsg> = LocalKeymap::new();
    km.bind('a', "Approve", DemoMsg::Toggle).expect("allowed");
    let reserved = km.bind(':', "Reserved", DemoMsg::Toggle).unwrap_err();
    assert_eq!(reserved, KeymapError::ReservedUniversalKey(':'));
    assert!(reserved.to_string().contains("[KEYMAP-RESERVED]"));
    let dup = km.bind('a', "Dup", DemoMsg::Toggle).unwrap_err();
    assert_eq!(dup, KeymapError::DuplicateLocalKey('a'));
    let taken = km
        .bind('n', "Switch departure", DemoMsg::Toggle)
        .unwrap_err()
        .to_string();
    assert!(taken.contains("Narrow or widen the text"), "{taken}");
    assert!(dup.to_string().contains("[KEYMAP-DUP]"));
}

#[test]
fn capture_spec_rejects_reserved_and_duplicate_keys() {
    let mut spec: CaptureSpec<DemoMsg> = CaptureSpec::new("rate-1");
    spec.bind(CaptureKey::Char('a'), "Approve", DemoMsg::Toggle)
        .expect("printable key allowed");
    spec.bind(CaptureKey::Enter, "Commit", DemoMsg::Toggle)
        .expect("enter allowed");
    spec.bind(CaptureKey::Backspace, "Back", DemoMsg::Toggle)
        .expect("backspace allowed");

    assert_eq!(
        spec.bind(CaptureKey::Char('J'), "Scroll", DemoMsg::Toggle)
            .unwrap_err(),
        CaptureError::Reserved
    );
    assert_eq!(
        spec.bind(CaptureKey::Char('K'), "Scroll", DemoMsg::Toggle)
            .unwrap_err(),
        CaptureError::Reserved
    );
    assert_eq!(
        spec.bind(CaptureKey::Char('a'), "Dup", DemoMsg::Toggle)
            .unwrap_err(),
        CaptureError::Duplicate
    );
    assert_eq!(
        spec.bind(CaptureKey::Enter, "Dup Enter", DemoMsg::Toggle)
            .unwrap_err(),
        CaptureError::Duplicate
    );
}

#[test]
fn code_block_gutter_width_scales_with_largest_line_number() {
    assert_eq!(code_gutter_digits(1, 0), 2);
    assert_eq!(code_gutter_digits(1, 99), 2);
    assert_eq!(code_gutter_width_px(1, 99), 20.0);

    // Crossing 99 -> 100 widens the gutter to 3 digits.
    assert_eq!(code_gutter_digits(96, 5), 3);
    assert_eq!(code_gutter_width_px(96, 5), 27.5);

    // 4-digit excerpt starting at 995 with 10 lines reaches 1004.
    assert_eq!(code_gutter_digits(995, 10), 4);
    assert_eq!(code_gutter_width_px(995, 10), 35.0);
}

#[test]
fn code_block_line_marking_checks_inclusive_absolute_ranges() {
    let ranges = [100..=105, 120..=120];
    assert!(!is_line_marked(99, &ranges));
    assert!(is_line_marked(100, &ranges));
    assert!(is_line_marked(103, &ranges));
    assert!(is_line_marked(105, &ranges));
    assert!(!is_line_marked(106, &ranges));
    assert!(is_line_marked(120, &ranges));
    assert!(!is_line_marked(121, &ranges));
    assert!(!is_line_marked(100, &[]));
}

#[test]
fn shared_actions_bring_their_key_and_their_name() {
    let mut keys = LocalKeymap::new();
    keys.bind_shared(SharedAction::Wrap, 1).unwrap();
    keys.bind_shared_for(SharedAction::Save, "draft", 2)
        .unwrap();
    let bound: Vec<_> = keys
        .entries()
        .iter()
        .map(|b| (b.key, b.label.as_str()))
        .collect();
    assert_eq!(bound, [('w', "Wrap long lines"), ('s', "Save draft")]);
    let twice = keys.bind_shared(SharedAction::Save, 3).unwrap_err();
    assert_eq!(twice, KeymapError::DuplicateLocalKey('s'));
}
