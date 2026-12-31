#![cfg(feature = "testkit")]

use SableElement as El;
use sable::{prelude::*, testkit::ShellTestHarness};

const LOG: &str = "log";

#[derive(Clone)]
struct Entry {
    id: usize,
    lines: usize,
}

impl ModalItem for Entry {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.id
    }
    fn search_haystack(&self) -> String {
        format!("Entry {}", self.id)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

#[derive(Default)]
struct Chat {
    entries: Vec<Entry>,
    used: usize,
    draft: String,
    plain: bool,
    tight: bool,
    watch: Option<usize>,
    followed: Option<bool>,
    log: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    Set(Vec<Entry>),
    Add(usize),
    Before(usize),
    Remove(usize),
    Grow(usize),
    AddAndEnd(usize),
    End,
    Ask(Vec<Entry>, String),
    Followed,
    Draft(String),
    Open(usize),
    Link(usize),
    Dialog,
    Close,
}

fn entries(ids: impl IntoIterator<Item = usize>) -> Vec<Entry> {
    ids.into_iter().map(|id| Entry { id, lines: 1 }).collect()
}

impl ModalApp for Chat {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "chat",
            slug: "chat",
            title: "Chat",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("reply")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, ctx: &mut ShellCtx<Self::Screen, Msg>) {
        let last = self.entries.last().map_or(999, |entry| entry.id);
        self.used = self.used.max(last);
        let next = self.used + 1;
        match msg {
            Msg::Set(entries) => self.entries = entries,
            Msg::Add(count) => self.entries.extend(entries(next..next + count)),
            Msg::AddAndEnd(count) => {
                self.entries.extend(entries(next..next + count));
                ctx.scroll_to_end(LOG);
            }
            Msg::Before(count) => {
                let first = self.entries[0].id;
                self.entries.splice(0..0, entries(first - count..first));
            }
            Msg::Remove(at) => drop(self.entries.drain(at..)),
            Msg::Grow(id) => {
                for entry in self.entries.iter_mut().filter(|entry| entry.id == id) {
                    entry.lines += 5;
                }
            }
            Msg::End => ctx.scroll_to_end(LOG),
            Msg::Ask(entries, id) => {
                self.entries = entries;
                ctx.focus_control(id);
            }
            Msg::Followed => self.followed = Some(ctx.is_following(LOG)),
            Msg::Draft(text) => self.draft = text,
            Msg::Open(id) => self.log.push(format!("open {id}")),
            Msg::Link(id) => self.log.push(format!("link {id}")),
            Msg::Dialog => ctx.open_modal(
                OverlayId::new("about"),
                CustomModalSpec::new("About", Msg::Close, |ui| ui.dismiss_button("ok", "Close")),
                "ok",
            ),
            Msg::Close => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<Msg>) -> El {
        let row = |entry: &Entry, ui: &mut UiFrame<'_, Msg>| {
            let text = entry.search_haystack() + &"\nmore".repeat(entry.lines - 1);
            if self.watch == Some(entry.id) {
                return ui.on_visible("watch", El::text(text), Msg::Link(entry.id));
            }
            if self.tight {
                let text = "Åg quick fox ".repeat(entry.lines * 2);
                return TypeStyle {
                    scale: 13. / 15.,
                    leading: 15. * 15. / (13. * 23.),
                    ..TypeStyle::new(TextRole::Body)
                }
                .text(text);
            }
            if entry.id % 10 != 9 {
                return El::text(text);
            }
            let open = Msg::Link(entry.id);
            let link = ui.action_button(format!("link:{}", entry.id), "Link", None, open);
            El::stack(vec![El::text(text), link])
        };
        let spec = TableSpec::new(LOG, vec![]);
        let spec = if self.tight { spec.tight_rows() } else { spec };
        let options = TableOptions::default();
        let open = |entry: &Entry| Msg::Open(entry.id);
        let log = if self.plain {
            let body = ui.list_with(&spec, &self.entries, options, row, open);
            LiveLog {
                body,
                following: false,
                unseen: 0,
            }
        } else {
            ui.live_list_with(&spec, &self.entries, options, row, open)
        };
        let state = format!("following {}, {} unseen", log.following, log.unseen);
        let mut bar = vec![ui.region("state", El::text(state))];
        if !log.following {
            bar.push(ui.scroll_end_button("latest", "Latest", LOG));
        }
        let reply = ui.vim_field("reply", "Reply", &self.draft, true, Msg::Draft);
        let bar = El::min_height(32., El::row(bar));
        El::fill_stack(vec![log.body, bar, reply])
    }
}

