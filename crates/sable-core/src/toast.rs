use serde::{Deserialize, Serialize};

/// Default cap on simultaneously rendered toast cards.
pub const MAX_VISIBLE_TOASTS: usize = 3;

/// Visual tone for a floating toast card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToastTone {
    #[default]
    Neutral,
    Accent,
    Danger,
}

/// Remaining duration for a timed hold toast card.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToastCountdown {
    pub remaining_secs: f32,
    pub total_secs: f32,
}

impl ToastCountdown {
    pub fn new(remaining_secs: f32, total_secs: f32) -> Self {
        Self {
            remaining_secs,
            total_secs,
        }
    }

    /// Clamped fraction of time remaining in `[0.0, 1.0]`.
    pub fn progress(&self) -> f32 {
        if !self.total_secs.is_finite() || self.total_secs <= 0.0 || self.remaining_secs.is_nan() {
            return 0.0;
        }
        (self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
    }

    /// Whole seconds remaining rounded up, or `0` for non-positive or non-finite values.
    pub fn seconds_remaining(&self) -> u32 {
        if !self.remaining_secs.is_finite() || self.remaining_secs <= 0.0 {
            0
        } else {
            self.remaining_secs.ceil().min(u32::MAX as f32) as u32
        }
    }

    /// Compact countdown label such as `"5s"`.
    pub fn display_secs(&self) -> String {
        format!("{}s", self.seconds_remaining())
    }
}

/// Inline clickable action button attached to a toast card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastAction<Msg> {
    pub label: String,
    pub msg: Msg,
}

impl<Msg> ToastAction<Msg> {
    pub fn new(label: impl Into<String>, msg: Msg) -> Self {
        Self {
            label: label.into(),
            msg,
        }
    }
}

/// A single floating notification card rendered above the bottom-right corner.
#[derive(Clone, Debug, PartialEq)]
pub struct ToastCard<Msg> {
    pub id: String,
    pub message: String,
    pub detail: Option<String>,
    pub tone: ToastTone,
    pub countdown: Option<ToastCountdown>,
    pub action: Option<ToastAction<Msg>>,
}

impl<Msg> ToastCard<Msg> {
    pub fn new(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
            detail: None,
            tone: ToastTone::Neutral,
            countdown: None,
            action: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn tone(mut self, tone: ToastTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn countdown(mut self, remaining_secs: f32, total_secs: f32) -> Self {
        self.countdown = Some(ToastCountdown::new(remaining_secs, total_secs));
        self
    }

    pub fn with_countdown(mut self, countdown: ToastCountdown) -> Self {
        self.countdown = Some(countdown);
        self
    }

    pub fn action(mut self, label: impl Into<String>, msg: Msg) -> Self {
        self.action = Some(ToastAction::new(label, msg));
        self
    }

    pub fn with_action(mut self, action: ToastAction<Msg>) -> Self {
        self.action = Some(action);
        self
    }

    pub fn is_hold(&self) -> bool {
        self.countdown.is_some()
    }
}

/// Subset of toasts selected for display in chronological order (newest last).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibleToasts<'a, T> {
    pub items: Vec<&'a T>,
    pub hidden_holds: usize,
}

/// Selects up to `max_visible` toasts from a chronological slice (oldest first, newest last).
///
/// Non-holds are evicted oldest-first before any hold is dropped. When more than `max_visible`
/// holds are present, only the newest `max_visible` holds are kept and `hidden_holds` reports
/// the number of older holds withheld from display.
pub fn select_visible_toasts<T>(
    toasts: &[T],
    is_hold: impl Fn(&T) -> bool,
    max_visible: usize,
) -> VisibleToasts<'_, T> {
    let flags: Vec<bool> = toasts.iter().map(is_hold).collect();
    let total_holds = flags.iter().filter(|&&hold| hold).count();

