use proptest::prelude::*;
use sable_core::theme::{
    Appearance, COLOR_TOKENS, ColorTokens, HexColorError, Rgba8, Theme, ThemeError, ThemeMode,
    ThemeName, ThemeSet,
};
use serde_json::{Map, Value, json};

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Rgba8 {
    Rgba8 { r, g, b, a }
}

fn definition(palette: Value, overrides: &[(&str, &str)]) -> String {
    let mut colors: Map<String, Value> = COLOR_TOKENS
        .iter()
        .map(|token| ((*token).to_owned(), json!("#000000")))
        .collect();
    for (token, color) in overrides {
        colors.insert((*token).to_owned(), json!(color));
    }
    json!({ "name": "acme-dark", "appearance": "dark", "palette": palette, "colors": colors })
        .to_string()
}

proptest! {
    #[test]
    fn prop_long_hex_parses_channels_in_order(
        r in any::<u8>(), g in any::<u8>(), b in any::<u8>(), a in any::<u8>(),
        with_alpha in any::<bool>(), upper in any::<bool>(),
    ) {
        let digits = if with_alpha {
            format!("{r:02x}{g:02x}{b:02x}{a:02x}")
        } else {
            format!("{r:02x}{g:02x}{b:02x}")
        };
        let digits = if upper { digits.to_uppercase() } else { digits };
        let expected = rgba(r, g, b, if with_alpha { a } else { 0xff });
        prop_assert_eq!(format!("#{digits}").parse::<Rgba8>(), Ok(expected));
    }
}

#[test]
fn short_hex_repeats_each_digit() {
    assert_eq!("#f80".parse(), Ok(rgba(0xff, 0x88, 0x00, 0xff)));
    assert_eq!("#f80c".parse(), Ok(rgba(0xff, 0x88, 0x00, 0xcc)));
}

#[test]
fn malformed_hex_is_rejected() {
    for s in [
        "",
        "#",
        "d292d0",
        "#d292d",
        "#d292d0f",
        "#d292d0f0f",
        "#g29200",
        "#+12345",
    ] {
        assert_eq!(
            s.parse::<Rgba8>(),
            Err(HexColorError(s.to_owned())),
            "{s:?}"
        );
    }
}

#[test]
fn theme_names_are_single_typeable_words() {
    for ok in ["nebula-dark", "acme_2.light"] {
        assert!(ok.parse::<ThemeName>().is_ok(), "{ok:?}");
    }
    for bad in ["", "nebula dark", "caf\u{e9}", "a/b"] {
        assert!(bad.parse::<ThemeName>().is_err(), "{bad:?}");
    }
}

#[test]
fn colors_resolve_through_the_palette_or_as_literals() {
    let json = definition(
        json!({ "ink": "#102030", "glass": "#40506080" }),
        &[
            ("accent", "ink"),
            ("scrim", "glass"),
            ("danger", "#a0b0c0d0"),
        ],
    );
    let theme = Theme::from_json(&json).unwrap();
    assert_eq!(theme.colors.accent, rgba(0x10, 0x20, 0x30, 0xff));
    assert_eq!(theme.colors.scrim, rgba(0x40, 0x50, 0x60, 0x80));
    assert_eq!(theme.colors.danger, rgba(0xa0, 0xb0, 0xc0, 0xd0));
    assert_eq!(theme.colors.bg, rgba(0, 0, 0, 0xff));
}

#[test]
fn an_unknown_palette_name_is_reported_with_its_token() {
    let json = definition(json!({ "ink": "#102030" }), &[("focus", "inc")]);
    match Theme::from_json(&json) {
        Err(ThemeError::UnknownPaletteColor { token, name }) => {
            assert_eq!((token, name.as_str()), ("focus", "inc"));
        }
        other => panic!("expected UnknownPaletteColor, got {other:?}"),
    }
}

#[test]
fn a_misspelled_or_missing_token_is_rejected() {
    let mut misspelled: Value = serde_json::from_str(&definition(json!({}), &[])).unwrap();
    misspelled["colors"]["acent"] = json!("#000000");
    let mut missing = misspelled.clone();
    missing["colors"].as_object_mut().unwrap().remove("acent");
    missing["colors"].as_object_mut().unwrap().remove("accent");
    for doc in [misspelled, missing] {
        assert!(matches!(
            Theme::from_json(&doc.to_string()),
            Err(ThemeError::Json(_))
        ));
    }
}

#[test]
fn builtin_set_pairs_nebula_dark_with_nebula_light() {
    let mut set = ThemeSet::builtin();
    let shown = |set: &ThemeSet| {
        let t = set.active(None);
        (t.name.as_str().to_owned(), t.appearance)
    };
    assert_eq!(shown(&set), ("nebula-dark".to_owned(), Appearance::Dark));
    set.set_mode(ThemeMode::Light);
    assert_eq!(shown(&set), ("nebula-light".to_owned(), Appearance::Light));
}

