use SableElement as El;
use sable::prelude::*;
use sable::testkit::ShellTestHarness;

#[derive(Default)]
struct Audit {
    older: bool,
    expanded: bool,
    arrivals: usize,
    replacement: bool,
    duplicate: bool,
}

#[derive(Clone, Copy)]
enum Msg {
    First,
    Inspect,
    Earlier,
    Trim,
    Details,
    Arrivals(usize),
    Replace,
    Latest,
}

impl ModalApp for Audit {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "audit",
            slug: "audit",
            title: "Audit",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("jump")
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::First => ctx.reveal_region("events:1", ScrollAlign::Top),
            Msg::Inspect => ctx.reveal_region("events:7", ScrollAlign::Top),
            Msg::Earlier => self.older = true,
            Msg::Trim => self.older = false,
            Msg::Details => self.expanded = true,
            Msg::Arrivals(count) => self.arrivals = count,
            Msg::Replace => self.replacement = true,
            Msg::Latest => ctx.scroll_to_end("events"),
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let start = usize::from(!self.older);
        let end = 29 + self.arrivals;
        let events = ui.live_log(
            "events",
            (start..end).map(|n| {
                let key = if n == 7 && self.replacement { 70 } else { n };
                let mut parts = vec![];
                if !self.duplicate {
                    parts.push(El::text(format!("Event {n}")));
                }
                parts.push(El::typeset(TextRole::Body, "Backup completed"));
                if n == 2 && self.expanded {
                    parts.push(El::text("Copy verified. ".repeat(42)));
                }
                (key, El::spaced_stack(1., parts))
            }),
        );
        let stats = ui.live_log(
            "stats",
            (start..end).map(|n| (n, El::text(format!("Sample {n}")))),
        );
        let state = |log: &LiveLog| {
            El::text(format!(
                "{} pending, following {}",
                log.unseen, log.following
            ))
        };
        let first = ui.region("progress", state(&events));
        let second = ui.region("stats-status", state(&stats));
        let jump = ui.action_button("jump", "Inspect", None, Msg::Inspect);
        El::padded_fill(El::fill_stack(vec![
            events.body,
            first,
            stats.body,
            second,
            El::row(vec![El::text("Records"), jump]),
        ]))
    }
}

fn paused(duplicate: bool) -> ShellTestHarness<Audit> {
    let mut h = ShellTestHarness::with_viewport(
        Audit {
            duplicate,
            ..Default::default()
        },
        400.,
        520.,
    );
    assert_eq!(h.region_text("progress"), "0 pending, following true");
    h.click_target("jump");
    assert_eq!(h.region_text("progress"), "0 pending, following false");
    h.assert_region_visible("events:7");
    h
}

#[test]
fn edits_and_older_entries_do_not_count_as_arrivals_or_move_the_passage() {
    let mut h = paused(false);
    let entry = h.assert_region_visible("events:7");
    h.scroll_at(entry.x + 8., entry.y + 15., 0., -6.);
    let start = h.observe().regions["events:7"].bounds;
    for (msg, pending) in [
        (Msg::Earlier, 0),
        (Msg::Details, 0),
        (Msg::Arrivals(3), 3),
        (Msg::Arrivals(1), 1),
        (Msg::Arrivals(0), 0),
        (Msg::Arrivals(2), 2),
    ] {
        h.dispatch_app_msg(msg);
        assert_eq!(h.observe().regions["events:7"].bounds, start);
        assert_eq!(
            h.region_text("progress"),
            format!("{pending} pending, following false")
        );
    }
    h.dispatch_app_msg(Msg::Latest);
    assert_eq!(h.region_text("progress"), "0 pending, following true");
    h.assert_region_visible("events:30");
}

#[test]
fn a_gap_appearing_or_disappearing_above_the_first_entry_keeps_its_inset() {
    for scroll in [0., -8.] {
        let mut h = paused(false);
        h.dispatch_app_msg(Msg::First);
        let entry = h.assert_region_visible("events:1");
        h.dispatch_key_tokens("l");
        if scroll != 0. {
            h.scroll_at(entry.x + 8., entry.y + 10., 0., scroll);
        }
        let start = h.observe().regions["events:1"].bounds;
        for msg in [Msg::Earlier, Msg::Trim] {
            h.dispatch_app_msg(msg);
            assert_eq!(h.observe().regions["events:1"].bounds, start);
            assert_eq!(h.region_text("progress"), "0 pending, following false");
        }
    }
}

fn select(h: &mut ShellTestHarness<Audit>) {
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(h.observe().mode_kind, "TextCursor");
    let rect = h.assert_region_visible("events:7");
    h.click_at(rect.x + 2., rect.bottom() - 8.);
    assert_eq!(
        h.observe().mode_kind,
        "TextCursor",
        "{}",
        h.observe().status_msg
    );
    h.dispatch_key_tokens("v e");
    assert_eq!(h.observe().mode_kind, "TextSelection");
}

#[test]
fn a_selection_stays_with_its_owner_when_identical_text_arrives_above_it() {
    for duplicate in [false, true] {
        let mut h = paused(duplicate);
        select(&mut h);
        let y = h.assert_region_visible("events:7").y;
        h.dispatch_app_msg(Msg::Earlier);
        assert_eq!(h.observe().mode_kind, "TextSelection");
        assert_eq!(h.assert_region_visible("events:7").y, y);
        h.dispatch_key_tokens("y");
        assert_eq!(h.clipboard_text().as_deref(), Some("Backup"));
        if !duplicate {
            h.dispatch_key_tokens("k y");
            assert_eq!(h.clipboard_text().as_deref(), Some("Event 7"));
        }
    }
}

#[test]
fn identical_bytes_from_a_different_record_are_not_the_selected_text() {
    let mut h = paused(false);
    select(&mut h);
    h.dispatch_app_msg(Msg::Replace);
    assert_eq!(h.observe().mode_kind, "UiNormal");
    assert!(h.observe().status_msg.contains("Text changed"));
}

#[test]
fn selecting_in_one_log_keeps_the_other_following() {
    let mut h = paused(false);
    select(&mut h);
    h.dispatch_app_msg(Msg::Arrivals(2));
    assert_eq!(h.region_text("progress"), "2 pending, following false");
    assert_eq!(h.region_text("stats-status"), "0 pending, following true");
    h.assert_region_visible("stats:30");
    h.dispatch_key_tokens("y");
    assert_eq!(h.clipboard_text().as_deref(), Some("Backup"));
}

#[test]
fn a_caret_at_the_end_of_a_log_holds_the_text_through_an_arrival() {
    let mut h = ShellTestHarness::with_viewport(Audit::default(), 400., 520.);
    h.assert_region_visible("events:28");
    h.dispatch_key_tokens("ctrl-t");
    let rect = h.assert_region_visible("events:28");
    h.click_at(rect.x + 2., rect.bottom() - 8.);
    assert_eq!(h.observe().mode_kind, "TextCursor");
    let y = h.assert_region_visible("events:28").y;
    h.dispatch_app_msg(Msg::Arrivals(1));
    assert_eq!(h.assert_region_visible("events:28").y, y);
}
