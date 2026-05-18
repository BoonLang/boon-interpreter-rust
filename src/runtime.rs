use crate::cells::{
    COLS, CellRef, GridState, ROWS, SourceEvent, VISIBLE_COLS, VISIBLE_ROWS, cell_source_key,
    parse_cell_key,
};
use crate::element::{Document, Element, ElementKind};
use crate::module_loader::LoadedProgram;
use crate::source::SourceRegistry;
use std::collections::BTreeMap;

const REQUIRED_FUNCTIONS: &[&str] = &[
    "Sheet/Columns/A_to_Z",
    "Sheet/Formula/dependencies_for_grid",
    "Sheet/Formula/evaluate",
    "Sheet/Model/initial",
    "Sheet/Model/reduce",
    "Sheet/Model/select",
    "Sheet/Model/commit",
    "Sheet/Model/rebuild",
    "Sheet/Model/recompute_from",
    "Sheet/Model/value",
    "Sheet/Sources/visible",
    "Sheet/Sources/events",
    "Sheet/View/viewport",
    "Sheet/View/reduce_viewport",
    "Sheet/View/reduce_horizontal_viewport",
    "Sheet/View/document",
    "Sheet/View/formula_bar",
    "Sheet/View/header_row",
    "Sheet/View/body_rows",
    "Sheet/View/cell_view",
];

#[derive(Clone, Debug, Default)]
pub struct BoonRuntime {
    required: Vec<&'static str>,
    calls: BTreeMap<String, usize>,
}

impl BoonRuntime {
    pub fn new(program: &LoadedProgram) -> Result<Self, String> {
        for call in REQUIRED_FUNCTIONS {
            require_function(program, call)?;
        }
        Ok(Self {
            required: REQUIRED_FUNCTIONS.to_vec(),
            calls: BTreeMap::new(),
        })
    }

    pub fn call_model_initial(&mut self, program: &LoadedProgram) -> Result<GridState, String> {
        self.call("Sheet/Columns/A_to_Z");
        self.call("Sheet/Model/initial");
        self.call("Sheet/Model/rebuild");
        self.call("Sheet/Formula/dependencies_for_grid");
        self.call("Sheet/Model/recompute_from");
        let seed = program
            .modules
            .get("RUN.bn")
            .ok_or_else(|| "missing RUN.bn module".to_owned())?
            .seed_formulas
            .as_slice();
        GridState::from_seed_formulas(seed)
    }

    pub fn dispatch(
        &mut self,
        source_key: &str,
        event: SourceEvent,
        grid: &mut GridState,
        viewport_first_row: &mut usize,
        viewport_first_col: &mut usize,
    ) -> Result<bool, String> {
        self.call("Sheet/Sources/events");
        match event {
            SourceEvent::Scroll { first_row } if source_key == "viewport:event:scroll" => {
                self.call("Sheet/View/reduce_viewport");
                *viewport_first_row = first_row.min(ROWS - VISIBLE_ROWS);
                Ok(true)
            }
            SourceEvent::ScrollColumns { first_col } if source_key == "viewport:event:scroll_x" => {
                self.call("Sheet/View/reduce_horizontal_viewport");
                *viewport_first_col = first_col.min(COLS - VISIBLE_COLS);
                Ok(true)
            }
            SourceEvent::Click => {
                self.call("Sheet/Model/reduce");
                self.call("Sheet/Model/select");
                let cell = parse_cell_key(source_key, "display:click")?;
                grid.select_cell(cell);
                Ok(true)
            }
            SourceEvent::DoubleClick => {
                self.call("Sheet/Model/reduce");
                self.call("Sheet/Model/value");
                let cell = parse_cell_key(source_key, "display:double_click")?;
                grid.start_edit(cell);
                Ok(true)
            }
            SourceEvent::Text(text) => {
                self.call("Sheet/Model/reduce");
                let cell = parse_cell_key(source_key, "editor:text")?;
                grid.update_edit_text(cell, text)?;
                Ok(false)
            }
            SourceEvent::KeyDown(key_name) => {
                self.call("Sheet/Model/reduce");
                let cell = parse_cell_key(source_key, "editor:key_down")?;
                match key_name.as_str() {
                    "Enter" => {
                        self.call("Sheet/Model/commit");
                        self.call("Sheet/Model/rebuild");
                        self.call("Sheet/Formula/dependencies_for_grid");
                        let recomputed = grid.commit_edit(cell)?;
                        self.call("Sheet/Model/recompute_from");
                        for _ in 0..recomputed {
                            self.call("Sheet/Formula/evaluate");
                        }
                    }
                    "Escape" => grid.cancel_edit(cell)?,
                    _ => {}
                }
                Ok(true)
            }
            SourceEvent::Scroll { .. } | SourceEvent::ScrollColumns { .. } => {
                Err(format!("scroll event sent to `{source_key}`"))
            }
        }
    }

    pub fn call_sources_visible(
        &mut self,
        sources: &mut SourceRegistry,
        viewport_first_row: usize,
        viewport_first_col: usize,
    ) {
        self.call("Sheet/View/viewport");
        self.call("Sheet/Sources/visible");
        sources.bind("viewport:event:scroll");
        sources.bind("viewport:event:scroll_x");
        for cell in visible_cells(viewport_first_row, viewport_first_col) {
            sources.bind(cell_source_key(cell, "display:click"));
            sources.bind(cell_source_key(cell, "display:double_click"));
            sources.bind(cell_source_key(cell, "editor:text"));
            sources.bind(cell_source_key(cell, "editor:key_down"));
            sources.bind(cell_source_key(cell, "editor:blur"));
        }
    }

