//! UI-agnostic core of latexpad: compiling, grammar checking and SyncTeX.
//! The Tauri frontend only deals with state and messages; nothing here depends
//! on a GUI toolkit.

pub mod archive;
pub mod assets;
pub mod bib;
pub mod compiler;
pub mod export;
pub mod fold;
pub mod latex_lint;
pub mod outline;
pub mod project;
pub mod project_settings;
pub mod replace;
pub mod search;
pub mod synctex;

pub use assets::ImportedAsset;
pub use bib::BibEntry;
pub use compiler::{CompileOptions, CompileOutput, EngineChoice, EngineKind};
pub use export::{ExportOptions, ExportReport};
pub use latex_lint::Diagnostic;
pub use outline::OutlineEntry;
pub use project::DocEntry;
pub use project_settings::ProjectSettings;
pub use replace::ReplaceOutcome;
pub use search::SearchHit;
pub use synctex::{ForwardHit, ReverseHit, SyncTeX};
