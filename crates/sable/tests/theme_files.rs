use std::{fs, path::PathBuf};

use sable::{
    BootOptions,
    theme::{COLOR_TOKENS, Rgba8, ThemeMode, ThemeSet, load_theme_dir},
};
use serde_json::{Map, Value, json};

fn theme_file(name: &str, appearance: &str, bg: &str) -> String {
    let mut colors: Map<String, Value> = COLOR_TOKENS
        .iter()
        .map(|token| ((*token).to_owned(), json!("#808080")))
        .collect();
    colors.insert("bg".to_owned(), json!(bg));
    json!({ "name": name, "appearance": appearance, "colors": colors }).to_string()
}

fn scratch_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sable-{label}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn theme_dir_registers_json_files_and_reports_broken_ones() {
    let dir = scratch_dir("theme-dir");
    fs::write(
        dir.join("valid.json"),
        theme_file("acme-light", "light", "#ffffff"),
    )
    .unwrap();
    fs::write(dir.join("broken.json"), "{").unwrap();
    fs::write(
        dir.join("notes.txt"),
        theme_file("globex-dark", "dark", "#000000"),
    )
    .unwrap();

    let mut set = ThemeSet::builtin();
    let skipped = load_theme_dir(&mut set, &dir);
    fs::remove_dir_all(&dir).unwrap();

    assert!(set.get("acme-light").is_some());
    assert!(set.get("globex-dark").is_none());
    let skipped: Vec<_> = skipped.iter().map(|(path, _)| path.file_name()).collect();
    assert_eq!(skipped, [Some("broken.json".as_ref())]);
    assert!(load_theme_dir(&mut set, &dir).is_empty());
}

#[test]
fn launch_loads_theme_dirs_in_order_then_the_mode_then_the_named_theme() {
    let root = scratch_dir("launch-themes");
    let (first, second) = (root.join("first"), root.join("second"));
    for (dir, bg) in [(&first, "#101010"), (&second, "#202020")] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("acme.json"), theme_file("acme-dark", "dark", bg)).unwrap();
    }
    let mut opts = BootOptions::from_args("acme");
    opts.theme_dirs = vec![first, second];
    opts.theme_mode = Some(ThemeMode::Light);

    opts.theme = Some("acme-dark".to_owned());
    let (set, warnings) = opts.load_themes();
    let shown = set.active(None);
    assert_eq!(shown.name.as_str(), "acme-dark");
    assert_eq!(
        shown.colors.bg,
        Rgba8 {
            r: 0x20,
            g: 0x20,
            b: 0x20,
            a: 0xff
        }
    );
    assert!(warnings.is_empty());

    opts.theme = Some("globex-dark".to_owned());
    let (set, warnings) = opts.load_themes();
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(set.active(None).name.as_str(), "nebula-light");
    assert_eq!(warnings.len(), 1);
}
