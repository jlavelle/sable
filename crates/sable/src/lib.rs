#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
//! `sable` — Typed keyboard-first modal GUI framework for GPUI 0.3.0.
//!
//! Application crates depend ONLY on `sable` (no dependency that reaches `gpui` except `sable`)
//! and import `sable::prelude::*`.

pub use sable_core::{core, shell, yank};

pub mod driver;
pub mod framework;
pub mod modal_shell;
pub mod primitives;
pub mod target;
pub mod theme;
pub mod vim_input;

#[cfg(any(test, feature = "testkit"))]
pub mod testkit;

pub use framework::prelude;
pub use modal_shell::BootOptions;
#[cfg(feature = "platform")]
pub use modal_shell::{run_app, run_app_with};

/// Compile-tests the worked `ModalApp` screen inside `skills/sable/SKILL.md` on `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../../skills/sable/SKILL.md")]
mod skill_doctest {}
