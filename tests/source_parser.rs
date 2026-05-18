use boon_interpreter_rust::{AppSession, ModuleLoader, SourceEvent, SourceRegistry, parse_module};

#[test]
fn source_keyword_is_the_only_boundary_form() {
    assert!(parse_module("ok.bn", "source: [event: [press: SOURCE]]").is_ok());

    for code in [
        "source: [event: [press: LINK]]",
        "event |> LINK { source }",
        "event |> SOURCE",
        "event |> SOURCE { source }",
    ] {
        assert!(parse_module("bad.bn", code).is_err(), "{code}");
    }
}

#[test]
fn cells_modules_resolve_like_todomvc_physical_modules() {
    let mut loader = ModuleLoader::new("examples/cells");
    let program = loader.load_program("RUN.bn").unwrap();
    assert!(program.modules.contains_key("Sheet/Model.bn"));
    assert!(program.modules.contains_key("Sheet/View.bn"));
    assert!(program.modules.contains_key("Sheet/Sources.bn"));
    assert!(program.modules.contains_key("Sheet/Formula.bn"));
    assert!(program.modules.contains_key("Sheet/Columns.bn"));
}

#[test]
fn cells_sources_are_numeric_and_stable_across_scroll() {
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
fn duplicate_source_keys_are_rejected_by_source_contract() {
    assert!(SourceRegistry::validate_unique_keys(["a", "b", "a"]).is_err());
    assert!(SourceRegistry::validate_unique_keys(["a", "b", "c"]).is_ok());
}
