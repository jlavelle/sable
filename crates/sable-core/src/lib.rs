//! Pure headless modal GUI algebra for `sable`:
//! - 2D spatial navigation (`spatial_neighbor_with_want`, `spatial_neighbor_in_pane`)
//! - 2D-anchored stable hint labels (`HintSession`)
//! - Exhaustive typed `ShellCmd` single source of truth & leader tree (`leader_entries`)
//! - Generic `LayerStack<Id, Spec>`, `SplitLayout`, `SelectionSet`, dynamic Ex completion
//! - Canonical yank types (`YankPayload`, `ModalItem`, `ControlId`)
//! - Declarative color themes and their dark/light selection (`ThemeSet`)

pub mod core;
pub mod history;
pub mod shell;
pub mod theme;
pub mod toast;
pub mod yank;