fn chat(count: usize) -> ShellTestHarness<Chat> {
    let app = Chat {
        entries: entries(1000..1000 + count),
        ..Chat::default()
    };
    ShellTestHarness::with_viewport(app, 600., 500.)
}

fn state(h: &mut ShellTestHarness<Chat>) -> String {
    h.dispatch_app_msg(Msg::Followed);
    let text = h.region_text("state");
    let followed = h.read_app(|app| app.followed);
    assert_eq!(
        followed,
        Some(text.starts_with("following true")),
        "is_following does not agree with {text}"
    );
    text
}

fn row(id: usize) -> String {
    format!("log:row:{id}")
}

fn focused(h: &mut ShellTestHarness<Chat>) -> String {
    h.observe().focused_id
}

#[track_caller]
fn assert_ends_with(h: &mut ShellTestHarness<Chat>, id: usize) {
    let at = h.observe().target_bounds[&row(id)];
    let gap = at.clip.unwrap().bottom() - at.bounds.bottom();
    assert!((-0.5..8.).contains(&gap), "row {id} ends {gap} px too high");
    h.assert_invariants("at the end");
}

const FOLLOWS: &str = "following true, 0 unseen";
const SIZES: [usize; 2] = [40, 900];

#[test]
fn a_live_list_starts_at_its_end_and_follows() {
    for count in SIZES {
        let mut h = chat(count);
        let last = 999 + count;
        assert_eq!(focused(&mut h), "reply");
        assert_ends_with(&mut h, last);
        h.dispatch_app_msg(Msg::Add(3));
        assert_eq!(state(&mut h), FOLLOWS);
        assert_ends_with(&mut h, last + 3);
        h.dispatch_app_msg(Msg::Grow(last + 3));
        assert_ends_with(&mut h, last + 3);
        h.resize(600., 400.);
        h.dispatch_app_msg(Msg::Add(1));
        assert_ends_with(&mut h, last + 4);
    }
}

#[test]
fn rows_that_arrive_later_start_at_the_end_too() {
    let mut h = chat(0);
    assert_eq!(state(&mut h), FOLLOWS);
    h.dispatch_app_msg(Msg::Set(entries(1000..1300)));
    assert_ends_with(&mut h, 1299);
    let mut h = chat(0);
    h.dispatch_app_msg(Msg::Ask(entries(1000..1300), row(1100)));
    assert_eq!(focused(&mut h), row(1100));
    h.assert_target_visible(&row(1100));
    assert_eq!(state(&mut h), "following false, 0 unseen");
}

#[test]
fn the_focus_moves_along_with_the_last_row() {
    for count in SIZES {
        let mut h = chat(count);
        let last = 999 + count;
        h.click_target(&row(last));
        assert_eq!(state(&mut h), FOLLOWS);
        h.dispatch_app_msg(Msg::Add(2));
        assert_eq!(focused(&mut h), row(last + 2));
        assert_ends_with(&mut h, last + 2);
        h.dispatch_app_msg(Msg::Grow(last + 2));
        assert_ends_with(&mut h, last + 2);
        assert_eq!(state(&mut h), FOLLOWS);
    }
}

