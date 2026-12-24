use super::*;

impl Surfaces {
    fn specimen(&self, role: SurfaceRole, child: El) -> El {
        El::surface(if self.flat { Pane } else { role }, El::padded(child))
    }

    fn label(&self, ui: &UiFrame<Msg>, title: &str, role: SurfaceRole) -> El {
        let compact = ui.viewport_width() < 360.;
        let name = if self.flat && role != Deep {
            "Fill off".to_owned()
        } else if compact {
            role.token().to_owned()
        } else {
            format!("{}   {}", role.token(), role.color(&ui.theme().colors))
        };
        let style = TypeStyle {
            align: TypeAlign::Right,
            fit: TextFit::End,
            ..TypeStyle::new(Caption)
        };
        El::row(vec![
            El::grow(El::typeset(Label, title)),
            El::column(if compact { 100. } else { 144. }, style.text(name)),
        ])
    }

    fn anatomy_body(&self, ui: &mut UiFrame<Msg>) -> El {
        // At phone widths the explanation above the card wraps. Reserve room
        // for the second and third lines of the announcement while typing.
        let shallow = ui.viewport_width() < 400.
            || ui.viewport_height() < 445.
            || (ui.viewport_width() < 580. && ui.viewport_height() < 520.);
        let split = shallow && ui.viewport_width() >= 580.;
        let short = ui.viewport_height() < 500. || ui.viewport_width() < 580.;
        let pane = ui.feedback_region(
            "pane",
            El::spaced_stack(
                4.,
                vec![
                    if split {
                        El::spaced_stack(
                            2.,
                            vec![El::typeset(Heading, "Workspace pane"), self.role(ui, Pane)],
                        )
                    } else {
                        El::spread(El::typeset(Heading, "Workspace pane"), self.role(ui, Pane))
                    },
                    El::typeset(Body, "A surface is a background shared by related content."),
                ],
            ),
        );
        let path = "Zürich HB   /   Departures   /   IC 108";
        let strip = if split {
            El::spaced_stack(
                4.,
                vec![
                    El::typeset(Label, "Zürich HB   /   IC 108"),
                    if self.flat {
                        El::typeset(Caption, "Fill off")
                    } else {
                        self.role(ui, Sunken)
                    },
                ],
            )
        } else if short {
            self.label(ui, "Zürich HB   /   IC 108", Sunken)
        } else {
            El::spaced_stack(
                3.,
                vec![
                    self.label(ui, "Context strip", Sunken),
                    El::typeset(Label, path),
                ],
            )
        };
        let context = ui.feedback_region("context", self.specimen(Sunken, strip));
        let editor = ui.vim_editor("message", self.message());
        let field = editor.single_line(ui, "Announcement", Msg::Update);
        let message = editor.value();
        let preview = ui.feedback_region(
            "preview",
            self.specimen(
                Raised,
                El::spaced_stack(
                    4.,
                    vec![
                        self.label(ui, "Raised preview", Raised),
                        El::typeset(
                            Body,
                            if message.trim().is_empty() {
                                "No announcement"
                            } else {
                                message
                            },
                        ),
                    ],
                ),
            ),
        );
        let editor = ui.feedback_region(
            "editor",
            self.specimen(
                Card,
                El::spaced_stack(
                    if shallow {
                        3.
                    } else if short {
                        6.
                    } else {
                        12.
                    },
                    vec![
                        self.label(ui, "Announcement card", Card),
                        El::spaced_stack(4., vec![self.label(ui, "Editable text", Deep), field]),
                        preview,
                    ],
                ),
            ),
        );
        let contents = if split {
            El::row(vec![
                El::column(184., El::spaced_stack(12., vec![pane, context])),
                El::grow(editor),
            ])
        } else if shallow {
            El::stack(vec![editor, pane, context])
        } else {
            El::spaced_stack(if short { 4. } else { 12. }, vec![pane, context, editor])
        };
        El::centered(WIDTH - 24., contents)
    }

    pub(super) fn anatomy(&self, nav: El, ui: &mut UiFrame<Msg>) -> El {
        let body = ui.scroll_area("anatomy", |ui| self.anatomy_body(ui));
        let footer = El::spread(
            ui.toggle("fills", "Group backgrounds  (,f)", !self.flat, Msg::Fills),
            ui.styled_action_button(
                "dialog",
                "Open dialog",
                ButtonStyle::Primary,
                None,
                Msg::Dialog,
            ),
        );
        El::padded_fill(El::fill_stack(vec![
            nav,
            El::limited_height(366., body),
            El::centered(WIDTH - 24., footer),
        ]))
    }

    pub(super) fn dialog() -> OverlaySpec<Msg> {
        OverlaySpec::CustomModal(
            CustomModalSpec::new("Floating layer", Msg::Dismiss, |ui| {
                let c = &ui.theme().colors;
                let layers = [
                    ("Dialog", "overlay", c.overlay),
                    ("Edge", "overlay_border", c.overlay_border),
                    ("Shadow", "shadow_overlay", c.shadow_overlay),
                    ("Dimmed pane", "scrim", c.scrim),
                ];
                let mut content = vec![];
                for (label, name, color) in layers {
                    content.push(El::spread(
                        El::typeset(Label, label),
                        El::typeset(Caption, format!("{name}   {color}")),
                    ));
                }
                ui.feedback_region(
                    "dialog-layers",
                    El::spaced_stack(if ui.viewport_height() < 280. { 4. } else { 8. }, content),
                )
            })
            .width_px(456.),
        )
    }
}
