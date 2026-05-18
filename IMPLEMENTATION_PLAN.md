# Boon Rust SOURCE-Only Interpreter Plan

## Summary

Build `/home/martinkavik/repos/boon-interpreter-rust` as a fresh Rust interpreter for Boon with a native Ply playground. The milestone app is official 7GUIs Cells: scrollable 100x26 sheet, rows `0..99`, columns `A..Z`, double-click formula editing, parsed/evaluated formulas, dependency-scoped propagation, and no prebuilt spreadsheet widget.

The Cells widget, model, formula parser, viewport logic, and rendering composition are implemented in Boon modules. Rust provides the interpreter, generic stdlib primitives, generic UI elements, and Ply backend only.

## Key Design

- One small Rust crate using `chumsky`, `miette` or `ariadne`, `ply-engine`, `slotmap`, `petgraph`, `rustc-hash`, `smallvec`, `insta`, and `divan`.
- Parse Boon directly into AST with stable IDs. No bytecode, codegen, async actor runtime, channels, stream objects, or custom IR pipeline.
- Implement multi-file modules like `todomvc_physical`: `Folder/File/function(...)` resolves to local `.bn` files, parses modules on demand, and caches them.
- `SOURCE` is the only host boundary syntax:
  - `SOURCE` is a record leaf marker.
  - `LINK`, `|> LINK`, `|> SOURCE`, and `|> SOURCE { ... }` are hard errors.
  - Dynamic component sources are keyed by ordinary source-record fields such as `key: [row: row column: column]`; hot-path dispatch uses numeric `SourceId`, not string paths.
- Rust/Ply generic UI primitives only:
  - Allowed: `Element/panel`, `Element/row`, `Element/column`, `Element/text`, `Element/text_input`, `Element/button`, `Element/scroll_area`, clipping/sizing/style primitives.
  - Not allowed: `Element/spreadsheet`, `Spreadsheet/app`, or Rust-owned Cells formula/model behavior.

## Cells Modules

Use a multi-file example shaped like:

```text
examples/cells/
  RUN.bn
  Sheet/Model.bn
  Sheet/View.bn
  Sheet/Sources.bn
  Sheet/Formula.bn
  Sheet/Columns.bn
```

`RUN.bn` wires the app:

```boon
viewport_source: [event: [scroll: SOURCE]]

viewport:
    Sheet/View/viewport(source: viewport_source)
    |> HOLD state {
        Sheet/View/reduce_viewport(state: state, source: viewport_source)
    }

visible_sources:
    Sheet/Sources/visible(rows: 100, columns: Sheet/Columns/A_to_Z(), viewport: viewport)

sheet:
    Sheet/Model/initial(rows: 100, columns: Sheet/Columns/A_to_Z(), seed: seed_formulas)
    |> HOLD state {
        Sheet/Model/reduce(state: state, events: Sheet/Sources/events(visible_sources))
    }

document:
    Document/new(root: Sheet/View/document(sheet: sheet, sources: visible_sources, viewport: viewport))
```

- `Sheet/Sources.bn` creates keyed source records for visible cells only:
  - display source: double-click starts editing;
  - editor source: text, enter commit, escape cancel, blur commit/cancel as chosen by the module.
- `Sheet/View.bn` builds the spreadsheet widget entirely from generic elements: headers, rows, columns, scroll area, cell labels, and text inputs.
- `Sheet/Model.bn` owns formulas, values, editing state, dependencies, reverse dependencies, dirty closure, invalid formulas, and cycle errors.
- `Sheet/Formula.bn` parses and evaluates formula text in Boon using generic `Text`, `List`, `Map`, arithmetic, and record helpers. No spreadsheet formula crate.
- The model recomputes only affected dependency closure on commit and records `last_recomputed_cells` for verification.

## Verification Gates

- Parser tests:
  - accepts canonical `SOURCE` records;
  - rejects `LINK`, `|> LINK`, `|> SOURCE`, and `|> SOURCE { ... }`.
- Module tests:
  - resolve `Sheet/Model/initial` and `Sheet/View/document`;
  - parse/cache modules once per source hash;
  - fail clearly on missing module/function.
- Source tests:
  - keyed visible-cell sources get stable numeric IDs;
  - scrolling out/in preserves identity for the same row/column;
  - stale generation, unknown source, duplicate source key, and unbound source all fail.
- Cells behavior tests:
  - renders 100 logical rows and 26 logical columns with viewport scrolling;
  - double-click edits a cell formula;
  - enter commits, escape cancels;
  - formula references like `A0`, arithmetic, parentheses, and `sum` work;
  - invalid formulas and cycles display stable error values;
  - dependent cells update and unrelated cells do not recompute.
- Performance gates:
  - `program_build_count == 1` across 1,000 warm interactions;
  - warm event-to-frame-ready `<= 5ms p95`, `<= 10ms p99`, `<= 16ms max`;
  - formula commit with dependency fanout `<= 5ms p95`;
  - recompute count equals dependency closure, not whole grid;
  - view construction touches visible rows/cells only, not all 2,600 cells.

## /goal Prompt

```text
Implement /home/martinkavik/repos/boon-interpreter-rust/IMPLEMENTATION_PLAN.md completely.

Build the Rust SOURCE-only Boon interpreter, module loader, native Ply playground, and a rewritten Boon-implemented 7GUIs Cells example. Do not use a Rust spreadsheet widget. Do not add Element/spreadsheet, Spreadsheet/app, Formualizer, bytecode, custom IR/codegen, async actors/channels, legacy LINK, |> LINK, or |> SOURCE.

Cells must be implemented as Boon modules using generic Rust/Ply primitives only. The example must satisfy official 7GUIs Cells behavior: scrollable 100x26 sheet, rows 0..99, columns A..Z, double-click formula editing, formula parse/eval after commit, dependency-scoped propagation, and no prebuilt spreadsheet widget.

Treat every verification gate in the plan as mandatory. Finish only when clean repo commands prove parser diagnostics, module loading, source binding, Cells behavior, recompute counts, visible-only rendering, and p95/p99/max performance. Produce machine-readable reports with source_hash, module cache stats, program_build_count, source IDs, recompute counts, render counts, and benchmark timings.

If any gate cannot be met, stop with a blocker report containing the failing command, observed output, expected result, and the smallest proposed plan adjustment.
```

## Assumptions

- The old upstream Cells source is reference material only.
- The `todomvc_physical` module pattern is the model: user-defined modules like `Theme/*` are not builtins.
- Rust may optimize generic primitives, source routing, list/map internals, and Ply rendering, but no Cells-specific Rust behavior is allowed.
