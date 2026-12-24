//! Follow a command by ID in the current bar. A gesture already in progress
//! keeps its original payload even if the command starts targeting a new job.
use super::*;
use crate::target::{probe_clipped_target, probe_scroll_bounds};

impl<A: ModalApp> ModalShell<A> {
    pub(super) fn is_bar_control(&self, id: &str) -> bool {
        self.overlays.is_empty()
            && self.command_bars.iter().any(|b| {
                (b.id == id && !b.hidden().is_empty())
                    || b.commands[..b.split].iter().any(|cmd| cmd.id == id)
            })
    }

    pub(super) fn open_command_menu(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(bar) = self.command_bars.iter_mut().find(|b| b.id == id) else {
            return false;
        };
        let Some(initial) = bar.destination().map(str::to_owned) else {
            return false;
        };
        // The menu now owns focus. A later Escape belongs to More, even
        // after choosing a different item and opening a second dialog.
        bar.parked = None;
        self.push_internal_overlay(
            OverlayId::new(format!("menu:{id}")),
            ActiveOverlaySpec::CommandMenu {
                bar: id.into(),
                initial,
            },
            cx,
        );
        true
    }

    pub(super) fn activate_menu_item(
        &mut self,
        id: &str,
        message: Option<A::Msg>,
        cx: &mut Context<Self>,
    ) {
        if let Some(bar) = self.command_bars.iter_mut().find(|b| b.id == id)
            && let Some(msg) = bar
                .hidden()
                .iter()
                .find(|c| c.id == self.focused_id)
                .map(|cmd| message.unwrap_or_else(|| cmd.msg.clone()))
        {
            bar.parked = Some(self.focused_id.clone());
            self.accept_top_overlay(ShellOrAppMsg::App(msg), cx);
        }
    }

    pub(super) fn reconcile_command_bars(&mut self, mut bars: Vec<CommandBar<A::Msg>>) -> bool {
        let mut refresh = false;
        if let Some(top) = self.overlays.top()
            && let ActiveOverlaySpec::CommandMenu { bar, .. } = &top.spec.spec
        {
            let source = bars.iter().find(|b| b.id == *bar);
            let index = |b: &CommandBar<A::Msg>| {
                b.hidden().iter().position(|cmd| cmd.id == self.focused_id)
            };
            if let Some(next) = source.and_then(index) {
                if Some(next)
                    != self
                        .command_bars
                        .iter()
                        .find(|b| b.id == *bar)
                        .and_then(index)
                {
                    // Reordering can move an item off-screen without changing
                    // scroll extent. Keep its ID rather than its row number.
                    self.focus_restored = true;
                    top.spec.panel_scroll.scroll_to_item(next);
                }
            } else {
                // Resize moves the same gesture onto the bar. In particular,
                // Enter still finishes a pending search before it can act.
                let mut saved = top.saved_focus.clone();
                if let Some(origin) = self.search_origin_focus.as_mut() {
                    let mut next = saved.clone();
                    if source.is_some_and(|b| b.commands.iter().any(|c| c.id == origin.target_id)) {
                        next.target_id = origin.target_id.clone();
                    }
                    *origin = next;
                }
                if source.is_some_and(|b| b.commands.iter().any(|c| c.id == self.focused_id)) {
                    saved.target_id = self.focused_id.clone();
                }
                self.overlays.pop();
                self.restore_focus(saved);
                refresh = true;
            }
        }
        for bar in &mut bars {
            let previous = self.command_bars.iter().find(|prev| prev.id == bar.id);
            if !self.overlays.is_empty() {
                bar.parked = previous.and_then(|b| b.parked.clone());
                continue;
            }
            if let Some(request) = self.pending_focus.as_mut()
                && request.layer.is_none()
                && bar.contains_hidden(&request.id)
            {
                bar.parked = Some(std::mem::replace(&mut request.id, bar.id.clone()));
            } else if bar.contains_hidden(&self.focused_id) {
                bar.parked = Some(std::mem::replace(&mut self.focused_id, bar.id.clone()));
                refresh = true;
            } else if bar.id == self.focused_id
                && let Some(prev) = previous
            {
                if let Some(parked) = &prev.parked
                    && bar.contains_hidden(parked)
                {
                    bar.parked = Some(parked.clone());
                } else if let Some(button) = prev
                    .parked
                    .as_deref()
                    .or_else(|| prev.destination().filter(|_| bar.hidden().is_empty()))
                    .filter(|id| bar.commands.iter().any(|cmd| cmd.id == *id))
                {
                    self.focused_id = button.into();
                    refresh = true;
                }
            }
        }
        self.command_bars = bars;
        refresh
    }

