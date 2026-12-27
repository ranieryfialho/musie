//! Casos de uso compartilhados pelo terminal e pela interface gráfica.

mod export;
mod library;
mod separation;

pub use export::{ExportOptions, export};
pub use library::{Imported, Library, Origin, Tools};
pub use separation::{Outcome, separate};
