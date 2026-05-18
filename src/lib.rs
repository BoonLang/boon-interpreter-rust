mod cells;
mod element;
mod expression;
mod module_loader;
mod parser;
pub mod ply_surface;
mod runtime;
mod source;

pub mod verify;

pub use cells::{AppSession, COLS, CellRef, ROWS, SourceEvent, VISIBLE_COLS, VISIBLE_ROWS};
pub use element::{Document, Element, ElementKind};
pub use module_loader::{LoadedProgram, ModuleLoader};
pub use parser::{BoonModule, Diagnostic, FunctionDef, SeedFormula, parse_module};
pub use ply_surface::{PlyEvidence, evaluate_ply_headless};
pub use source::{SourceId, SourceRegistry, SourceSnapshot};
