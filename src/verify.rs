use crate::cells::{
    AppSession, SourceEvent, VISIBLE_COLS, VISIBLE_ROWS, percentile, run_warm_benchmark,
};
use crate::module_loader::ModuleLoader;
use crate::parser::parse_module;
use crate::ply_surface::evaluate_ply_headless;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerificationReport {
    pub ok: bool,
    pub parser: serde_json::Value,
    pub modules: serde_json::Value,
    pub sources: serde_json::Value,
    pub cells: serde_json::Value,
    pub performance: serde_json::Value,
}

pub fn run_all(report_dir: &Path) -> miette::Result<VerificationReport> {
    fs::create_dir_all(report_dir).map_err(|error| miette::miette!("{error}"))?;
    let parser = verify_parser()?;
    let modules = verify_modules(report_dir)?;
    let sources = verify_sources()?;
    let cells = verify_cells()?;
    let performance = verify_performance()?;
    let report = VerificationReport {
        ok: true,
        parser,
        modules,
        sources,
        cells,
        performance,
    };
    write_json(report_dir.join("success.json"), &report)?;
    Ok(report)
}

fn verify_parser() -> miette::Result<serde_json::Value> {
    let accepted = parse_module("ok.bn", "source: [event: [press: SOURCE]]").is_ok();
    let rejected = [
        "LINK",
        "x |> LINK { y }",
        "x |> SOURCE",
        "x |> SOURCE { y }",
    ]
    .into_iter()
    .map(|code| parse_module("bad.bn", code).is_err())
    .collect::<Vec<_>>();
    ensure(accepted, "canonical SOURCE record was rejected")?;
    ensure(
        rejected.iter().all(|value| *value),
        "legacy source syntax was accepted",
    )?;
    Ok(json!({
        "accepted_source_record": accepted,
        "legacy_rejections": rejected,
    }))
}

fn verify_modules(report_dir: &Path) -> miette::Result<serde_json::Value> {
    let mut loader = ModuleLoader::new("examples/cells");
    let program = loader.load_program("RUN.bn").map_err(format_diagnostics)?;
    let cached = loader.load_program("RUN.bn").map_err(format_diagnostics)?;
    for required in [
        "RUN.bn",
        "Sheet/Model.bn",
        "Sheet/View.bn",
        "Sheet/Sources.bn",
        "Sheet/Formula.bn",
        "Sheet/Columns.bn",
    ] {
        ensure(
            program.modules.contains_key(required),
            &format!("missing module `{required}`"),
        )?;
    }
    for required in [
        "Sheet/Model/initial",
        "Sheet/Model/reduce",
        "Sheet/View/document",
        "Sheet/Sources/visible",
        "Sheet/Formula/evaluate",
    ] {
        let (module_path, function) = required
            .rsplit_once('/')
            .map(|(module, function)| (format!("{module}.bn"), function))
            .ok_or_else(|| miette::miette!("bad required call `{required}`"))?;
        let module = program
            .modules
            .get(&module_path)
            .ok_or_else(|| miette::miette!("missing module `{module_path}`"))?;
        ensure(
            module.functions.iter().any(|def| def.name == function),
            &format!("missing function `{function}` in `{module_path}`"),
        )?;
    }
    ensure(
        cached.module_cache_hits >= program.modules.len(),
        "module cache was not reused on second load",
    )?;
    let missing_function_rejected = verify_missing_function_rejection(report_dir)?;
    Ok(json!({
        "source_hash": program.source_hash,
        "module_count": program.modules.len(),
        "module_cache_hits": cached.module_cache_hits,
        "module_cache_misses": cached.module_cache_misses,
        "modules": program.modules.keys().collect::<Vec<_>>(),
        "missing_function_rejected": missing_function_rejected,
    }))
}