    if total_holds > max_visible {
        let skip_holds = total_holds - max_visible;
        let mut seen_holds = 0usize;
        let items = toasts
            .iter()
            .zip(flags)
            .filter_map(|(item, hold)| {
                if !hold {
                    return None;
                }
                seen_holds += 1;
                (seen_holds > skip_holds).then_some(item)
            })
            .collect();
        return VisibleToasts {
            items,
            hidden_holds: skip_holds,
        };
    }

    let total_non_holds = toasts.len() - total_holds;
    let non_hold_budget = max_visible - total_holds;
    let skip_non_holds = total_non_holds.saturating_sub(non_hold_budget);
    let mut seen_non_holds = 0usize;
    let items = toasts
        .iter()
        .zip(flags)
        .filter_map(|(item, hold)| {
            if hold {
                return Some(item);
            }
            seen_non_holds += 1;
            (seen_non_holds > skip_non_holds).then_some(item)
        })
        .collect();

    VisibleToasts {
        items,
        hidden_holds: 0,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Item {
        id: usize,
        hold: bool,
    }

    fn item(id: usize, hold: bool) -> Item {
        Item { id, hold }
    }

    fn ids(selected: &VisibleToasts<'_, Item>) -> Vec<usize> {
        selected.items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn countdown_progress_clamps_and_handles_non_finite_values() {
        assert_eq!(ToastCountdown::new(5.0, 10.0).progress(), 0.5);
        assert_eq!(ToastCountdown::new(-2.0, 10.0).progress(), 0.0);
        assert_eq!(ToastCountdown::new(15.0, 10.0).progress(), 1.0);
        assert_eq!(ToastCountdown::new(3.0, 0.0).progress(), 0.0);
        assert_eq!(ToastCountdown::new(3.0, -5.0).progress(), 0.0);
        assert_eq!(ToastCountdown::new(f32::NAN, 10.0).progress(), 0.0);
        assert_eq!(ToastCountdown::new(3.0, f32::NAN).progress(), 0.0);
        assert_eq!(ToastCountdown::new(3.0, f32::INFINITY).progress(), 0.0);
        assert_eq!(ToastCountdown::new(f32::INFINITY, 10.0).progress(), 1.0);
        assert_eq!(ToastCountdown::new(f32::NEG_INFINITY, 10.0).progress(), 0.0);
    }

    #[test]
    fn countdown_seconds_display_rounds_up_to_whole_seconds() {
        assert_eq!(ToastCountdown::new(4.1, 5.0).display_secs(), "5s");
        assert_eq!(ToastCountdown::new(4.0, 5.0).display_secs(), "4s");
        assert_eq!(ToastCountdown::new(0.1, 5.0).display_secs(), "1s");
        assert_eq!(ToastCountdown::new(0.0, 5.0).display_secs(), "0s");
        assert_eq!(ToastCountdown::new(-1.0, 5.0).display_secs(), "0s");
        assert_eq!(ToastCountdown::new(f32::NAN, 5.0).display_secs(), "0s");
        assert_eq!(ToastCountdown::new(f32::INFINITY, 5.0).display_secs(), "0s");
    }

    #[test]
    fn selection_boundary_cases() {
        let empty: Vec<Item> = vec![];
        let res = select_visible_toasts(&empty, |i| i.hold, MAX_VISIBLE_TOASTS);
        assert_eq!(ids(&res), Vec::<usize>::new());
        assert_eq!(res.hidden_holds, 0);

        let one = vec![item(0, false)];
        let res = select_visible_toasts(&one, |i| i.hold, MAX_VISIBLE_TOASTS);
        assert_eq!(ids(&res), vec![0]);
        assert_eq!(res.hidden_holds, 0);

        let three = vec![item(0, true), item(1, false), item(2, true)];
        let res = select_visible_toasts(&three, |i| i.hold, MAX_VISIBLE_TOASTS);
        assert_eq!(ids(&res), vec![0, 1, 2]);
        assert_eq!(res.hidden_holds, 0);

        let mixed = vec![
            item(0, false),
            item(1, true),
            item(2, false),
            item(3, true),
            item(4, false),
        ];
        let res = select_visible_toasts(&mixed, |i| i.hold, MAX_VISIBLE_TOASTS);
        assert_eq!(ids(&res), vec![1, 3, 4]);
        assert_eq!(res.hidden_holds, 0);

        let four_holds = vec![
            item(0, true),
            item(1, false),
            item(2, true),
            item(3, true),
            item(4, true),
        ];
        let res = select_visible_toasts(&four_holds, |i| i.hold, MAX_VISIBLE_TOASTS);
        assert_eq!(ids(&res), vec![2, 3, 4]);
        assert_eq!(res.hidden_holds, 1);

        let zero_cap = select_visible_toasts(&four_holds, |i| i.hold, 0);
        assert_eq!(ids(&zero_cap), Vec::<usize>::new());
        assert_eq!(zero_cap.hidden_holds, 4);
    }

    #[test]
    fn card_builders_populate_expected_fields() {
        let card: ToastCard<&'static str> = ToastCard::new("h1", "Archived message")
            .detail("Thread #42")
            .tone(ToastTone::Accent)
            .countdown(3.2, 5.0)
            .action("Undo", "undo-h1");
        assert!(card.is_hold());
        assert_eq!(card.tone, ToastTone::Accent);
        assert_eq!(card.detail.as_deref(), Some("Thread #42"));
        assert_eq!(card.countdown.unwrap().display_secs(), "4s");
        assert_eq!(
            card.action,
            Some(ToastAction {
                label: "Undo".into(),
                msg: "undo-h1",
            })
        );

        let transient: ToastCard<&'static str> = ToastCard::new("t1", "Saved");
        assert!(!transient.is_hold());
        assert_eq!(transient.tone, ToastTone::Neutral);
    }

    proptest! {
        #[test]
        fn selection_preserves_order_and_evicts_non_holds_first(
            flags in prop::collection::vec(any::<bool>(), 0..32),
            max_visible in 0usize..8,
        ) {
            let items: Vec<Item> = flags
                .iter()
                .enumerate()
                .map(|(id, &hold)| item(id, hold))
                .collect();
            let res = select_visible_toasts(&items, |i| i.hold, max_visible);
            let total_holds = items.iter().filter(|i| i.hold).count();
            let expected_len = items.len().min(max_visible);

            prop_assert_eq!(res.items.len(), expected_len);
            prop_assert_eq!(res.hidden_holds, total_holds.saturating_sub(max_visible));

            for pair in res.items.windows(2) {
                prop_assert!(pair[0].id < pair[1].id);
            }

            let visible_holds = res.items.iter().filter(|i| i.hold).count();
            let visible_non_holds = res.items.len() - visible_holds;
            if total_holds >= max_visible {
                prop_assert_eq!(visible_holds, max_visible);
                prop_assert_eq!(visible_non_holds, 0);
                let mut expected_hold_ids: Vec<usize> = items
                    .iter()
                    .filter(|i| i.hold)
                    .rev()
                    .take(max_visible)
                    .map(|i| i.id)
                    .collect();
                expected_hold_ids.reverse();
                prop_assert_eq!(ids(&res), expected_hold_ids);
            } else {
                prop_assert_eq!(visible_holds, total_holds);
                let dropped_non_holds: Vec<usize> = items
                    .iter()
                    .filter(|i| !i.hold && !res.items.iter().any(|v| v.id == i.id))
                    .map(|i| i.id)
                    .collect();
                let kept_non_holds: Vec<usize> = res
                    .items
                    .iter()
                    .filter(|i| !i.hold)
                    .map(|i| i.id)
                    .collect();
                if let (Some(&last_dropped), Some(&first_kept)) =
                    (dropped_non_holds.last(), kept_non_holds.first())
                {
                    prop_assert!(last_dropped < first_kept);
                }
            }
        }

        #[test]
        fn progress_is_always_in_unit_interval(
            remaining in prop::num::f32::ANY,
            total in prop::num::f32::ANY,
        ) {
            let p = ToastCountdown::new(remaining, total).progress();
            prop_assert!((0.0..=1.0).contains(&p));
        }
    }
}
