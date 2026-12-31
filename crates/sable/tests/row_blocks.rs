#![cfg(feature = "testkit")]

use sable::{prelude::*, testkit::ShellTestHarness};

#[derive(Clone)]
struct Line {
    id: usize,
    call: Option<&'static str>,
}

impl ModalItem for Line {
    type Key = usize;
    fn item_key(&self) -> usize {
        self.id
    }
    fn search_haystack(&self) -> String {
        format!("line {}", self.id)
    }
    fn yank_item(&self) -> YankPayload {
        YankPayload::line(self.search_haystack())
    }
}

const WIDTH: f32 = 700.;
const GUTTER: f32 = 56.;

struct Log {
    gutter: bool,
    lines: Vec<Line>,
    is_live: bool,
    is_joined: bool,
}

impl Default for Log {
    fn default() -> Self {
        let calls = [None, Some("a"), Some("a"), Some("a"), Some("b"), None, None];
        let lines = calls.into_iter().enumerate();
        Self {
            lines: lines.map(|(id, call)| Line { id, call }).collect(),
            gutter: false,
            is_live: false,
            is_joined: true,
        }
    }
}

#[derive(Clone)]
enum Msg {
    Gutter,
    Live(bool),
    Joined(bool),
    Open,
}

impl ModalApp for Log {
    type Screen = &'static str;
    type Msg = Msg;
    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![ScreenSpec {
            id: "log",
            slug: "log",
            title: "Log",
            has_sidebar: false,
            default_bottom_open: false,
        }]
    }
    fn default_focus(&self, _: Self::Screen) -> Option<&'static str> {
        Some("log")
    }
    fn local_keymap(&self, _: Self::Screen) -> LocalKeymap<Msg> {
        LocalKeymap::new()
    }
    fn update(&mut self, msg: Msg, _: &mut ShellCtx<Self::Screen, Msg>) {
        match msg {
            Msg::Gutter => self.gutter = true,
            Msg::Live(is_live) => self.is_live = is_live,
            Msg::Joined(is_joined) => self.is_joined = is_joined,
            Msg::Open => {}
        }
    }
    fn view(&self, _: Self::Screen, ui: &mut UiFrame<'_, Msg>) -> SableElement {
        let mut spec = TableSpec::new("log", Vec::new());
        if self.is_joined {
            spec = spec.in_blocks(|line: &Line| line.call);
            if self.gutter {
                spec = spec.block_gutter(GUTTER);
            }
        }
        let draw =
            |line: &Line, _: &mut UiFrame<'_, Msg>| SableElement::text(format!("line {}", line.id));
        let options = TableOptions::default();
        let open = |_: &Line| Msg::Open;
        if self.is_live {
            ui.live_list_with(&spec, &self.lines, options, draw, open)
                .body
        } else {
            ui.list_with(&spec, &self.lines, options, draw, open)
        }
    }
}

fn harness() -> ShellTestHarness<Log> {
    let mut h = ShellTestHarness::with_viewport(Log::default(), WIDTH, 500.);
    h.run_frame();
    h
}

fn heights(h: &mut ShellTestHarness<Log>) -> Vec<f32> {
    let row = |id| h.target_bounds(&format!("log:row:{id}")).h;
    (0..7).map(row).collect()
}

#[test]
fn only_rows_of_one_block_give_up_the_space_between_them() {
    let mut h = harness();
    for is_live in [false, true] {
        h.dispatch_app_msg(Msg::Live(is_live));
        h.dispatch_app_msg(Msg::Joined(false));
        h.run_frame();
        let apart = heights(&mut h);
        h.dispatch_app_msg(Msg::Joined(true));
        h.run_frame();
        let joined = heights(&mut h);
        let saved: Vec<_> = apart.iter().zip(&joined).map(|(a, b)| a - b).collect();
        let side = saved[1];
        assert!(side > 0., "{saved:?}");
        let expected = [0., side, 2. * side, side, 0., 0., 0.];
        for (saved, expected) in saved.iter().zip(expected) {
            assert!((saved - expected).abs() < 0.1, "{saved} is not {expected}");
        }
        for id in 1..3 {
            let above = h.target_bounds(&format!("log:row:{id}"));
            let below = h.target_bounds(&format!("log:row:{}", id + 1));
            let gap = below.y - (above.y + above.h);
            assert!(
                (0. ..=2.1).contains(&gap),
                "only two focus rings fit in {gap}"
            );
        }
        h.assert_invariants("blocks");
    }
}

#[test]
fn a_row_of_a_block_keeps_its_own_focus_range_and_copy() {
    let mut h = harness();
    h.click_target("log:row:2");
    h.dispatch_key_tokens("y y");
    assert_eq!(h.clipboard_text().as_deref(), Some("line 2"));
    h.dispatch_key_tokens("j");
    assert_eq!(h.observe().focused_id, "log:row:3");
    h.dispatch_key_tokens("shift-v j y");
    assert_eq!(h.clipboard_text().as_deref(), Some("line 3\nline 4"));
    h.assert_invariants("a range across two blocks");
}

fn block_sides(h: &mut ShellTestHarness<Log>) -> (f32, f32) {
    let row = h.target_bounds("log:row:2");
    h.cx.update(|window, _| {
        let scale = f32::from(window.viewport_size().width) * window.scale_factor() / WIDTH;
        let middle = (row.y + row.h / 2.) * scale;
        let block = window
            .painted_quads()
            .into_iter()
            .map(|q| q.bounds)
            .find(|b| {
                b.origin.y.0 <= middle
                    && b.origin.y.0 + b.size.height.0 > middle
                    && b.size.height.0 < row.h * 2. * scale
                    && b.size.width.0 > WIDTH * scale / 2.
            })
            .expect("a block behind the middle line");
        (
            block.origin.x.0 / scale,
            (block.origin.x.0 + block.size.width.0) / scale,
        )
    })
}

#[test]
fn a_gutter_moves_only_the_left_edge_of_the_block() {
    for is_live in [false, true] {
        let mut h = harness();
        h.dispatch_app_msg(Msg::Live(is_live));
        h.run_frame();
        let row = h.target_bounds("log:row:2");
        let (left, right) = block_sides(&mut h);
        h.dispatch_app_msg(Msg::Gutter);
        h.run_frame();
        let (after, end) = block_sides(&mut h);
        assert!((after - left - GUTTER).abs() < 0.1, "{left} to {after}");
        assert!((right - end).abs() < 0.1);
        assert_eq!(h.target_bounds("log:row:2"), row);
    }
}
