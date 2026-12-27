//! The keys that change a value in place: `cc`, `dd`, `p`, `Ctrl+a`,
//! `Ctrl+x` and `.`, and the step of `u` that puts a value back.

use super::*;

const NOT_TEXT: &str = "Not a field or an editable cell";
const TO_A_CELL: &str = "Press w to reach a cell you can edit";

/// The last change, which `.` makes again on the focused control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Repeat {
    Flip,
    Retype(String),
    Empty,
    Delete,
    Paste(usize),
    Step(isize),
}

enum Setter<Msg> {
    Text(Rc<dyn Fn(String) -> Msg>),
    /// Each option's control and message, in the order they are drawn.
    Options(Vec<(String, ShellOrAppMsg<Msg>)>),
}

/// A value on screen and the app's way to store another.
pub(super) struct Editable<Msg> {
    pub(super) place: Place,
    label: String,
    pub(super) value: String,
    scope: ChangeScope,
    setter: Setter<Msg>,
}

impl<Msg: Clone> Editable<Msg> {
    fn message(&self, value: &str) -> Option<ShellOrAppMsg<Msg>> {
        match &self.setter {
            Setter::Text(commit) => Some(ShellOrAppMsg::App(commit(value.to_owned()))),
            Setter::Options(options) => {
                let mut options = options.iter();
                let found = options.find(|(id, _)| id == value)?;
                Some(found.1.clone())
            }
        }
    }

    fn is_text(&self) -> bool {
        matches!(self.setter, Setter::Text(_))
    }
}

pub(super) enum Restored {
    Done,
    /// The value is already back, so an older change is next.
    AlreadyBack,
    /// The status says why the value stays as it is.
    Refused,
}

impl<A: ModalApp> ModalShell<A> {
    pub(super) fn editable(
        &self,
        ctrl: &RegisteredControl<A::Msg>,
        part: RowPart,
    ) -> Option<Editable<A::Msg>> {
        let scope = match self.overlays.top() {
            Some(top) if ctrl.pane == PaneId::Overlay => top.spec.scope,
            _ => ChangeScope::Page(self.current_screen_spec().slug),
        };
        let place = |control: &str, column| Place {
            control: control.to_owned(),
            column,
        };
        let mut found = if let Some(option) = &ctrl.option {
            let options = self
                .active_controls()
                .filter_map(|c| Some((c, c.option.as_ref()?)))
                .filter(|(_, other)| other.group == option.group);
            let mut value = String::new();
            let mut messages = Vec::new();
            for (c, option) in options {
                let id = c.id.as_str();
                if option.selected {
                    id.clone_into(&mut value);
                }
                let app = c.on_activate.clone().map(ShellOrAppMsg::App);
                messages.push((id.to_owned(), app.or_else(|| self.confirm_choice(id))?));
            }
            Editable {
                place: place(&option.group, None),
                label: "This choice".into(),
                value,
                scope,
                setter: Setter::Options(messages),
            }
        } else if let Some((value, commit)) = &ctrl.field_edit {
            Editable {
                place: place(ctrl.id.as_str(), None),
                label: ctrl.label.clone(),
                value: value.clone(),
                scope,
                setter: Setter::Text(commit.clone()),
            }
        } else {
            let (value, commit) = ctrl.cell_edit(part)?;
            Editable {
                place: place(ctrl.id.as_str(), part.column()),
                label: ctrl.label.clone(),
                value,
                scope,
                setter: Setter::Text(commit),
            }
        };
        if let Some((_, value)) = self.unsettled.as_ref().filter(|(p, _)| *p == found.place) {
            found.value.clone_from(value);
        }
        Some(found)
    }

    pub(super) fn focused_editable(&self) -> Option<Editable<A::Msg>> {
        self.editable(self.focused_control()?, self.part)
    }

    fn editable_at(&self, place: &Place) -> Option<Editable<A::Msg>> {
        let ctrl = self.active_controls().find(|c| match &c.option {
            Some(option) => option.group == place.control,
            None => c.id.as_str() == place.control,
        })?;
        self.editable(ctrl, place.column.map_or(RowPart::Whole, RowPart::Cell))
    }

