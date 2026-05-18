use boon_interpreter_rust::{AppSession, CellRef, SourceEvent, VISIBLE_COLS, VISIBLE_ROWS};

#[test]
fn cells_satisfies_core_7guis_interaction() {
    let mut session = AppSession::load_examples().unwrap();
    let doc = session.render_document();
    assert_eq!(doc.total_logical_cells, 100 * 26);
    assert_eq!(doc.visible_cells, VISIBLE_ROWS * VISIBLE_COLS);
    assert_eq!(session.cell_text(0, 0), "1");
    assert_eq!(session.cell_text(1, 0), "2");
    assert_eq!(session.cell_text(2, 0), "3");
    assert_eq!(session.cell_text(0, 1), "6");

    session.select_cell(CellRef::new(0, 0)).unwrap();
    assert_eq!(session.selected_cell(), Some(CellRef::new(0, 0)));
    assert_eq!(session.selected_formula_text(), "1");

    session
        .dispatch_by_key("cell:0:0:display:double_click", SourceEvent::DoubleClick)
        .unwrap();
    session
        .dispatch_by_key("cell:0:0:editor:text", SourceEvent::Text("10".to_owned()))
        .unwrap();
    session
        .dispatch_by_key(
            "cell:0:0:editor:key_down",
            SourceEvent::KeyDown("Enter".to_owned()),
        )
        .unwrap();

    assert_eq!(session.cell_text(0, 0), "10");
    assert_eq!(session.cell_text(2, 0), "12");
    assert_eq!(session.cell_text(0, 1), "24");
    assert_eq!(session.report().last_recomputed_cells, 3);

    session
        .dispatch_by_key("cell:0:3:display:double_click", SourceEvent::DoubleClick)
        .unwrap();
    session
        .dispatch_by_key(
            "cell:0:3:editor:text",
            SourceEvent::Text("=(A0 + A1) * 2".to_owned()),
        )
        .unwrap();
    session
        .dispatch_by_key(
            "cell:0:3:editor:key_down",
            SourceEvent::KeyDown("Enter".to_owned()),
        )
        .unwrap();
    assert_eq!(session.cell_text(0, 3), "24");

    session
        .dispatch_by_key("cell:0:4:display:double_click", SourceEvent::DoubleClick)
        .unwrap();
    session
        .dispatch_by_key(
            "cell:0:4:editor:text",
            SourceEvent::Text("=A0 + (".to_owned()),
        )
        .unwrap();
    session
        .dispatch_by_key(
            "cell:0:4:editor:key_down",
            SourceEvent::KeyDown("Enter".to_owned()),
        )
        .unwrap();
    assert!(session.cell_text(0, 4).starts_with("#PARSE"));

    session
        .dispatch_by_key(
            "viewport:event:scroll",
            SourceEvent::Scroll { first_row: 80 },
        )
        .unwrap();
    session
        .dispatch_by_key(
            "viewport:event:scroll_x",
            SourceEvent::ScrollColumns { first_col: 14 },
        )
        .unwrap();
    assert_eq!(
        session.render_document().visible_cells,
        VISIBLE_ROWS * VISIBLE_COLS
    );
    assert!(
        session
            .sources
            .id_for("cell:99:25:display:double_click")
            .is_some()
    );
}

#[test]
fn escape_cancels_edit() {
    let mut session = AppSession::load_examples().unwrap();
    session
        .dispatch_by_key("cell:0:0:display:double_click", SourceEvent::DoubleClick)
        .unwrap();
    session
        .dispatch_by_key("cell:0:0:editor:text", SourceEvent::Text("99".to_owned()))
        .unwrap();
    session
        .dispatch_by_key(
            "cell:0:0:editor:key_down",
            SourceEvent::KeyDown("Escape".to_owned()),
        )
        .unwrap();
    assert_eq!(session.cell_text(0, 0), "1");
}

#[test]
fn edited_sum_range_recomputes_when_new_dependency_changes() {
    let mut session = AppSession::load_examples().unwrap();
    session
        .commit_formula(CellRef::new(0, 1), "=sum(A0:A3)".to_owned())
        .unwrap();
    assert_eq!(session.formula_text(CellRef::new(0, 1)), "=sum(A0:A3)");
    assert_eq!(session.cell_text(0, 1), "6");

    session
        .commit_formula(CellRef::new(3, 0), "15".to_owned())
        .unwrap();
    assert_eq!(session.cell_text(3, 0), "15");
    assert_eq!(session.cell_text(0, 1), "21");
    assert_eq!(session.report().last_recomputed_cells, 2);
}