    pub(super) fn command_menu_panel(
        &self,
        bar: &CommandBar<A::Msg>,
        scroll: &ScrollHandle,
        view: &Entity<Self>,
        clip: &str,
        cx: &App,
    ) -> AnyElement {
        let book = &self.bounds_book;
        let viewport = book.viewport();
        let trigger = book.get(&bar.id).unwrap_or(viewport);
        let width = (viewport.w - 16.).clamp(0., 196.);
        let left = (trigger.right() - width).clamp(8., (viewport.w - width - 8.).max(8.));
        let below = viewport.h - trigger.bottom() - 12.;
        let above = trigger.y - 12.;
        let up = below < 36. * bar.hidden().len() as f32 && above > below;
        let max_height = (if up { above } else { below }).max(0.);
        let colors = &cx.theme().colors;
        let mut items = div()
            .id("sable-menu-items")
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .gap(px(2.));
        for cmd in bar.hidden() {
            let id = cmd.id.clone();
            let origin = bar.id.clone();
            let host = view.clone();
            let row = div()
                .id(SableButton::press_id(&id, &cmd.label))
                .w_full()
                .rounded(px(4.))
                .px(px(10.))
                .py(px(6.))
                .text_size(px(13.))
                .text_color(if cmd.style == ButtonStyle::Danger {
                    colors.danger
                } else {
                    colors.fg_strong
                })
                .cursor_pointer()
                .hover(|el| el.bg(colors.surface_raised))
                .child(cmd.label.clone())
                .on_click(move |event, _, cx| {
                    cx.stop_propagation();
                    if event.click_count() > 1 {
                        return;
                    }
                    host.update(cx, |s, cx| {
                        let same_menu = s.overlays.top().is_some_and(|top| {
                            matches!(&top.spec.spec, ActiveOverlaySpec::CommandMenu { bar, .. } if *bar == origin)
                        });
                        if same_menu && s.active_controls().any(|ctrl| ctrl.id.as_str() == id) {
                            s.activate_pressed(id.clone(), cx);
                        }
                    });
                });
            items = items.child(
                probe_clipped_target(
                    book,
                    &cmd.id,
                    content_clip_id(clip),
                    self.focused_id == cmd.id,
                    false,
                    cx,
                    row,
                )
                .w_full()
                .flex_shrink_0(),
            );
        }
        let list = probe_scroll_bounds(book, content_clip_id(clip), items)
            .min_h_0()
            .w_full()
            .flex()
            .flex_col();
        let panel = div()
            .id("sable-menu-panel")
            .w_full()
            .max_h(px(max_height))
            .p(px(5.))
            .rounded(px(7.))
            .bg(colors.overlay)
            .border(px(1.))
            .border_color(colors.overlay_border)
            .shadow(overlay_shadow(colors.shadow_overlay))
            .flex()
            .flex_col()
            .child(list)
            .on_click(|_, _, cx| cx.stop_propagation());
        let bounds = book.clone();
        let anchor = bar.id.clone();
        let anchored = probe_only(book, "region:overlay", panel)
            .on_children_prepainted(move |_, window, cx| {
                if bounds
                    .get_current_epoch(&anchor)
                    .is_some_and(|r| r != trigger)
                {
                    window.defer(cx, |window, _| window.refresh());
                }
            })
            .absolute()
            .left(px(left))
            .w(px(width));
        if up {
            anchored
                .bottom(px(viewport.h - trigger.y + 4.))
                .into_any_element()
        } else {
            anchored.top(px(trigger.bottom() + 4.)).into_any_element()
        }
    }
}
