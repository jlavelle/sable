//! A key that waits for the next one, such as `,`, a count or `d`, belongs to
//! what had the focus when it was pressed. So does the command palette or the
//! `:` line, which waits for a whole command. Until it ends, no update moves
//! the focus. What an update asked for meanwhile comes after it.

use super::*;

pub(super) const PALETTE: &str = "palette";

/// What the first key was pressed on.
#[derive(PartialEq)]
struct KeyTarget {
    control: ControlId,
    table: Option<&'static str>,
    column: Option<&'static str>,
    matching_marks: Option<HashSet<String>>,
    text: Option<String>,
}

/// The row that was current when the palette or the `:` line opened.
struct CommandRow<S> {
    screen: S,
    table: &'static str,
    key: String,
    /// The link, button or field inside it that had the focus.
    control: Option<String>,
    is_lost: bool,
}

/// Where the user is, to tell whether a key moved them.
#[derive(PartialEq)]
struct Spot {
    screen: &'static str,
    layer: Option<OverlayId>,
    stop: String,
    offset: Option<gpui::Pixels>,
}

pub(super) struct WaitingKey<S, Msg: Clone + 'static> {
    /// None for a label or a range, which the next key finds on its own.
    target: Option<KeyTarget>,
    /// None if the palette or the line opened outside a list.
    row: Option<CommandRow<S>>,
    /// Set while the next key is handled.
    spot: Option<Spot>,
    postponed: Vec<ShellEffect<S, Msg>>,
}

impl<S, Msg: Clone + 'static> Default for WaitingKey<S, Msg> {
    fn default() -> Self {
        Self {
            target: None,
            row: None,
            spot: None,
            postponed: Vec::new(),
        }
    }
}

impl<A: ModalApp> ModalShell<A> {
    // Bind both key presses to the same records. A reorder is fine. Losing a
    // recipient or substituting a row is not.
    fn key_target(&self) -> Option<KeyTarget> {
        let ModalMode::UiNormal { pending, .. } = &self.mode else {
            return None;
        };
        let over_range = matches!(pending, Some(PendingUiChord::LocalLeader(_)));
        if over_range && self.range_behind.is_some() {
            return None;
        }
        let control = self.focused_control()?;
        let table = control.table_id;
        let changes_values = matches!(
            pending,
            Some(PendingUiChord::Delete | PendingUiChord::Yank | PendingUiChord::Retype)
        );
        let marks = table.filter(|_| changes_values).and_then(|table| {
            let marks = self.table_selections.get(table).filter(|s| !s.is_empty())?;
            let rows = self.table_row_order.get(table)?;
            Some(
                rows.iter()
                    .filter(|id| marks.contains(id))
                    .cloned()
                    .collect(),
            )
        });
        let edited = changes_values.then(|| self.focused_editable()).flatten();
        Some(KeyTarget {
            control: control.id.clone(),
            table,
            column: self.part.column(),
            matching_marks: marks,
            text: edited.map(|edited| edited.value),
        })
    }

    /// The palette counts as the place that it covers.
    fn spot(&self) -> Spot {
        let screen = self.current_screen_spec().slug;
        if let Some((below, stop)) = self.under_palette() {
            return Spot {
                screen,
                layer: below.cloned(),
                stop,
                offset: None,
            };
        }
        let clip = self
            .focused_control()
            .and_then(|c| c.scroll_clip.as_deref());
        let scroll = clip.and_then(|clip| self.clip_scroll(clip));
        Spot {
            screen,
            layer: self.overlays.top().map(|frame| frame.id.clone()),
            stop: self.focus_stop(),
            offset: scroll.map(|handle| handle.offset().y),
        }
    }

    /// The layer and the stop that the open palette goes back to.
    fn under_palette(&self) -> Option<(Option<&OverlayId>, String)> {
        let frames = self.overlays.frames();
        let at = frames.iter().position(|f| f.id.as_str() == PALETTE)?;
        let below = at.checked_sub(1).map(|below| &frames[below].id);
        let saved = &frames[at].saved_focus;
        Some((below, saved.part.id_in(&saved.target_id)))
    }

    fn is_waiting(&self) -> bool {
        self.mode.awaits_key() || self.under_palette().is_some()
    }

    /// Bind the palette or the `:` line that opens now to the current row.
    pub(super) fn hold_row(&mut self) {
        let control = self.focused_control().filter(|c| c.inside.is_some());
        let control = control.map(|c| c.id.to_string());
        let row = self.focused_row().map(|(table, key)| CommandRow {
            screen: self.screen,
            table,
            key: key.to_owned(),
            control,
            is_lost: false,
        });
        self.waiting_key.get_or_insert_default().row = row;
    }