#[test]
fn a_reader_above_the_end_is_left_alone() {
    for count in SIZES {
        let mut h = chat(count);
        let last = 999 + count;
        h.click_target(&row(last));
        h.dispatch_key_tokens("k k k");
        assert_eq!(state(&mut h), "following false, 0 unseen");
        let before = h.target_bounds(&row(last - 3)).y;
        h.dispatch_app_msg(Msg::Add(4));
        h.dispatch_app_msg(Msg::Grow(last - 8));
        assert_eq!(state(&mut h), "following false, 4 unseen");
        assert_eq!(focused(&mut h), row(last - 3));
        assert!((h.target_bounds(&row(last - 3)).y - before).abs() < 0.6);
        h.dispatch_key_tokens("shift-g");
        assert_eq!(focused(&mut h), row(last + 4));
        assert_eq!(state(&mut h), FOLLOWS);
        h.dispatch_app_msg(Msg::Add(1));
        assert_eq!(focused(&mut h), row(last + 5));
        assert_ends_with(&mut h, last + 5);
    }
}

#[test]
fn the_wheel_stops_and_starts_following() {
    for count in SIZES {
        let mut h = chat(count);
        let last = 999 + count;
        h.scroll_at(200., 200., 0., 60.);
        assert_eq!(state(&mut h), "following false, 0 unseen");
        let before = h.target_bounds(&row(last - 4)).y;
        h.dispatch_app_msg(Msg::Add(2));
        assert_eq!(state(&mut h), "following false, 2 unseen");
        assert!((h.target_bounds(&row(last - 4)).y - before).abs() < 0.6);
        h.scroll_at(200., 200., 0., -4000.);
        assert_eq!(state(&mut h), FOLLOWS);
        assert_ends_with(&mut h, last + 2);
    }
}

#[test]
fn fewer_rows_never_start_following() {
    let mut h = chat(200);
    h.click_target(&row(1199));
    h.dispatch_key_tokens("k k");
    h.dispatch_app_msg(Msg::Remove(198));
    assert_eq!(focused(&mut h), row(1197));
    assert_eq!(state(&mut h), "following false, 0 unseen");
    h.dispatch_app_msg(Msg::Remove(190));
    assert_eq!(focused(&mut h), row(1189));
    h.dispatch_app_msg(Msg::Add(3));
    assert_eq!(state(&mut h), "following false, 3 unseen");
    assert_eq!(focused(&mut h), row(1189));

    let mut h = chat(200);
    h.scroll_at(200., 200., 0., 200.);
    h.dispatch_app_msg(Msg::Remove(180));
    assert_eq!(state(&mut h), "following false, 0 unseen");
}

#[test]
fn a_range_a_selection_or_a_control_in_a_row_pauses_it() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_key_tokens("v k");
    h.dispatch_app_msg(Msg::Add(2));
    assert_eq!(h.observe().visual_range, ["1298", "1299"]);
    assert_eq!(state(&mut h), "following false, 2 unseen");

    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_key_tokens("w");
    assert_eq!(focused(&mut h), "link:1299");
    h.dispatch_app_msg(Msg::Add(2));
    assert_eq!(focused(&mut h), "link:1299");
    assert_eq!(state(&mut h), "following false, 2 unseen");

    let mut h = chat(300);
    let at = h.target_bounds(&row(1296));
    h.press_at(at.x + 40., at.y + 12.);
    h.drag_to(at.x + 90., at.y + 12.);
    h.release_at(at.x + 90., at.y + 12.);
    let before = h.target_bounds(&row(1296)).y;
    h.dispatch_app_msg(Msg::Add(2));
    assert!((h.target_bounds(&row(1296)).y - before).abs() < 0.6);
    assert_eq!(state(&mut h), "following false, 2 unseen");
}

