//! UI-agnostic core of latexpad: compiling, grammar checking and SyncTeX.
//! The Tauri frontend only deals with state and messages; nothing here depends
//! on a GUI toolkit.

pub mod compiler;
pub mod latex_lint;
pub mod project;
pub mod search;
pub mod synctex;

pub use compiler::{CompileOutput, EngineKind};
pub use latex_lint::Diagnostic;
pub use project::DocEntry;
pub use search::SearchHit;
pub use synctex::{ForwardHit, ReverseHit, SyncTeX};