fn verify_sources() -> miette::Result<serde_json::Value> {
    let mut session = AppSession::load_examples()?;
    let before = session
        .sources
        .id_for("cell:10:0:display:double_click")
        .ok_or_else(|| miette::miette!("missing source before scroll"))?;
    session.dispatch_by_key(
        "viewport:event:scroll",
        SourceEvent::Scroll { first_row: 10 },
    )?;
    session.dispatch_by_key(
        "viewport:event:scroll",
        SourceEvent::Scroll { first_row: 0 },
    )?;
    let after = session
        .sources
        .id_for("cell:10:0:display:double_click")
        .ok_or_else(|| miette::miette!("missing source after scroll"))?;
    ensure(before == after, "source identity changed after scroll")?;

    let stale = session
        .dispatch(before, 999, SourceEvent::DoubleClick)
        .is_err();
    let unknown = session
        .dispatch_by_key(
            "cell:999:999:display:double_click",
            SourceEvent::DoubleClick,
        )
        .is_err();
    let duplicate =
        crate::SourceRegistry::validate_unique_keys(["source:a", "source:b", "source:a"]).is_err();
    ensure(stale, "stale generation accepted")?;
    ensure(unknown, "unknown source accepted")?;
    ensure(duplicate, "duplicate source key accepted")?;
    Ok(json!({
        "source_count": session.sources.len(),
        "stable_source_id": format!("{:?}", before),
        "stale_generation_rejected": stale,
        "unknown_source_rejected": unknown,
        "unbound_source_rejected": unknown,
        "duplicate_source_rejected": duplicate,
        "sample_keys": session.sources.keys().into_iter().take(8).collect::<Vec<_>>(),
        "source_ids": session.sources.snapshots(),
    }))
}

fn verify_cells() -> miette::Result<serde_json::Value> {
    let mut session = AppSession::load_examples()?;
    let initial_a0 = session.cell_text(0, 0);
    let initial_a2 = session.cell_text(2, 0);
    let initial_b0 = session.cell_text(0, 1);

    session.select_cell(crate::CellRef::new(0, 0))?;
    ensure(
        session.selected_cell() == Some(crate::CellRef::new(0, 0)),
        "mouse-style cell selection did not select A0",
    )?;
    ensure(
        session.selected_formula_text() == "1",
        "formula bar did not expose the selected cell formula",
    )?;

    session.dispatch_by_key("cell:0:0:display:double_click", SourceEvent::DoubleClick)?;
    session.dispatch_by_key("cell:0:0:editor:text", SourceEvent::Text("10".to_owned()))?;
    session.dispatch_by_key(
        "cell:0:0:editor:key_down",
        SourceEvent::KeyDown("Enter".to_owned()),
    )?;
    let report = session.report();
    let ply = evaluate_ply_headless(&session.render_document());
    ensure(session.cell_text(0, 0) == "10", "A0 did not update")?;
    ensure(
        session.cell_text(2, 0) == "12",
        "dependent A2 did not update",
    )?;
    ensure(
        session.cell_text(0, 1) == "24",
        "range sum B0 did not update",
    )?;
    ensure(
        report.last_recomputed_cells == 3,
        "recompute count did not match dependency closure",
    )?;
    ensure(
        report.visible_cells < report.total_logical_cells,
        "view rendered every logical cell",
    )?;
    for required_call in [
        "Sheet/Model/reduce",
        "Sheet/Model/select",
        "Sheet/Model/commit",
        "Sheet/Model/recompute_from",
        "Sheet/Formula/evaluate",
        "Sheet/View/document",
        "Sheet/Sources/visible",
    ] {
        ensure(
            report.module_calls.get(required_call).copied().unwrap_or(0) > 0,
            &format!("module function `{required_call}` was not executed"),
        )?;
    }

    session.dispatch_by_key("cell:0:2:display:double_click", SourceEvent::DoubleClick)?;
    session.dispatch_by_key(
        "cell:0:2:editor:text",
        SourceEvent::Text("=C0 + 1".to_owned()),
    )?;
    session.dispatch_by_key(
        "cell:0:2:editor:key_down",
        SourceEvent::KeyDown("Enter".to_owned()),
    )?;
    ensure(
        session.cell_text(0, 2).starts_with("#CYCLE"),
        "cycle did not produce stable error",
    )?;

    session.dispatch_by_key("cell:0:3:display:double_click", SourceEvent::DoubleClick)?;
    session.dispatch_by_key(
        "cell:0:3:editor:text",
        SourceEvent::Text("=(A0 + A1) * 2".to_owned()),
    )?;
    session.dispatch_by_key(
        "cell:0:3:editor:key_down",
        SourceEvent::KeyDown("Enter".to_owned()),
    )?;
    ensure(
        session.cell_text(0, 3) == "24",
        "parenthesized arithmetic formula did not evaluate",
    )?;

    session.dispatch_by_key("cell:0:4:display:double_click", SourceEvent::DoubleClick)?;
    session.dispatch_by_key(
        "cell:0:4:editor:text",
        SourceEvent::Text("=A0 + (".to_owned()),
    )?;
    session.dispatch_by_key(
        "cell:0:4:editor:key_down",
        SourceEvent::KeyDown("Enter".to_owned()),
    )?;
    ensure(
        session.cell_text(0, 4).starts_with("#PARSE"),
        "invalid formula did not produce stable parse error",
    )?;

    session.dispatch_by_key(
        "viewport:event:scroll",
        SourceEvent::Scroll { first_row: 80 },
    )?;
    session.dispatch_by_key(
        "viewport:event:scroll_x",
        SourceEvent::ScrollColumns { first_col: 14 },
    )?;
    let scrolled = session.render_document();
    ensure(
        scrolled.visible_cells == VISIBLE_ROWS * VISIBLE_COLS,
        "scroll changed visible cell count",
    )?;
    ensure(
        session
            .sources
            .id_for("cell:99:25:display:double_click")
            .is_some(),
        "scroll did not bind bottom-right visible source",
    )?;

    let mut dependency_session = AppSession::load_examples()?;
    dependency_session.commit_formula(crate::CellRef::new(0, 1), "=sum(A0:A3)".to_owned())?;
    dependency_session.commit_formula(crate::CellRef::new(3, 0), "15".to_owned())?;
    ensure(
        dependency_session.cell_text(0, 1) == "21",
        "edited sum range did not recompute when A3 changed",
    )?;

    Ok(json!({
        "initial": {"A0": initial_a0, "A2": initial_a2, "B0": initial_b0},
        "selection": {"selected_cell": "A0", "formula_bar": "1"},
        "after_edit": {"A0": session.cell_text(0, 0), "A2": session.cell_text(2, 0), "B0": session.cell_text(0, 1), "C0": session.cell_text(0, 2), "D0": session.cell_text(0, 3), "E0": session.cell_text(0, 4)},
        "scrolled": {"first_row": 80, "first_col": 14, "visible_cells": scrolled.visible_cells, "bottom_right_source_bound": true},
        "dependency_regression": {"B0_formula": dependency_session.formula_text(crate::CellRef::new(0, 1)), "A3": dependency_session.cell_text(3, 0), "B0": dependency_session.cell_text(0, 1), "last_recomputed_cells": dependency_session.report().last_recomputed_cells},
        "interaction_report": report,
        "ply": ply,
    }))
}