#[test]
fn older_rows_and_a_reset_move_nothing() {
    for (count, focus) in [(40, true), (40, false), (900, true), (900, false)] {
        let mut h = chat(count);
        let at = 999 + count - 30;
        if focus {
            h.dispatch_app_msg(Msg::Ask(entries(1000..1000 + count), row(at)));
        } else {
            h.scroll_at(200., 200., 0., 700.);
        }
        let seen = h.observe();
        let shown = |id: &&usize| {
            let at = seen.target_bounds.get(&row(**id));
            at.is_some_and(|at| at.fully_visible)
        };
        let ids: Vec<_> = (1000..1000 + count).collect();
        let id = *ids.iter().find(shown).unwrap();
        let before = h.target_bounds(&row(id)).y;
        h.dispatch_app_msg(Msg::Add(5));
        let rows = h.read_app(|app| app.entries.clone());
        let steps = [
            Msg::Set(rows.clone()),
            Msg::Before(50),
            Msg::Set(rows.clone()),
            Msg::Set(Vec::new()),
            Msg::Set(rows),
        ];
        for (step, msg) in steps.into_iter().enumerate() {
            h.dispatch_app_msg(msg);
            if step == 3 {
                continue;
            }
            let why = format!("step {step} of {count}, focus {focus}");
            let now = h.target_bounds(&row(id)).y;
            assert!((now - before).abs() < 0.6, "{why}: {before} to {now}");
            assert_eq!(state(&mut h), "following false, 5 unseen", "{why}");
            if focus {
                assert_eq!(focused(&mut h), row(at), "{why}");
            }
        }
    }
}

#[test]
fn a_reset_of_a_list_that_follows_keeps_following() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_app_msg(Msg::Set(Vec::new()));
    h.dispatch_app_msg(Msg::Set(entries(1000..1310)));
    assert_eq!(focused(&mut h), row(1309));
    assert_ends_with(&mut h, 1309);
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn the_app_and_a_button_go_back_to_the_end() {
    for count in SIZES {
        let mut h = chat(count);
        let last = 999 + count;
        h.click_target("reply");
        h.simulate_input("Half a sen");
        h.scroll_at(200., 200., 0., 300.);
        h.dispatch_app_msg(Msg::Add(2));
        h.click_target("latest");
        assert_eq!(state(&mut h), FOLLOWS);
        assert_ends_with(&mut h, last + 2);
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.simulate_input("tence");
        h.scroll_at(200., 200., 0., 300.);
        h.dispatch_app_msg(Msg::AddAndEnd(2));
        assert_ends_with(&mut h, last + 4);
        assert_eq!(state(&mut h), FOLLOWS);
        h.dispatch_key_tokens("escape escape");
        h.read_app(|app| assert_eq!(app.draft, "Half a sentence"));

        h.click_target(&row(last + 2));
        h.dispatch_app_msg(Msg::AddAndEnd(1));
        assert_eq!(focused(&mut h), row(last + 5));
        assert_eq!(state(&mut h), FOLLOWS);
    }
}

#[test]
fn a_plain_list_goes_to_its_end_once() {
    for count in SIZES {
        let app = Chat {
            entries: entries(1000..1000 + count),
            plain: true,
            ..Chat::default()
        };
        let mut h = ShellTestHarness::with_viewport(app, 600., 500.);
        let last = 999 + count;
        h.dispatch_app_msg(Msg::End);
        assert_ends_with(&mut h, last);
        h.click_target(&row(last - 2));
        h.dispatch_key_tokens("g g");
        h.dispatch_app_msg(Msg::AddAndEnd(3));
        assert_eq!(focused(&mut h), row(last + 3));
        assert_ends_with(&mut h, last + 3);
        h.dispatch_app_msg(Msg::Add(1));
        assert_eq!(focused(&mut h), row(last + 3));
    }
}

#[test]
fn a_dialog_over_the_list_does_not_stop_it() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_app_msg(Msg::Dialog);
    h.dispatch_app_msg(Msg::Add(2));
    h.dispatch_key_tokens("escape");
    assert_eq!(focused(&mut h), row(1301));
    assert_eq!(state(&mut h), FOLLOWS);
    assert_ends_with(&mut h, 1301);
}

