//! What each `,` key and each app key after Space is called and does and what each screen says, written
//! while the tests run. `scripts/check-keys` and `scripts/check-wording` read
//! it. Off unless SABLE_KEY_LOG names a directory.
use std::{
    cell::RefCell,
    collections::HashSet,
    fs::{File, OpenOptions},
    io::Write as _,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use sable_core::core::SharedAction;
use serde_json::{Value, json};

use crate::framework::{LeaderKeymap, LocalKeymap, ModalApp, ShellEffect};

struct Log {
    file: File,
    seen: HashSet<String>,
}

fn log() -> Option<&'static Mutex<Log>> {
    static LOG: OnceLock<Option<Mutex<Log>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let dir = PathBuf::from(std::env::var_os("SABLE_KEY_LOG")?);
        let program = std::env::current_exe().expect("test program");
        let program = program.file_stem().expect("program name").display();
        let path = dir.join(format!("{program}-{}.jsonl", std::process::id()));
        let open = OpenOptions::new().create(true).append(true).open(&path);
        let file = open.unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let log = Mutex::new(Log {
            file,
            seen: HashSet::new(),
        });
        for action in SharedAction::ALL {
            let entry = json!({"shared": format!("{action:?}"), "name": action.label(),
                "key": action.key()});
            write(&log, &entry);
        }
        Some(log)
    })
    .as_ref()
}

fn write(log: &Mutex<Log>, entry: &Value) {
    let mut log = log.lock().expect("key log");
    let line = entry.to_string();
    if log.seen.insert(line.clone()) {
        writeln!(log.file, "{line}").expect("write the key log");
    }
}

pub(crate) fn bound<Msg: Clone>(screen: &str, keymap: impl FnOnce() -> LocalKeymap<Msg>) {
    let Some(log) = log() else { return };
    for binding in keymap().entries() {
        let shared = binding.shared.map(|action| format!("{action:?}"));
        let entry = json!({"screen": screen, "key": binding.key, "label": binding.label,
            "action": shared});
        write(log, &entry);
    }
}

pub(crate) fn bound_everywhere<Msg>(keymap: impl FnOnce() -> LeaderKeymap<Msg>) {
    let Some(log) = log() else { return };
    for binding in keymap().entries() {
        let entry = json!({"screen": "every screen", "key": format!("SPC {}", binding.keys),
            "label": binding.label, "action": null});
        write(log, &entry);
    }
}

/// `status` names the keys of the shell as well as what the app reports.
pub(crate) fn said(screen: &str, status: &str, texts: impl FnOnce() -> Vec<String>) {
    let Some(log) = log() else { return };
    write(log, &json!({"screen": screen, "status": status}));
    for text in texts() {
        for line in text.lines().filter(|line| !line.is_empty()) {
            write(log, &json!({"screen": screen, "text": line}));
        }
    }
}

#[derive(Clone, PartialEq)]
enum Effect {
    Theme,
    Focus(String),
    Other,
}

thread_local! {
    static EFFECTS: RefCell<Option<Vec<Effect>>> = const { RefCell::new(None) };
}

pub(crate) fn effect<S, Msg: Clone + 'static>(effect: &ShellEffect<S, Msg>) {
    let kind = match effect {
        ShellEffect::ToggleTheme => Effect::Theme,
        ShellEffect::FocusControl(id)
        | ShellEffect::EnterVimField(id)
        | ShellEffect::TypeInField(id) => Effect::Focus(id.clone()),
        _ => Effect::Other,
    };
    EFFECTS.with_borrow_mut(|effects| {
        if let Some(effects) = effects {
            effects.push(kind);
        }
    });
}

/// One command that ran from its key.
pub(crate) struct Run {
    before: Value,
}

impl Run {
    pub(crate) fn start(app: impl FnOnce() -> Value) -> Option<Self> {
        log()?;
        EFFECTS.set(Some(Vec::new()));
        Some(Self { before: app() })
    }

    /// `field` is the one that `gi` would type in.
    pub(crate) fn finish<A: ModalApp>(
        self,
        screen: &str,
        key: char,
        label: &str,
        app: &A,
        field: Option<String>,
    ) {
        let effects = EFFECTS.take().unwrap_or_default();
        let repeats = match effects.as_slice() {
            _ if app.observe() != self.before => None,
            [Effect::Theme] => Some("SPC t t"),
            [Effect::Focus(id)] if field.as_ref() == Some(id) => Some("gi"),
            _ => None,
        };
        if let Some(log) = log() {
            let entry = json!({"screen": screen, "key": key, "label": label, "repeats": repeats});
            write(log, &entry);
        }
    }
}