    pub(super) fn is_out_of_sight(&self, place: &Place) -> bool {
        self.editable_at(place).is_none() && self.may_be_undrawn(&place.control)
    }

    /// Send a value to the app and record how to take it back.
    pub(super) fn store(&mut self, to: Editable<A::Msg>, value: String, cx: &mut Context<Self>) {
        let Some(msg) = to.message(&value) else {
            return;
        };
        if self.send_value(msg, cx) {
            self.history.record(to.scope, Change::App);
        } else if to.value != value && (to.is_text() || !to.value.is_empty()) {
            let change = Change::Value {
                place: to.place.clone(),
                before: to.value,
                after: value.clone(),
            };
            self.history.record(to.scope, change);
            self.unsettled = Some((to.place, value));
        }
    }

    fn send_value(&mut self, msg: ShellOrAppMsg<A::Msg>, cx: &mut Context<Self>) -> bool {
        match msg {
            ShellOrAppMsg::App(msg) => self.replay_app_msg(msg, cx),
            other => {
                self.dispatch_shell_or_app(other, cx);
                false
            }
        }
    }

    /// The app may have stored something else than it was sent.
    pub(super) fn settle_value(&mut self) {
        if let Some((place, _)) = self.unsettled.take()
            && let Some(now) = self.editable_at(&place)
        {
            self.history.settle_value(&place, &now.value);
        }
    }

    pub(super) fn restore_value(
        &mut self,
        place: &Place,
        from: &str,
        to: &str,
        cx: &mut Context<Self>,
    ) -> Restored {
        let Some(target) = self.editable_at(place) else {
            self.set_status("The changed field is no longer here · Left as it is".into());
            return Restored::Refused;
        };
        if target.value == to {
            return Restored::AlreadyBack;
        }
        let msg = target.message(to).filter(|_| target.value == from);
        let Some(msg) = msg else {
            self.set_status(format!(
                "{} has changed since · Left as it is",
                target.label
            ));
            return Restored::Refused;
        };
        self.set_status(String::new());
        let id = if target.is_text() { &place.control } else { to };
        let part = place.column.map_or(RowPart::Whole, RowPart::Cell);
        self.set_focus_id(part.id_in(id), cx);
        self.replace_shown(place, to, cx);
        self.unsettled = Some((place.clone(), to.to_owned()));
        self.send_value(msg, cx);
        Restored::Done
    }

    fn replace_shown(&self, place: &Place, value: &str, cx: &mut Context<Self>) {
        if place.column.is_none()
            && let Some(field) = self.active_fields().get(&place.control)
        {
            field.update(cx, |field, _| field.replace_value(value));
        }
    }

    fn refuse_text(&mut self) {
        let row = self
            .focused_control()
            .is_some_and(|c| c.parts().iter().any(|part| c.cell_edit(*part).is_some()));
        self.set_status(if row { TO_A_CELL } else { NOT_TEXT }.into());
    }

    fn focused_text(&mut self) -> Option<Editable<A::Msg>> {
        let found = self.focused_editable().filter(Editable::is_text);
        if found.is_none() {
            self.refuse_text();
        }
        found
    }

    /// `cc`
    pub(super) fn retype(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.focused_text() else {
            return;
        };
        if target.place.column.is_some() {
            self.enter_inline_cell_edit(None, cx);
        } else {
            self.enter_vim_field(None, cx);
        }
        let Some(editor) = self.active_vim_entity() else {
            return;
        };
        let submode = editor.update(cx, |field, _| {
            field.clear_and_type();
            field.submode()
        });
        self.mode = ModalMode::VimEdit { submode };
        self.retyping = true;
    }

    /// `dd` on a field.
    pub(super) fn empty_field(&mut self, cx: &mut Context<Self>) {
        self.replace_text(String::new(), Repeat::Empty, cx);
    }

