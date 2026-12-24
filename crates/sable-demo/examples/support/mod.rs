//! Use the same font files in each independently runnable example.
pub fn run<A: sable::prelude::ModalApp>(app: A, id: &'static str) {
    let mut opts = sable::BootOptions::from_args(id);
    // The Nix shell supplies static faces. An empty override exercises system fallback.
    let lato = std::env::var_os("SABLE_EXAMPLE_LATO")
        .or_else(|| option_env!("SABLE_EXAMPLE_LATO").map(Into::into));
    if let Some(dir) = lato.filter(|path| !path.is_empty()) {
        let dir = std::path::PathBuf::from(dir);
        opts.font_files = ["Regular", "Italic", "Medium", "Semibold", "Bold"]
            .map(|name| dir.join(format!("Lato-{name}.ttf")))
            .into();
        opts.font_sans = Some("Lato".into());
    }
    sable::run_app_with(app, opts);
}