    fn has_row(&self, row: &CommandRow<A::Screen>) -> bool {
        let rows = self.table_row_order.get(row.table);
        let has_control = |control: &String| {
            let log = self.log_of(row.table);
            log.is_some_and(|log| log.inside.contains_key(control))
        };
        row.screen == self.screen
            && rows.is_some_and(|rows| rows.contains(&row.key))
            && row.control.as_ref().is_none_or(has_control)
    }

    /// Whether a command of the app from the palette or the `:` line was meant
    /// for a row that is gone. Nothing tells which commands use the row, so
    /// each of them is held to it.
    pub(super) fn has_lost_row(&self) -> bool {
        let waiting = self.waiting_key.as_ref();
        let row = waiting.and_then(|waiting| waiting.row.as_ref());
        row.is_some_and(|row| row.is_lost || !self.has_row(row))
    }

    pub(super) fn begin_key(&mut self) {
        let spot = self.spot();
        if let Some(waiting) = &mut self.waiting_key {
            waiting.spot = Some(spot);
        }
        self.in_key = true;
    }

    /// The one place where a key starts to wait, whichever it is.
    pub(super) fn end_key(&mut self, cx: &mut Context<Self>) {
        self.in_key = false;
        if !self.is_waiting() {
            return self.end_wait_for_key(cx);
        }
        let waits = self.mode.awaits_key();
        let target = waits.then(|| self.key_target()).flatten();
        let waiting = self.waiting_key.get_or_insert_default();
        waiting.spot = None;
        if !self.key_lost {
            waiting.target = target;
        }
    }