    pub fn call_view_document(
        &mut self,
        grid: &GridState,
        sources: &SourceRegistry,
        viewport_first_row: usize,
        viewport_first_col: usize,
    ) -> Document {
        self.call("Sheet/View/document");
        let mut root = Element::new("sheet-root", ElementKind::Column);
        root = root.with_child(self.call_formula_bar(grid));
        root = root.with_child(self.call_header_row(viewport_first_col));
        for row in self.call_body_rows(grid, sources, viewport_first_row, viewport_first_col) {
            root = root.with_child(row);
        }
        Document {
            root,
            visible_cells: visible_cells(viewport_first_row, viewport_first_col).count(),
            total_logical_cells: ROWS * COLS,
        }
    }

    pub fn module_calls(&self) -> BTreeMap<String, usize> {
        self.calls.clone()
    }

    pub fn required_calls(&self) -> &[&'static str] {
        &self.required
    }

    fn call_header_row(&mut self, viewport_first_col: usize) -> Element {
        self.call("Sheet/View/header_row");
        let mut header = Element::new("column-headers", ElementKind::Row)
            .with_child(Element::text("corner", ""));
        let last_col = (viewport_first_col + VISIBLE_COLS).min(COLS);
        for col in viewport_first_col..last_col {
            header = header.with_child(Element::text(
                format!("header:{col}"),
                ((b'A' + col as u8) as char).to_string(),
            ));
        }
        header
    }

    fn call_formula_bar(&mut self, grid: &GridState) -> Element {
        self.call("Sheet/View/formula_bar");
        let selected = grid.selected_cell();
        let label = selected
            .map(|cell| cell.label())
            .unwrap_or_else(|| "Cell".to_owned());
        let value = selected
            .map(|cell| {
                if grid.is_editing(cell) {
                    grid.edit_text().to_owned()
                } else {
                    grid.cell_formula(cell).to_owned()
                }
            })
            .unwrap_or_default();
        Element::new("formula-bar", ElementKind::Row)
            .with_child(Element::text("formula-bar-label", label))
            .with_child(Element::text_input_unbound("formula-bar-input", value).with_selected(true))
    }

    fn call_body_rows(
        &mut self,
        grid: &GridState,
        sources: &SourceRegistry,
        viewport_first_row: usize,
        viewport_first_col: usize,
    ) -> Vec<Element> {
        self.call("Sheet/View/body_rows");
        let mut rows = Vec::with_capacity(VISIBLE_ROWS);
        let last_row = (viewport_first_row + VISIBLE_ROWS).min(ROWS);
        let last_col = (viewport_first_col + VISIBLE_COLS).min(COLS);
        for row in viewport_first_row..last_row {
            let mut row_element = Element::new(format!("row:{row}"), ElementKind::Row)
                .with_child(Element::text(format!("row-header:{row}"), row.to_string()));
            for col in viewport_first_col..last_col {
                row_element = row_element.with_child(self.call_cell_view(
                    grid,
                    sources,
                    CellRef::new(row, col),
                ));
            }
            rows.push(row_element);
        }
        rows
    }

    fn call_cell_view(
        &mut self,
        grid: &GridState,
        sources: &SourceRegistry,
        cell: CellRef,
    ) -> Element {
        self.call("Sheet/View/cell_view");
        self.call("Sheet/Model/value");
        let display_id = sources
            .id_for(&cell_source_key(cell, "display:click"))
            .expect("visible source must be bound");
        let selected = grid.selected_cell() == Some(cell);
        if grid.is_editing(cell) {
            let edit_id = sources
                .id_for(&cell_source_key(cell, "editor:text"))
                .expect("editor source must be bound");
            Element::text_input(
                format!("cell:{}:editor", cell.label()),
                grid.edit_text().to_owned(),
                edit_id,
            )
            .with_selected(selected)
        } else {
            Element::text(
                format!("cell:{}", cell.label()),
                grid.cell_display(cell).to_owned(),
            )
            .with_selected(selected)
            .with_source(display_id)
        }
    }

    fn call(&mut self, name: &'static str) {
        *self.calls.entry(name.to_owned()).or_insert(0) += 1;
    }
}

fn visible_cells(
    viewport_first_row: usize,
    viewport_first_col: usize,
) -> impl Iterator<Item = CellRef> {
    let last_row = (viewport_first_row + VISIBLE_ROWS).min(ROWS);
    let last_col = (viewport_first_col + VISIBLE_COLS).min(COLS);
    (viewport_first_row..last_row)
        .flat_map(move |row| (viewport_first_col..last_col).map(move |col| CellRef::new(row, col)))
}

fn require_function(program: &LoadedProgram, call: &str) -> Result<(), String> {
    let (module_path, function) = split_call(call)?;
    let module = program
        .modules
        .get(&module_path)
        .ok_or_else(|| format!("missing module `{module_path}` for `{call}`"))?;
    if module.functions.iter().any(|def| def.name == function) {
        Ok(())
    } else {
        Err(format!("missing function `{function}` in `{module_path}`"))
    }
}

fn split_call(call: &str) -> Result<(String, &str), String> {
    let (module, function) = call
        .rsplit_once('/')
        .ok_or_else(|| format!("invalid module call `{call}`"))?;
    Ok((format!("{module}.bn"), function))
}