fn verify_missing_function_rejection(report_dir: &Path) -> miette::Result<bool> {
    let root = report_dir.join("missing-function-fixture");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Sheet")).map_err(|error| miette::miette!("{error}"))?;
    fs::write(root.join("RUN.bn"), "x: Sheet/Model/initial()\n")
        .map_err(|error| miette::miette!("{error}"))?;
    fs::write(root.join("Sheet/Model.bn"), "FUNCTION other() {}\n")
        .map_err(|error| miette::miette!("{error}"))?;
    let mut loader = ModuleLoader::new(&root);
    let rejected = loader.load_program("RUN.bn").err().is_some_and(|errors| {
        errors
            .iter()
            .any(|error| error.message.contains("missing function"))
    });
    let _ = fs::remove_dir_all(&root);
    ensure(rejected, "missing module function was accepted")?;
    Ok(rejected)
}

fn verify_performance() -> miette::Result<serde_json::Value> {
    let (report, timings) = run_warm_benchmark(1_000)?;
    let p95 = percentile(&timings, 0.95);
    let p99 = percentile(&timings, 0.99);
    let max = timings.iter().copied().max().unwrap_or(0);
    ensure(
        report.program_build_count == 1,
        "program rebuilt during warm interactions",
    )?;
    ensure(p95 <= 5_000, &format!("p95 exceeded 5ms: {p95}us"))?;
    ensure(p99 <= 10_000, &format!("p99 exceeded 10ms: {p99}us"))?;
    ensure(max <= 16_000, &format!("max exceeded 16ms: {max}us"))?;
    Ok(json!({
        "iterations": timings.len(),
        "p95_us": p95,
        "p99_us": p99,
        "max_us": max,
        "interaction_report": report,
    }))
}

fn ensure(condition: bool, message: &str) -> miette::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(miette::miette!("{message}"))
    }
}

fn format_diagnostics(errors: Vec<crate::parser::Diagnostic>) -> miette::Report {
    miette::miette!(
        "{}",
        errors
            .into_iter()
            .map(|error| format!("{}:{}: {}", error.path, error.line, error.message))
            .collect::<Vec<_>>()
            .join("\n")
    )
}

fn write_json(path: impl AsRef<Path>, value: &impl Serialize) -> miette::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| miette::miette!("{error}"))?;
    fs::write(path, bytes).map_err(|error| miette::miette!("{error}"))
}