    /// The command of the last key has its target now, so what waited for it
    /// can go on. A move that the user made meanwhile comes later and wins.
    pub(super) fn end_wait_for_key(&mut self, cx: &mut Context<Self>) {
        if self.is_waiting() {
            return;
        }
        let Some(waiting) = self.waiting_key.take() else {
            return;
        };
        let now = self.spot();
        let stays = waiting.spot.is_none_or(|was| {
            let scrolled = was.offset.zip(now.offset).is_some_and(|(a, b)| a != b);
            (was.screen, was.layer, was.stop) == (now.screen, now.layer, now.stop) && !scrolled
        });
        let rests = self.mode.is_quiescent() || matches!(self.mode, ModalMode::Capture);
        if stays && rests {
            for effect in waiting.postponed {
                self.apply_effect(effect, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn abandon_waiting_key(&mut self) {
        self.waiting_key = None;
        self.key_lost = false;
    }

    /// An update puts another screen or layer in place of what the key was
    /// pressed on.
    pub(super) fn cover_waiting_key(&mut self, cx: &mut Context<Self>) {
        if self.in_key || !self.mode.awaits_key() {
            return;
        }
        // The rest of a label or of a line has its own guard.
        self.key_lost = matches!(self.mode, ModalMode::UiNormal { .. });
        self.mode = self.rest_mode();
        self.end_wait_for_key(cx);
    }

    /// Even a temporary disappearance retires the gesture. The key stays
    /// pending so that the next one cannot start another command.
    pub(super) fn check_waiting_key(&mut self) {
        self.key_lost |= self.mode.awaits_key() && self.has_other_target();
        let is_lost = self.has_lost_row();
        let waiting = self.waiting_key.as_mut();
        if let Some(row) = waiting.and_then(|waiting| waiting.row.as_mut()) {
            row.is_lost = is_lost;
        }
    }

    fn has_other_target(&self) -> bool {
        let waiting = self.waiting_key.as_ref();
        let target = waiting.and_then(|waiting| waiting.target.as_ref());
        target.is_some_and(|target| Some(target) != self.key_target().as_ref())
    }

    /// Takes the key that was meant for something that is gone.
    pub(super) fn refuse_lost_key(&mut self, ks: &Keystroke) -> bool {
        self.gesture_pause = None;
        self.check_waiting_key();
        if !std::mem::take(&mut self.key_lost) || ks.key == "escape" {
            return false;
        }
        let reason = self.expiry_of(ks);
        if self.mode.awaits_key() {
            self.mode = self.rest_mode();
        }
        self.set_status(reason.unwrap_or_else(|| TARGET_CHANGED.into()));
        true
    }

    /// Why the app retired the command on this key while its menu was open.
    fn expiry_of(&self, ks: &Keystroke) -> Option<String> {
        let key = Self::printable_char(ks)?;
        let msg = if let Some(prefix) = self.leader_prefix() {
            let keys = [prefix, &[key.to_string()]].concat().join(" ");
            let mut commands = self.pending_leader.iter();
            &commands.find(|command| command.keys == keys)?.msg
        } else {
            let mut commands = self.pending_local.iter().flatten();
            &commands.find(|command| command.key == key)?.msg
        };
        match msg {
            ShellOrAppMsg::Expired(reason) => Some(reason.clone()),
            _ => None,
        }
    }

    /// Whether `yy`, `dd` or `cc` has something to act on.
    pub(super) fn operator_applies(&mut self) -> bool {
        let waiting = self.waiting_key.as_ref();
        let applies = waiting.is_some_and(|waiting| waiting.target.is_some());
        // The next command owns its receipt, even if the app chooses to say
        // nothing. Never invite a repeat on a replacement row.
        self.set_status(if applies {
            String::new()
        } else {
            TARGET_CHANGED.into()
        });
        applies
    }

    /// Keep an update from moving the focus while someone is in the middle of
    /// a command. Returns the effect if it can go on now.
    pub(super) fn postpone(
        &mut self,
        effect: ShellEffect<A::Screen, A::Msg>,
    ) -> Option<ShellEffect<A::Screen, A::Msg>> {
        let waits = self.is_waiting();
        if self.in_key || !waits && !self.mode.in_command() || !self.would_move_focus(&effect) {
            return Some(effect);
        }
        if let Some(waiting) = self.waiting_key.as_mut().filter(|_| waits) {
            waiting.postponed.push(effect);
            return None;
        }
        let types = matches!(
            effect,
            ShellEffect::TypeInField(_) | ShellEffect::EnterVimField(_)
        );
        types.then_some(effect)
    }

    /// Name every effect here, so that a new one can't miss the question.
    fn would_move_focus(&self, effect: &ShellEffect<A::Screen, A::Msg>) -> bool {
        let palette = self.under_palette().is_some();
        let on_top = self.overlays.top().map(|f| f.id.as_str()) == Some(PALETTE);
        match effect {
            // A dialog above the palette has a focus of its own.
            ShellEffect::FocusControl(_)
            | ShellEffect::FocusInColumn(..)
            | ShellEffect::EnterVimField(_)
            | ShellEffect::TypeInField(_) => on_top || !palette,
            ShellEffect::ScrollToTop(id) | ShellEffect::ScrollToEnd(id) => self.holds_area(id),
            ShellEffect::RevealRow(table, ..) => self.holds_area(table),
            ShellEffect::RevealRegion(..) | ShellEffect::AlignRegion(..) if palette => on_top,
            ShellEffect::RevealRegion(name, _) | ShellEffect::AlignRegion(name, _) => {
                let clip = self.bounds_book.region_clip_id(&format!("feedback:{name}"));
                let area = clip.as_deref().and_then(content_scroll_id_from_clip);
                // This update can bring in the region that it names.
                area.map_or(self.mode.awaits_key(), |area| self.holds_area(area))
            }
            // These take away what the key was pressed on, or leave it.
            ShellEffect::SwitchScreen(_)
            | ShellEffect::PushOverlay(..)
            | ShellEffect::ReplaceOverlay(..)
            | ShellEffect::CloseOverlay(_)
            | ShellEffect::SetTableFilter(..)
            | ShellEffect::SetBottomVisible(_) => false,
            ShellEffect::ExpireLocalCommands(_)
            | ShellEffect::ClearSearch
            | ShellEffect::RecordChange
            | ShellEffect::ClearSelection(_)
            | ShellEffect::Unmark(..)
            | ShellEffect::ToggleTheme
            | ShellEffect::Yank(_)
            | ShellEffect::OpenUrl(_)
            | ShellEffect::ActivateWindow
            | ShellEffect::ReadClipboardImage(_)
            | ShellEffect::Status(_) => false,
        }
    }

    /// Whether the focus is in this table or scroll area.
    fn holds_area(&self, id: &str) -> bool {
        let clip = if self.table_scrolls.contains_key(id) {
            format!("clip:table:{id}")
        } else {
            content_clip_id(id)
        };
        if let Some((_, stop)) = self.under_palette() {
            let log = self.log_of(id);
            return log.is_some_and(|log| log.row_key(id, &stop).is_some());
        }
        let inside = |c: &RegisteredControl<A::Msg>| {
            let own = c.scroll_clip.as_deref();
            c.row_table() == Some(id) || self.bounds_book.is_clipped_by(own, &clip)
        };
        self.reading.is_none() && self.focused_control().is_some_and(inside)
    }
}
