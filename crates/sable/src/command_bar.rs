use super::*;

const GAP: f32 = 8.;
const MORE: &str = "More ▾";

/// One action with the same ID and message on the bar and in its More menu.
#[derive(Clone, Debug)]
pub struct BarCommand<Msg> {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) msg: Msg,
    pub(crate) style: ButtonStyle,
    alternate: Option<String>,
}

impl<Msg> BarCommand<Msg> {
    pub fn new(id: impl Into<String>, label: impl Into<String>, msg: Msg) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            msg,
            style: ButtonStyle::Secondary,
            alternate: None,
        }
    }

    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    /// Reserve space for both states of a changing command so adjacent
    /// buttons and the overflow threshold stay still.
    pub fn reserve_label(mut self, alternate: impl Into<String>) -> Self {
        self.alternate = Some(alternate.into());
        self
    }

    fn width(&self, window: &Window, cx: &App) -> f32 {
        let size = |s: &str| self.style.measured_width(s, window, cx);
        size(&self.label).max(self.alternate.as_deref().map_or(0., size))
    }
}

pub(crate) struct CommandBar<Msg> {
    pub id: String,
    pub commands: Vec<BarCommand<Msg>>,
    pub split: usize,
    pub parked: Option<String>,
}

impl<Msg> CommandBar<Msg> {
    pub fn hidden(&self) -> &[BarCommand<Msg>] {
        &self.commands[self.split..]
    }

    pub fn contains_hidden(&self, id: &str) -> bool {
        self.hidden().iter().any(|cmd| cmd.id == id)
    }

    pub fn destination(&self) -> Option<&str> {
        self.parked
            .as_deref()
            .filter(|id| self.contains_hidden(id))
            .or_else(|| self.hidden().first().map(|c| c.id.as_str()))
    }
}

/// Keep a prefix, even when a shorter, lower priority command would also fit.
/// Don't reserve any space for More when the last action fits on its own.
fn visible_count(widths: &[f32], more: f32, available: f32) -> usize {
    let full = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
    if full <= available {
        return widths.len();
    }
    let mut used = more;
    widths
        .iter()
        .take_while(|&&width| {
            used += GAP + width;
            used <= available
        })
        .count()
}

impl<Msg: Clone + 'static> UiFrame<'_, Msg> {
    /// Put screen actions in priority order in a full-width row. Excess actions
    /// move into a keyboard and pointer accessible More menu. Give the trigger
    /// and every command a distinct stable control ID, even at full width.
    /// Rebuild this list from current state to change command availability.
    pub fn command_bar(
        &mut self,
        id: impl Into<String>,
        commands: impl IntoIterator<Item = BarCommand<Msg>>,
    ) -> SableElement {
        let id = id.into();
        if self.active_pane == PaneId::Overlay {
            self.frame_errors.push(FrameError::CommandBarInModal(id));
            return SableElement::empty();
        }
        let commands: Vec<_> = commands.into_iter().collect();
        let probe = format!("bar:{id}");
        let mut width = 0.;
        let mut widths = Vec::new();
        let split = if let (Some(window), Some(env)) = (self.window, &self.env) {
            width = env
                .bounds_book
                .get(&probe)
                .map_or(f32::MAX, |bounds| bounds.w);
            widths = commands
                .iter()
                .map(|cmd| cmd.width(window, env.app_cx))
                .collect();
            visible_count(
                &widths,
                ButtonStyle::Secondary.measured_width(MORE, window, env.app_cx),
                width,
            )
        } else {
            // Structural checks visit every action without needing a window.
            commands.len()
        };
        let mut items: Vec<_> = commands[..split]
            .iter()
            .enumerate()
            .map(|(index, cmd)| {
                let ctrl = self.blank_control(
                    ControlId::new(&cmd.id),
                    cmd.label.clone(),
                    cmd.label.to_lowercase(),
                    YankSpec::action_no_yank(),
                    TargetKind::Action,
                    Some(cmd.msg.clone()),
                );
                let button = self.shell_button_control(ctrl, cmd.style, None);
                if let Some(width) = widths.get(index) {
                    SableElement::column(*width, button)
                } else {
                    button
                }
            })
            .collect();
        if split < commands.len() {
            items.push(self.shell_button(
                ControlId::new(&id),
                MORE.into(),
                TargetKind::Action,
                YankSpec::action_no_yank(),
            ));
        }
        // Reserve the IDs that would otherwise escape duplicate checks until resize.
        for key in commands[split..]
            .iter()
            .map(|cmd| &cmd.id)
            .chain((split == commands.len()).then_some(&id))
        {
            if !self.seen_ids.insert(ControlId::new(key)) {
                self.frame_errors
                    .push(FrameError::DuplicateControlId(key.clone()));
            }
        }
        self.command_bars.push(CommandBar {
            id,
            commands,
            split,
            parked: None,
        });
        let row = SableElement::spaced_row(GAP, items);
        let Some(env) = &self.env else {
            return row;
        };
        let book = env.bounds_book.clone();
        let measured = crate::target::probe_only(&book, probe.clone(), row.into_any())
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .overflow_hidden()
            .on_children_prepainted(move |_, window, cx| {
                if book
                    .get_current_epoch(&probe)
                    .is_some_and(|r| (r.w - width).abs() > 0.5)
                {
                    window.defer(cx, |window, _| window.refresh());
                }
            });
        SableElement::from_any(measured.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_last_button_before_reserving_more() {
        let widths = &[92., 83., 53.];
        for (width, shown) in [(244., 3), (243., 1), (168., 1), (167., 0)] {
            assert_eq!(visible_count(widths, 68., width), shown);
        }
        assert_eq!(visible_count(&[], 68., 0.), 0);
    }
}