#[derive(Clone, Debug)]
enum Op {
    Insert {
        name: &'static str,
        appearance: Appearance,
        bg: u8,
    },
    Select(&'static str),
    SetMode(ThemeMode),
    Toggle(Option<Appearance>),
}

const NAMES: [&str; 4] = ["nebula-dark", "nebula-light", "acme", "globex"];

fn appearance() -> impl Strategy<Value = Appearance> {
    prop_oneof![Just(Appearance::Dark), Just(Appearance::Light)]
}

fn op() -> impl Strategy<Value = Op> {
    let name = prop::sample::select(NAMES.to_vec());
    prop_oneof![
        (name.clone(), appearance(), any::<u8>()).prop_map(|(name, appearance, bg)| Op::Insert {
            name,
            appearance,
            bg
        }),
        name.prop_map(Op::Select),
        prop_oneof![
            Just(ThemeMode::Dark),
            Just(ThemeMode::Light),
            Just(ThemeMode::System)
        ]
        .prop_map(Op::SetMode),
        proptest::option::of(appearance()).prop_map(Op::Toggle),
    ]
}

fn variant(template: &ColorTokens<Rgba8>, name: &str, appearance: Appearance, bg: u8) -> Theme {
    let mut colors = template.clone();
    colors.bg = rgba(bg, bg, bg, 0xff);
    Theme {
        name: name.parse().unwrap(),
        appearance,
        colors,
    }
}

fn shown_in(set: &ThemeSet, mode: ThemeMode) -> Theme {
    let mut set = set.clone();
    set.set_mode(mode);
    set.active(None).clone()
}

proptest! {
    #[test]
    fn prop_theme_set_keeps_slots_coherent(
        ops in prop::collection::vec(op(), 1..40),
        system in proptest::option::of(appearance()),
    ) {
        let mut set = ThemeSet::builtin();
        let template = set.active(None).colors.clone();
        for op in ops {
            let before = set.clone();
            match op {
                Op::Insert { name, appearance, bg } => {
                    let theme = variant(&template, name, appearance, bg);
                    let conflicts = before.get(name).is_some_and(|t| t.appearance != appearance);
                    let result = set.insert(theme.clone());
                    if conflicts {
                        let rejected = matches!(result, Err(ThemeError::AppearanceChanged { .. }));
                        prop_assert!(rejected, "insert must reject a changed appearance");
                        prop_assert_eq!(&set, &before);
                    } else {
                        prop_assert!(result.is_ok());
                        prop_assert_eq!(set.get(name), Some(&theme));
                    }
                }
                Op::Select(name) => {
                    let found = set.select(name).cloned();
                    prop_assert_eq!(found.is_some(), before.get(name).is_some());
                    if found.is_some() {
                        prop_assert_eq!(set.active(system).name.as_str(), name);
                    } else {
                        prop_assert_eq!(&set, &before);
                    }
                }
                Op::SetMode(mode) => set.set_mode(mode),
                Op::Toggle(sys) => {
                    set.toggle(sys);
                    prop_assert_eq!(
                        set.active(sys).appearance,
                        before.active(sys).appearance.opposite()
                    );
                    set.toggle(sys);
                    prop_assert_eq!(set.active(sys), before.active(sys));
                    set.toggle(sys);
                }
            }
            for (mode, appearance) in [(ThemeMode::Dark, Appearance::Dark), (ThemeMode::Light, Appearance::Light)] {
                let shown = shown_in(&set, mode);
                prop_assert_eq!(shown.appearance, appearance);
                prop_assert_eq!(set.get(shown.name.as_str()), Some(&shown));
            }
        }
    }
}

#[test]
fn translucent_colors_are_resolved_before_contrast() {
    let black: Rgba8 = "#000".parse().unwrap();
    let white: Rgba8 = "#fff".parse().unwrap();
    assert_eq!(black.contrast_on(white), Some(21.));
    assert_eq!(black.contrast_on(white.with_alpha(0.5)), None);
    let half = black.with_alpha(0.5);
    assert_eq!(half.to_string(), "#00000080");
    assert_eq!(half.over(white).to_string(), "#7f7f7f");
    assert_eq!(half.over(white.with_alpha(0.5)).to_string(), "#555555c0");
    assert_eq!(half.contrast_on(white), half.over(white).contrast_on(white));
    assert_eq!(black.with_alpha(0.).over(white), white);
    assert_eq!(white.with_alpha(0.).contrast_on(black), Some(1.));
}

#[test]
fn badge_pairs_and_focused_rows_work_in_both_builtin_themes() {
    use sable_core::yank::SableTone::*;
    let themes = ThemeSet::builtin();
    for theme in themes.iter() {
        let c = &theme.colors;
        for (name, value) in c.entries() {
            assert_eq!(value.to_string().parse::<Rgba8>().unwrap(), value, "{name}");
        }
        for tone in [Neutral, Accent, Info, Success, Warning, Danger] {
            let (ink, fill) = c.badge_pair(tone);
            assert_eq!(fill.a, 255);
            assert!(
                ink.contrast_on(fill).unwrap() >= 4.5,
                "{} {tone:?}",
                theme.name
            );
        }
        assert!(
            c.dialog_field().contrast_on(c.overlay).unwrap() >= 1.1,
            "{}",
            theme.name
        );
        assert!(
            c.fg_alt.contrast_on(c.overlay).unwrap() >= 4.5,
            "{}",
            theme.name
        );
        let behind = c.accent.with_alpha(0.08).over(c.bg);
        for (tint, alpha) in [(c.accent, 0.14), (c.accent, 0.22), (c.danger, 0.22)] {
            let row = tint.with_alpha(alpha).over(behind);
            for fg in [c.fg, c.fg_strong] {
                assert!(
                    fg.contrast_on(row).unwrap() >= 4.5,
                    "{} {fg} on {row}",
                    theme.name
                );
            }
            assert!(
                c.focus.contrast_on(row).unwrap() >= 3.0,
                "{} on {row}",
                theme.name
            );
        }
    }
    let c = &themes.get("nebula-light").unwrap().colors;
    let ratio = c.accent.contrast_on(c.surface).unwrap();
    assert!(ratio < 4.5);
    assert_eq!(format!("{ratio:.2}"), "4.50");
}
