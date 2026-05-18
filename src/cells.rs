use crate::SeedFormula;
use crate::element::Document;
use crate::expression::{self, Expression};
use crate::module_loader::{LoadedProgram, ModuleLoader};
use crate::runtime::BoonRuntime;
use crate::source::{SourceId, SourceRegistry};
use petgraph::algo::toposort;
use petgraph::graphmap::DiGraphMap;
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

pub const ROWS: usize = 100;
pub const COLS: usize = 26;
pub const VISIBLE_ROWS: usize = 20;
pub const VISIBLE_COLS: usize = 12;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CellRef {
    pub row: usize,
    pub col: usize,
}

impl CellRef {
    pub fn new(row: usize, col: usize) -> Self {
        Self { row, col }
    }

    pub fn index(self) -> usize {
        self.row * COLS + self.col
    }

    pub fn label(self) -> String {
        format!("{}{}", (b'A' + self.col as u8) as char, self.row)
    }

    pub fn parse_label(label: &str) -> Result<Self, String> {
        let mut letters = String::new();
        let mut digits = String::new();
        for ch in label.chars() {
            if ch.is_ascii_alphabetic() && digits.is_empty() {
                letters.push(ch.to_ascii_uppercase());
            } else if ch.is_ascii_digit() {
                digits.push(ch);
            } else {
                return Err(format!("invalid cell label `{label}`"));
            }
        }
        if letters.len() != 1 || digits.is_empty() {
            return Err(format!("invalid cell label `{label}`"));
        }
        let col = (letters.as_bytes()[0] - b'A') as usize;
        let row = digits
            .parse::<usize>()
            .map_err(|_| format!("invalid cell row in `{label}`"))?;
        if row >= ROWS || col >= COLS {
            return Err(format!("cell label `{label}` is outside the 7GUIs grid"));
        }
        Ok(Self::new(row, col))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SourceEvent {
    Click,
    DoubleClick,
    Text(String),
    KeyDown(String),
    Scroll { first_row: usize },
    ScrollColumns { first_col: usize },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Cell {
    formula_text: String,
    display: String,
    parsed: Result<Expression, String>,
    deps: SmallVec<[CellRef; 8]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GridState {
    cells: Vec<Cell>,
    reverse_deps: Vec<SmallVec<[CellRef; 8]>>,
    selected: Option<CellRef>,
    editing: Option<CellRef>,
    edit_text: String,
    pub last_recomputed_cells: usize,
    pub last_rendered_elements: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InteractionReport {
    pub source_hash: u64,
    pub host_schema_hash: u64,
    pub program_build_count: usize,
    pub module_cache_hits: usize,
    pub module_cache_misses: usize,
    pub source_count: usize,
    pub visible_cells: usize,
    pub total_logical_cells: usize,
    pub last_recomputed_cells: usize,
    pub last_rendered_elements: usize,
    pub module_calls: BTreeMap<String, usize>,
    pub source_ids: Vec<crate::source::SourceSnapshot>,
    pub selected_cell: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AppSession {
    pub program: LoadedProgram,
    pub runtime: BoonRuntime,
    pub sources: SourceRegistry,
    pub grid: GridState,
    pub viewport_first_row: usize,
    pub viewport_first_col: usize,
    bound_viewport: Option<(usize, usize)>,
    pub program_build_count: usize,
}

impl AppSession {
    pub fn load_examples() -> miette::Result<Self> {
        let root = PathBuf::from("examples/cells");
        let mut loader = ModuleLoader::new(root);
        let program = loader.load_program("RUN.bn").map_err(|errors| {
            let text = errors
                .into_iter()
                .map(|error| format!("{}:{}: {}", error.path, error.line, error.message))
                .collect::<Vec<_>>()
                .join("\n");
            miette::miette!("{text}")
        })?;
        let mut runtime = BoonRuntime::new(&program).map_err(|error| miette::miette!("{error}"))?;
        let grid = runtime
            .call_model_initial(&program)
            .map_err(|error| miette::miette!("{error}"))?;
        let mut session = Self {
            program,
            runtime,
            sources: SourceRegistry::new(),
            grid,
            viewport_first_row: 0,
            viewport_first_col: 0,
            bound_viewport: None,
            program_build_count: 1,
        };
        session.bind_visible_sources();
        Ok(session)
    }

    pub fn dispatch_by_key(&mut self, key: &str, event: SourceEvent) -> miette::Result<()> {
        let id = self
            .sources
            .id_for(key)
            .ok_or_else(|| miette::miette!("unknown source key `{key}`"))?;
        let generation = self.sources.generation(id).unwrap_or(0);
        self.dispatch(id, generation, event)
            .map_err(|error| miette::miette!("{error}"))
    }

    pub fn dispatch(
        &mut self,
        id: SourceId,
        generation: u64,
        event: SourceEvent,
    ) -> Result<(), String> {
        self.sources.validate_event(id, generation)?;
        let key = self
            .sources
            .key_for(id)
            .ok_or_else(|| "unknown source id".to_owned())?
            .to_owned();
        let should_rebind = self.runtime.dispatch(
            &key,
            event,
            &mut self.grid,
            &mut self.viewport_first_row,
            &mut self.viewport_first_col,
        )?;
        if should_rebind {
            self.bind_visible_sources();
        }
        Ok(())
    }

    pub fn render_document(&mut self) -> Document {
        self.bind_visible_sources();
        let doc = self.runtime.call_view_document(
            &self.grid,
            &self.sources,
            self.viewport_first_row,
            self.viewport_first_col,
        );
        self.grid.last_rendered_elements = doc.root.count();
        doc
    }

    pub fn cell_text(&self, row: usize, col: usize) -> String {
        self.grid.cell_display(CellRef::new(row, col)).to_owned()
    }

    pub fn selected_cell(&self) -> Option<CellRef> {
        self.grid.selected_cell()
    }

    pub fn editing_cell(&self) -> Option<CellRef> {
        self.grid.editing_cell()
    }

    pub fn selected_formula_text(&self) -> String {
        self.selected_cell()
            .map(|cell| self.grid.cell_formula(cell).to_owned())
            .unwrap_or_default()
    }

    pub fn formula_text(&self, cell: CellRef) -> String {
        self.grid.cell_formula(cell).to_owned()
    }

    pub fn select_cell(&mut self, cell: CellRef) -> miette::Result<()> {
        self.dispatch_by_key(&cell_source_key(cell, "display:click"), SourceEvent::Click)
    }

    pub fn begin_edit_cell(&mut self, cell: CellRef) -> miette::Result<()> {
        self.select_cell(cell)?;
        self.dispatch_by_key(
            &cell_source_key(cell, "display:double_click"),
            SourceEvent::DoubleClick,
        )
    }

    pub fn update_editing_text(&mut self, cell: CellRef, text: String) -> miette::Result<()> {
        self.dispatch_by_key(
            &cell_source_key(cell, "editor:text"),
            SourceEvent::Text(text),
        )
    }

    pub fn commit_editing_cell(&mut self, cell: CellRef) -> miette::Result<()> {
        self.dispatch_by_key(
            &cell_source_key(cell, "editor:key_down"),
            SourceEvent::KeyDown("Enter".to_owned()),
        )
    }

    pub fn cancel_editing_cell(&mut self, cell: CellRef) -> miette::Result<()> {
        self.dispatch_by_key(
            &cell_source_key(cell, "editor:key_down"),
            SourceEvent::KeyDown("Escape".to_owned()),
        )
    }

    pub fn commit_formula(&mut self, cell: CellRef, text: String) -> miette::Result<()> {
        self.begin_edit_cell(cell)?;
        self.update_editing_text(cell, text)?;
        self.commit_editing_cell(cell)
    }

    pub fn report(&mut self) -> InteractionReport {
        let doc = self.render_document();
        InteractionReport {
            source_hash: self.program.source_hash,
            host_schema_hash: 0x50_4c_59_5f_47_45_4e_45,
            program_build_count: self.program_build_count,
            module_cache_hits: self.program.module_cache_hits,
            module_cache_misses: self.program.module_cache_misses,
            source_count: self.sources.len(),
            visible_cells: doc.visible_cells,
            total_logical_cells: doc.total_logical_cells,
            last_recomputed_cells: self.grid.last_recomputed_cells,
            last_rendered_elements: self.grid.last_rendered_elements,
            module_calls: self.runtime.module_calls(),
            source_ids: self.sources.snapshots(),
            selected_cell: self.selected_cell().map(CellRef::label),
        }
    }

    fn bind_visible_sources(&mut self) {
        let viewport = (self.viewport_first_row, self.viewport_first_col);
        if self.bound_viewport == Some(viewport) {
            return;
        }
        self.runtime.call_sources_visible(
            &mut self.sources,
            self.viewport_first_row,
            self.viewport_first_col,
        );
        self.bound_viewport = Some(viewport);
    }
}

impl GridState {
    pub fn from_seed_formulas(seed: &[SeedFormula]) -> Result<Self, String> {
        let mut model = Self::empty();
        let mut changed = Vec::with_capacity(seed.len());
        for item in seed {
            let cell = CellRef::parse_label(&item.cell)
                .map_err(|error| format!("{}:{}: {error}", item.cell, item.line))?;
            model.set_formula(cell, &item.formula)?;
            changed.push(cell);
        }
        model.rebuild_reverse_deps();
        model.recompute_closure(&changed);
        model.last_recomputed_cells = 0;
        Ok(model)
    }

    fn empty() -> Self {
        let mut cells = vec![
            Cell {
                formula_text: String::new(),
                display: String::new(),
                parsed: Ok(Expression::Text(String::new())),
                deps: SmallVec::new(),
            };
            ROWS * COLS
        ];
        for row in 0..ROWS {
            for col in 0..COLS {
                let cell = CellRef::new(row, col);
                cells[cell.index()] = Cell::from_text("");
            }
        }
        Self {
            cells,
            reverse_deps: vec![SmallVec::new(); ROWS * COLS],
            selected: None,
            editing: None,
            edit_text: String::new(),
            last_recomputed_cells: 0,
            last_rendered_elements: 0,
        }
    }

    pub(crate) fn start_edit(&mut self, cell: CellRef) {
        self.selected = Some(cell);
        self.editing = Some(cell);
        self.edit_text = self.cells[cell.index()].formula_text.clone();
    }

    pub(crate) fn select_cell(&mut self, cell: CellRef) {
        self.selected = Some(cell);
    }

    pub(crate) fn update_edit_text(&mut self, cell: CellRef, text: String) -> Result<(), String> {
        if self.editing != Some(cell) {
            return Err(format!("cell {} is not being edited", cell.label()));
        }
        self.edit_text = text;
        Ok(())
    }

    pub(crate) fn commit_edit(&mut self, cell: CellRef) -> Result<usize, String> {
        if self.editing != Some(cell) {
            return Err(format!("cell {} is not being edited", cell.label()));
        }
        let text = self.edit_text.clone();
        self.set_formula(cell, &text)?;
        self.rebuild_reverse_deps();
        self.recompute_closure(&[cell]);
        self.editing = None;
        self.edit_text.clear();
        Ok(self.last_recomputed_cells)
    }

    pub(crate) fn cancel_edit(&mut self, cell: CellRef) -> Result<(), String> {
        if self.editing != Some(cell) {
            return Err(format!("cell {} is not being edited", cell.label()));
        }
        self.editing = None;
        self.edit_text.clear();
        Ok(())
    }

    pub fn cell_display(&self, cell: CellRef) -> &str {
        &self.cells[cell.index()].display
    }

    pub fn cell_formula(&self, cell: CellRef) -> &str {
        &self.cells[cell.index()].formula_text
    }

    pub(crate) fn selected_cell(&self) -> Option<CellRef> {
        self.selected
    }

    pub(crate) fn editing_cell(&self) -> Option<CellRef> {
        self.editing
    }

    pub(crate) fn edit_text(&self) -> &str {
        &self.edit_text
    }

    pub(crate) fn is_editing(&self, cell: CellRef) -> bool {
        self.editing == Some(cell)
    }

    fn set_formula(&mut self, cell: CellRef, text: &str) -> Result<(), String> {
        self.cells[cell.index()] = Cell::from_text(text);
        Ok(())
    }

    fn rebuild_reverse_deps(&mut self) {
        self.reverse_deps = vec![SmallVec::new(); ROWS * COLS];
        for row in 0..ROWS {
            for col in 0..COLS {
                let cell = CellRef::new(row, col);
                for dep in self.cells[cell.index()].deps.clone() {
                    if dep.row < ROWS && dep.col < COLS {
                        self.reverse_deps[dep.index()].push(cell);
                    }
                }
            }
        }
    }

    fn recompute_closure(&mut self, changed: &[CellRef]) {
        let mut dirty = FxHashSet::default();
        let mut stack: Vec<CellRef> = changed.to_vec();
        while let Some(cell) = stack.pop() {
            if dirty.insert(cell) {
                for next in &self.reverse_deps[cell.index()] {
                    stack.push(*next);
                }
            }
        }

        let mut graph = DiGraphMap::<CellRef, ()>::new();
        for cell in &dirty {
            graph.add_node(*cell);
        }
        for cell in &dirty {
            for dep in &self.cells[cell.index()].deps {
                if dirty.contains(dep) {
                    graph.add_edge(*dep, *cell, ());
                }
            }
        }
        let order = toposort(&graph, None).unwrap_or_else(|_| {
            let mut fallback: Vec<CellRef> = dirty.iter().copied().collect();
            fallback.sort();
            fallback
        });
        self.last_recomputed_cells = order.len();
        for cell in order {
            let mut visiting = FxHashSet::default();
            let result = self.eval_cell(cell, &mut visiting);
            self.cells[cell.index()].display = match result {
                Ok(value) => format_number(value),
                Err(error) => format!("#{error}"),
            };
        }
    }

    fn eval_cell(&self, cell: CellRef, visiting: &mut FxHashSet<CellRef>) -> Result<f64, String> {
        expression::evaluate_cell(
            cell,
            |cell| {
                self.cells[cell.index()]
                    .parsed
                    .as_ref()
                    .cloned()
                    .map_err(|error| error.clone())
            },
            visiting,
        )
    }
}

impl Cell {
    fn from_text(text: &str) -> Self {
        let parsed = expression::parse_value(text);
        let deps = parsed
            .as_ref()
            .map(expression::dependencies)
            .unwrap_or_else(|_| SmallVec::new());
        let display = match &parsed {
            Ok(Expression::Number(value)) => format_number(*value),
            Ok(Expression::Text(value)) => value.clone(),
            Ok(_) => String::new(),
            Err(error) => format!("#{error}"),
        };
        Self {
            formula_text: text.to_owned(),
            display,
            parsed,
            deps,
        }
    }
}

fn format_number(value: f64) -> String {
    if value.fract().abs() < f64::EPSILON {
        format!("{}", value as i64)
    } else {
        format!("{value:.4}")
    }
}

pub(crate) fn cell_source_key(cell: CellRef, suffix: &str) -> String {
    format!("cell:{}:{}:{suffix}", cell.row, cell.col)
}

pub(crate) fn parse_cell_key(key: &str, suffix: &str) -> Result<CellRef, String> {
    let prefix = "cell:";
    let rest = key
        .strip_prefix(prefix)
        .ok_or_else(|| format!("expected cell source key, got `{key}`"))?;
    let expected_suffix = format!(":{suffix}");
    let rest = rest
        .strip_suffix(&expected_suffix)
        .ok_or_else(|| format!("expected `{suffix}` source key, got `{key}`"))?;
    let mut parts = rest.split(':');
    let row = parts
        .next()
        .ok_or_else(|| "missing row".to_owned())?
        .parse::<usize>()
        .map_err(|_| "bad row".to_owned())?;
    let col = parts
        .next()
        .ok_or_else(|| "missing column".to_owned())?
        .parse::<usize>()
        .map_err(|_| "bad column".to_owned())?;
    Ok(CellRef::new(row, col))
}

pub fn run_warm_benchmark(iterations: usize) -> miette::Result<(InteractionReport, Vec<u128>)> {
    let mut session = AppSession::load_examples()?;
    let mut timings = Vec::with_capacity(iterations);
    for index in 0..iterations {
        let value = (index % 100).to_string();
        let start = Instant::now();
        session.dispatch_by_key("cell:0:0:display:double_click", SourceEvent::DoubleClick)?;
        session.dispatch_by_key("cell:0:0:editor:text", SourceEvent::Text(value))?;
        session.dispatch_by_key(
            "cell:0:0:editor:key_down",
            SourceEvent::KeyDown("Enter".to_owned()),
        )?;
        let _ = session.render_document();
        timings.push(start.elapsed().as_micros());
    }
    Ok((session.report(), timings))
}

pub fn percentile(values: &[u128], percentile: f64) -> u128 {
    let mut values = values.to_vec();
    values.sort_unstable();
    let index = ((values.len().saturating_sub(1)) as f64 * percentile).round() as usize;
    values[index]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn formula_updates_dependency_closure() {
        let seed = vec![
            SeedFormula {
                cell: "A0".to_owned(),
                formula: "1".to_owned(),
                line: 1,
            },
            SeedFormula {
                cell: "A1".to_owned(),
                formula: "2".to_owned(),
                line: 2,
            },
            SeedFormula {
                cell: "A2".to_owned(),
                formula: "=A0 + A1".to_owned(),
                line: 3,
            },
            SeedFormula {
                cell: "B0".to_owned(),
                formula: "=sum(A0:A2)".to_owned(),
                line: 4,
            },
        ];
        let mut model = GridState::from_seed_formulas(&seed).unwrap();
        model.start_edit(CellRef::new(0, 0));
        model
            .update_edit_text(CellRef::new(0, 0), "10".to_owned())
            .unwrap();
        let recomputed = model.commit_edit(CellRef::new(0, 0)).unwrap();
        assert_eq!(model.cell_display(CellRef::new(0, 0)), "10");
        assert_eq!(model.cell_display(CellRef::new(2, 0)), "12");
        assert_eq!(model.cell_display(CellRef::new(0, 1)), "24");
        assert_eq!(recomputed, 3);
    }

    #[test]
    fn source_identity_survives_scroll() {
        let mut session = AppSession::load_examples().unwrap();
        let before = session
            .sources
            .id_for("cell:10:0:display:double_click")
            .unwrap();
        session
            .dispatch_by_key(
                "viewport:event:scroll",
                SourceEvent::Scroll { first_row: 10 },
            )
            .unwrap();
        session
            .dispatch_by_key(
                "viewport:event:scroll",
                SourceEvent::Scroll { first_row: 0 },
            )
            .unwrap();
        let after = session
            .sources
            .id_for("cell:10:0:display:double_click")
            .unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn stale_generation_is_rejected() {
        let session = AppSession::load_examples().unwrap();
        let id = session
            .sources
            .id_for("cell:0:0:display:double_click")
            .unwrap();
        let mut session = session;
        assert!(session.dispatch(id, 999, SourceEvent::DoubleClick).is_err());
    }

    #[test]
    fn cell_refs_order() {
        assert_eq!(CellRef::new(12, 2).label(), "C12");
        assert_eq!(CellRef::new(0, 25).label(), "Z0");
    }

    #[test]
    fn ordering_is_stable() {
        assert_eq!(CellRef::new(0, 1).cmp(&CellRef::new(1, 0)), Ordering::Less);
    }
}