#[test]
fn a_key_for_the_last_row_starts_following_again() {
    let mut h = chat(200);
    h.click_target(&row(1199));
    h.dispatch_key_tokens("k k");
    h.dispatch_app_msg(Msg::Remove(198));
    assert_eq!(state(&mut h), "following false, 0 unseen");
    h.dispatch_key_tokens("shift-g");
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn a_selection_without_new_rows_only_pauses() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_key_tokens("ctrl-t");
    assert_eq!(state(&mut h), "following false, 0 unseen");
    h.dispatch_key_tokens("escape");
    assert_eq!(state(&mut h), FOLLOWS);
    h.dispatch_key_tokens("v");
    assert_eq!(state(&mut h), "following false, 0 unseen");
    h.dispatch_key_tokens("escape");
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn a_last_row_scrolled_by_the_wheel_can_be_read_while_it_grows() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    for _ in 0..8 {
        h.dispatch_app_msg(Msg::Grow(1299));
    }
    assert_ends_with(&mut h, 1299);
    h.scroll_at(200., 200., 0., 150.);
    let before = h.target_bounds(&row(1299)).y;
    h.dispatch_app_msg(Msg::Grow(1299));
    assert!((h.target_bounds(&row(1299)).y - before).abs() < 0.6);
    h.dispatch_app_msg(Msg::Add(1));
    assert_eq!(focused(&mut h), row(1300));
    assert_ends_with(&mut h, 1300);
}

#[test]
fn the_keyboard_enters_a_list_at_the_end_that_it_follows() {
    for keys in ["k", "shift-tab"] {
        let mut h = chat(301);
        assert_eq!(focused(&mut h), "reply");
        h.dispatch_key_tokens(keys);
        assert_eq!(focused(&mut h), row(1300), "{keys}");
        assert_eq!(state(&mut h), FOLLOWS, "{keys}");
    }
}

#[test]
fn the_button_for_the_end_works_from_the_keyboard() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_key_tokens("g g");
    h.dispatch_app_msg(Msg::Add(2));
    h.click_target("reply");
    h.dispatch_key_tokens("escape escape shift-tab");
    assert_eq!(focused(&mut h), "latest");
    h.dispatch_key_tokens("enter");
    assert_ends_with(&mut h, 1301);
    assert_eq!(state(&mut h), FOLLOWS);
    h.dispatch_app_msg(Msg::Add(1));
    assert_ends_with(&mut h, 1302);
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn a_filter_keeps_the_end_in_view() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_key_tokens(":");
    h.simulate_input("filter Entry 11");
    h.dispatch_key_tokens("enter");
    assert_eq!(focused(&mut h), row(1199));
    assert_eq!(state(&mut h), FOLLOWS);
    h.dispatch_app_msg(Msg::Add(2));
    h.dispatch_key_tokens(":");
    h.simulate_input("filter clear");
    h.dispatch_key_tokens("enter");
    assert_eq!(focused(&mut h), row(1301));
    assert_ends_with(&mut h, 1301);
}

#[test]
fn a_search_that_passes_the_last_row_does_not_follow() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    h.dispatch_key_tokens("k k");
    h.dispatch_app_msg(Msg::Add(1));
    h.dispatch_key_tokens("/");
    h.simulate_input("Entry 1300");
    assert_eq!(focused(&mut h), row(1300));
    assert_eq!(state(&mut h), "following false, 1 unseen");
    h.dispatch_key_tokens("escape");
    assert_eq!(focused(&mut h), row(1297));
    assert_eq!(state(&mut h), "following false, 1 unseen");
    h.dispatch_key_tokens("/");
    h.simulate_input("Entry 1300");
    h.dispatch_key_tokens("enter");
    assert_eq!(state(&mut h), FOLLOWS);
}

fn ask_with_rows_below(h: &mut ShellTestHarness<Chat>, id: usize, count: usize) {
    let mut rows = h.read_app(|app| app.entries.clone());
    let at = rows.iter().position(|entry| entry.id == id).unwrap();
    rows.splice(at + 1..at + 1, entries(5000..5000 + count));
    h.dispatch_app_msg(Msg::Ask(rows, row(id)));
}