    fn replace_text(&mut self, value: String, change: Repeat, cx: &mut Context<Self>) {
        let Some(target) = self.focused_text() else {
            return;
        };
        self.set_status(String::new());
        self.replace_shown(&target.place, &value, cx);
        self.last_change = Some(change);
        self.store(target, value, cx);
    }

    /// Change the focused text with a command of its editor. A cell has no
    /// editor of its own while it is only shown.
    fn edit_text(
        &mut self,
        change: Repeat,
        unchanged: &str,
        edit: impl FnOnce(&mut VimInputState) -> String,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.focused_text() else {
            return;
        };
        let editor = if target.place.column.is_some() {
            self.cell_editor
                .update(cx, |cell, _| cell.set_value(&target.value));
            self.cell_editor.clone()
        } else if let Some(field) = self.active_vim_entity() {
            field
        } else {
            return;
        };
        let value = editor.update(cx, |field, _| edit(field));
        if value == target.value {
            self.set_status(unchanged.into());
            return;
        }
        self.set_status(String::new());
        self.last_change = Some(change);
        self.store(target, value, cx);
    }

    /// `p`
    pub(super) fn paste(&mut self, times: usize, cx: &mut Context<Self>) {
        let text = read_unnamed_register(&self.register_store).unwrap_or_default();
        self.edit_text(
            Repeat::Paste(times),
            "Nothing copied yet",
            |field| field.paste(&text, times),
            cx,
        );
    }

    /// `Ctrl+a` and `Ctrl+x`
    pub(super) fn step_value(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(target) = self.focused_editable() else {
            self.set_status("No number or choice here to step".into());
            return;
        };
        let Setter::Options(options) = &target.setter else {
            let none = "No number at or after the cursor";
            return self.edit_text(Repeat::Step(by), none, |field| field.step_number(by), cx);
        };
        let at = |id: &str| options.iter().position(|(other, _)| other == id);
        let next = match at(&target.value) {
            Some(now) => now.saturating_add_signed(by).min(options.len() - 1),
            None => at(&self.focused_id).unwrap_or_default(),
        };
        let next = options[next].0.clone();
        if next == target.value {
            let end = if by < 0 { "first" } else { "last" };
            self.set_status(format!("Already the {end} option"));
        } else {
            self.set_status(String::new());
        }
        self.last_change = Some(Repeat::Step(by));
        self.set_focus_id(next.clone(), cx);
        if next != target.value {
            self.store(target, next, cx);
        }
    }

    /// `.`
    pub(super) fn repeat_change(&mut self, times: Option<usize>, cx: &mut Context<Self>) {
        let Some(change) = self.last_change.clone() else {
            self.set_status("Nothing to repeat yet".into());
            return;
        };
        match change {
            Repeat::Flip => {
                let turns = |c: &RegisteredControl<A::Msg>| c.kind == TargetKind::Toggle;
                if self.focused_control().is_some_and(turns) || self.focused_row().is_some() {
                    self.toggle_mark_or_control(cx);
                } else {
                    self.set_status("Nothing here to flip".into());
                }
            }
            Repeat::Retype(text) => self.replace_text(text.clone(), Repeat::Retype(text), cx),
            Repeat::Empty if self.on_field() => self.empty_field(cx),
            Repeat::Empty => self.set_status("Not a field".into()),
            Repeat::Delete if self.on_field() => self.refuse_delete(false),
            Repeat::Delete => self.delete_focused(cx),
            Repeat::Paste(n) => self.paste(times.unwrap_or(n), cx),
            Repeat::Step(by) => {
                let by = times.map_or(by, |n| n as isize * by.signum());
                self.step_value(by, cx);
            }
        }
    }

    /// Remember what an edit did, for `.`.
    pub(super) fn note_typed(&mut self, target: &Editable<A::Msg>, value: &str) {
        if std::mem::take(&mut self.retyping) {
            self.last_change = Some(Repeat::Retype(value.to_owned()));
        } else if target.value != value {
            self.last_change = None;
        }
    }
}
