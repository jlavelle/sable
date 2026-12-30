#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
//! `sable` — Typed keyboard-first modal GUI framework for GPUI 0.3.0.
//!
//! Application crates depend ONLY on `sable` (no dependency that reaches `gpui` except `sable`)
//! and import `sable::prelude::*`.

pub use sable_core::{core, shell, toast, yank};

pub mod driver;
pub mod framework;
pub mod modal_shell;
pub mod primitives;
mod row_window;
mod scale;
mod scroll_bar;
mod tail;
pub mod target;
pub mod theme;
pub mod vim_input;

#[cfg(any(test, feature = "testkit"))]
mod key_log;
#[cfg(any(test, feature = "testkit"))]
pub mod testkit;

pub use framework::prelude;
pub use modal_shell::BootOptions;
#[cfg(feature = "platform")]
pub use modal_shell::{run_app, run_app_with};

// Compile the public examples as downstream code, without shipping skill text in the library.
#[cfg(doctest)]
mod skill_doctest {
    #[cfg(feature = "platform")]
    #[doc = include_str!("../../../skills/sable/SKILL.md")]
    mod start {}

    #[doc = include_str!("../../../skills/sable/references/keys.md")]
    mod keys {}

    #[doc = include_str!("../../../skills/sable/references/api.md")]
    mod api {}
    #[doc = include_str!("../../../skills/sable/references/app-wide.md")]
    mod app_wide {}
    #[doc = include_str!("../../../skills/sable/references/appearance.md")]
    mod appearance {}
    #[doc = include_str!("../../../skills/sable/references/batch.md")]
    mod batch {}
    #[doc = include_str!("../../../skills/sable/references/collections.md")]
    mod collections {}
    #[doc = include_str!("../../../skills/sable/references/commands.md")]
    mod commands {}
    #[cfg(feature = "testkit")]
    #[doc = include_str!("../../../skills/sable/references/confirm.md")]
    mod confirm {}
    #[doc = include_str!("../../../skills/sable/references/controls.md")]
    mod controls {}
    #[doc = include_str!("../../../skills/sable/references/data.md")]
    mod data {}
    #[doc = include_str!("../../../skills/sable/references/dialogs.md")]
    mod dialogs {}
    #[doc = include_str!("../../../skills/sable/references/list-detail.md")]
    mod list_detail {}
    #[doc = include_str!("../../../skills/sable/references/live-log.md")]
    mod live_log {}
    #[doc = include_str!("../../../skills/sable/references/documents.md")]
    mod documents {}
    #[doc = include_str!("../../../skills/sable/references/editing.md")]
    mod editing {}
    #[doc = include_str!("../../../skills/sable/references/layout.md")]
    mod layout {}
    #[doc = include_str!("../../../skills/sable/references/modes.md")]
    mod modes {}
    #[doc = include_str!("../../../skills/sable/references/settings.md")]
    mod settings {}
    #[doc = include_str!("../../../skills/sable/references/text.md")]
    mod text {}
    #[cfg(feature = "testkit")]
    #[doc = include_str!("../../../skills/sable/references/testing.md")]
    mod testing {}
    #[doc = include_str!("../../../skills/sable/references/toasts.md")]
    mod toasts {}
}