#[test]
fn a_last_row_that_the_app_unfolds_stays_with_the_reader() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    let top = h.assert_target_visible(&row(1299)).y;
    ask_with_rows_below(&mut h, 1299, 5000);
    assert_eq!(focused(&mut h), row(1299));
    assert_eq!(h.assert_target_visible(&row(1299)).y, top);
    assert_eq!(state(&mut h), "following false, 5000 unseen");
    h.dispatch_app_msg(Msg::Add(1));
    assert_eq!(focused(&mut h), row(1299));
    assert_eq!(state(&mut h), "following false, 5001 unseen");
    h.dispatch_key_tokens("shift-g");
    assert_eq!(state(&mut h), FOLLOWS);
    let last = focused(&mut h);
    h.dispatch_app_msg(Msg::Add(1));
    assert_ne!(focused(&mut h), last);
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn a_last_row_that_the_app_asks_for_still_follows() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    ask_with_rows_below(&mut h, 1290, 3);
    assert_eq!(state(&mut h), "following false, 0 unseen");
    ask_with_rows_below(&mut h, 1299, 0);
    assert_eq!(state(&mut h), FOLLOWS);
    h.dispatch_app_msg(Msg::Add(2));
    assert_eq!(focused(&mut h), row(1301));
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn a_key_after_the_request_counts_more() {
    let mut h = chat(300);
    h.click_target(&row(1299));
    let rows = h.read_app(|app| app.entries.clone());
    h.dispatch_app_msg(Msg::Ask(rows, row(1200)));
    assert_eq!(state(&mut h), "following false, 0 unseen");
    h.dispatch_key_tokens("shift-g");
    h.dispatch_app_msg(Msg::Add(1));
    assert_eq!(state(&mut h), FOLLOWS);
}

#[test]
fn a_plain_list_at_its_end_stays_when_the_app_unfolds_its_last_row() {
    let app = Chat {
        entries: entries(1000..1300),
        plain: true,
        ..Chat::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 600., 500.);
    h.click_target(&row(1000));
    h.dispatch_key_tokens("shift-g");
    h.scroll_at(100., 100., 0., 1.);
    let top = h.observe().target_bounds[&row(1299)].bounds.y;
    ask_with_rows_below(&mut h, 1299, 40);
    assert_eq!(focused(&mut h), row(1299));
    let now = h.assert_target_visible(&row(1299)).y;
    assert!((now - top).abs() < 2., "from {top} to {now}");
}

#[test]
fn tight_rows_keep_the_focus_ring_around_wrapped_text() {
    let app = Chat {
        entries: entries([1, 2]),
        tight: true,
        ..Chat::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 960., 960.);
    h.click_target(&row(1));
    for zoom in [100, 200] {
        h.set_zoom(zoom);
        let first = h.assert_target_visible(&row(1));
        let next = h.assert_target_visible(&row(2));
        assert_eq!(focused(&mut h), row(1));
        assert_eq!(first.h, 17.);
        assert_eq!(first.bottom() + 2., next.y);
        h.assert_invariants("adjacent rows");
    }
    h.dispatch_app_msg(Msg::Grow(1));
    let wrapped = h.assert_target_visible(&row(1)).h;
    assert!(wrapped > 17.);
    assert_eq!((wrapped - 2.) % 15., 0.);
    assert!(h.screen_text().contains("Åg quick fox"));
    assert_eq!(focused(&mut h), row(1));
    h.assert_invariants("multiple lines");
}

#[test]
fn a_clipped_row_only_requests_its_content_on_entry() {
    let app = Chat {
        entries: entries(1..=40),
        watch: Some(1),
        ..Chat::default()
    };
    let mut h = ShellTestHarness::with_viewport(app, 600., 500.);
    assert!(h.read_app(|chat| chat.log.is_empty()));
    for count in 1..=2 {
        h.dispatch_app_msg(Msg::Ask(entries(1..=40), row(1)));
        h.assert_target_visible(&row(1));
        h.dispatch_app_msg(Msg::Followed);
        assert_eq!(h.read_app(|chat| chat.log.len()), count);
        h.dispatch_app_msg(Msg::End);
        assert_ends_with(&mut h, 40);
    }
}
