use super::*;

pub(super) const GROUPS: &[(&str, &[&str])] = &[
    (
        "Text",
        &["fg", "fg_alt", "fg_strong", "fg_muted", "fg_on_accent"],
    ),
    (
        "Actions and selection",
        &[
            "accent",
            "accent_strong",
            "secondary",
            "link",
            "link_visited",
            "focus",
            "selection",
            "mark",
            "mark_fg",
        ],
    ),
    ("Status", &["info", "success", "warning", "danger"]),
    (
        "Surfaces",
        &["bg", "bg_sunken", "bg_deep", "surface", "surface_raised"],
    ),
    (
        "Overlays and borders",
        &[
            "overlay",
            "overlay_border",
            "scrim",
            "shadow_overlay",
            "border",
            "border_strong",
        ],
    ),
];

pub(super) fn readable(c: &ColorTokens<Rgba8>, bg: Rgba8) -> Rgba8 {
    let ratio = |ink: Rgba8| ink.contrast_on(bg).unwrap_or_default();
    let best = if ratio(c.fg_strong) >= ratio(c.fg_on_accent) {
        c.fg_strong
    } else {
        c.fg_on_accent
    };
    if ratio(best) >= 4.5 {
        return best;
    }
    // Keep the value legible even on midtones that sit between both theme inks.
    let black = Rgba8 {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    if ratio(black) >= 4.5 {
        black
    } else {
        Rgba8 {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        }
    }
}

fn contrast_row(ui: &UiFrame<Msg>, name: &str, fg: Rgba8, bg: Rgba8, compact: bool) -> El {
    let ratio = fg.contrast_on(bg);
    let value = match ratio {
        Some(r) if (4.495..4.5).contains(&r) => format!("{r:.3}"),
        Some(r) => format!("{r:.2}"),
        None => "—".to_string(),
    };
    let result = match ratio {
        Some(v) if v >= 4.5 => El::status("Pass", SableTone::Success),
        Some(_) => El::status("Low", SableTone::Danger),
        None => El::status("Alpha", SableTone::Neutral),
    };
    let mut cells = vec![El::grow(El::color_sample(fg, bg, name.to_owned()))];
    if !compact {
        cells.push(El::column(88., El::typeset(Code, fg.to_string())));
        cells.push(El::column(88., El::typeset(Code, bg.to_string())));
    }
    cells.push(El::column(62., El::typeset(Code, value)));
    cells.push(El::column(56., result));
    ui.feedback_region(name, El::row(cells))
}

impl Colors {
    pub(super) fn roles(&self, ui: &mut UiFrame<Msg>) -> (El, El) {
        let theme = ui.theme().clone();
        let c = &theme.colors;
        let rows = c.entries();
        let tight = ui.viewport_width() < 610.;
        let copy = rows
            .iter()
            .map(|(name, color)| format!("{name}  {color}"))
            .collect::<Vec<_>>()
            .join("\n");
        let header = El::stack(vec![
            El::spread(
                El::typeset(if tight { Heading } else { Title }, theme.name.to_string()),
                ui.action_button("copy-colors", "Copy colors", None, Msg::Copy(copy)),
            ),
            El::typeset(
                Label,
                format!(
                    "{} theme roles. Translucent colors are shown over the pane.",
                    rows.len()
                ),
            ),
        ]);
        let mut groups = Vec::new();
        for &(heading, names) in GROUPS {
            let tiles = names
                .iter()
                .map(|name| {
                    let token = rows
                        .iter()
                        .find_map(|(role, c)| (role == name).then_some(*c))
                        .expect("theme role");
                    let bg = token.over(c.bg);
                    ui.feedback_region(
                        name,
                        El::spaced_stack(
                            3.,
                            vec![
                                El::typeset(Label, *name),
                                El::color_sample(readable(c, bg), bg, token.to_string()),
                            ],
                        ),
                    )
                })
                .collect();
            groups.push(El::stack(vec![
                El::typeset(Heading, heading),
                El::grid(if tight { 2 } else { 4 }, tiles),
            ]));
        }
        (header, El::spaced_stack(21., groups))
    }

    pub(super) fn contrast(&self, ui: &mut UiFrame<Msg>) -> (El, El) {
        let c = ui.theme().colors.clone();
        let compact = ui.viewport_width() < 595.;
        let name = BASES[self.base].0;
        let base = if ui.viewport_width() < 490. {
            El::spaced_stack(
                4.,
                vec![
                    ui.segmented("base", "Background", name, &BASES[..3], Msg::Base),
                    ui.segmented("base", "Background", name, &BASES[3..], Msg::Base),
                ],
            )
        } else {
            ui.segmented("base", "Background", name, &BASES, Msg::Base)
        };
        let focus = ui.toggle("focus", "Focus tint  (,f)", self.focus, Msg::Focus);
        let title = El::typeset(if compact { Heading } else { Title }, "Text contrast");
        let controls = El::stack(vec![El::spread(title, focus), base]);
        let base_color = match name {
            "card" => c.surface,
            "raised" => c.surface_raised,
            _ => c.bg,
        };
        let behind = if self.focus {
            c.accent.with_alpha(0.08).over(base_color)
        } else {
            base_color
        };
        let bg = match name {
            "marked" => c.accent.with_alpha(0.14).over(behind),
            "range" => c.accent.with_alpha(0.22).over(behind),
            "failure" => c.danger.with_alpha(0.22).over(behind),
            _ => behind,
        };
        let mut headers = vec![El::grow(El::typeset(Caption, "Sample"))];
        if !compact {
            headers.extend([
                El::column(88., El::typeset(Caption, "Text")),
                El::column(88., El::typeset(Caption, "Behind")),
            ]);
        }
        headers.extend([
            El::column(62., El::typeset(Caption, "Ratio")),
            El::column(56., El::typeset(Caption, "4.5 min")),
        ]);
        let badge = c.danger.with_alpha(0.16).over(bg);
        let mut samples = vec![El::row(headers)];
        for (name, ink) in [
            ("Body", c.fg),
            ("Secondary text", c.fg_alt),
            ("Muted", c.fg_muted),
            ("Link", c.link),
            ("Accent", c.accent),
            ("Info", c.info),
            ("Success", c.success),
            ("Warning", c.warning),
            ("Danger", c.danger),
        ] {
            samples.push(contrast_row(ui, name, ink, bg, compact));
        }
        let (ink, fill) = c.badge_pair(SableTone::Danger);
        let label = format!(
            "{}{}   ·   {bg}",
            BASES[self.base].1,
            if self.focus { " + focus" } else { "" }
        );
        let compare=El::stack(vec![
            El::typeset(Heading,"Failed update"),
            El::typeset(Label, label),
            contrast_row(ui,"Failed · tinted",c.danger,badge,compact),
            contrast_row(ui,"Failed · badge",ink,fill,compact),
            ui.feedback_region("contrast-note",El::typeset(Label,
                "Tinted mixes 16% red into the current background. The badge uses a fixed backing so its contrast holds across rows.")),
        ]);
        let content = El::spaced_stack(
            16.,
            vec![
                El::typeset(
                    Label,
                    "Each ratio compares the text with its background. Low pairs fall below 4.5 to 1.",
                ),
                El::stack(samples),
                compare,
            ],
        );
        (controls, content)
    }
}
