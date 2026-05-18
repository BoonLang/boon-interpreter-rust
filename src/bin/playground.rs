use boon_interpreter_rust::ply_surface::{DEFAULT_FONT, build_document_ui};
use boon_interpreter_rust::{
    AppSession, COLS, CellRef, Document, Element, ROWS, SourceEvent, VISIBLE_COLS, VISIBLE_ROWS,
    evaluate_ply_headless,
};
use ply_engine::prelude::*;
use serde_json::json;
use std::env;
use std::path::PathBuf;

const ROOT_PAD: f32 = 8.0;
const CELL_W: f32 = 84.0;
const ROW_H: f32 = 24.0;
const GAP: f32 = 2.0;
const STRIDE_X: f32 = CELL_W + GAP;
const STRIDE_Y: f32 = ROW_H + GAP;
const FORMULA_INPUT_X: f32 = ROOT_PAD + STRIDE_X;
const FORMULA_INPUT_Y: f32 = ROOT_PAD;
const FORMULA_INPUT_W: f32 = 720.0;
const GRID_X: f32 = ROOT_PAD + STRIDE_X;
const GRID_Y: f32 = ROOT_PAD + STRIDE_Y * 2.0;
const TEXT_PAD_X: f32 = 4.0;
const DOUBLE_CLICK_SECONDS: f64 = 0.32;

fn window_conf() -> macroquad::conf::Conf {
    macroquad::conf::Conf {
        miniquad_conf: miniquad::conf::Conf {
            window_title: "Boon SOURCE Cells Playground".to_owned(),
            window_width: 1200,
            window_height: 800,
            high_dpi: true,
            sample_count: 4,
            platform: miniquad::conf::Platform {
                linux_backend: miniquad::conf::LinuxBackend::WaylandOnly,
                linux_wm_class: "boon-interpreter-rust",
                webgl_version: miniquad::conf::WebGLVersion::WebGL2,
                ..Default::default()
            },
            ..Default::default()
        },
        draw_call_vertex_capacity: 200_000,
        draw_call_index_capacity: 200_000,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut smoke = None;
    let mut exit_after_frames = None;
    let mut headless_smoke = false;
    let args = env::args().skip(1).collect::<Vec<_>>();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--smoke" => {
                index += 1;
                smoke = args.get(index).map(PathBuf::from);
            }
            "--exit-after-frames" => {
                index += 1;
                exit_after_frames = args.get(index).and_then(|value| value.parse::<u32>().ok());
            }
            "--headless-smoke" => {
                headless_smoke = true;
            }
            other => return Err(format!("unknown playground argument `{other}`").into()),
        }
        index += 1;
    }

    let mut session = AppSession::load_examples()?;
    let document = session.render_document();

    if headless_smoke {
        let ply = evaluate_ply_headless(&document);
        let report = json!({
            "ok": true,
            "mode": "headless-smoke",
            "native_binary": "playground",
            "ply": ply,
            "session": session.report(),
        });
        if let Some(path) = smoke {
            std::fs::write(path, serde_json::to_vec_pretty(&report)?)?;
        } else {
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        return Ok(());
    }

    let mut ply = Ply::<()>::new(&DEFAULT_FONT).await;
    ply.set_debug_mode(false);
    let mut frames = 0_u32;
    let mut focus_formula_bar = false;
    let mut formula_buffer = String::new();
    let mut caret = 0_usize;
    let mut last_clicked_cell = None;
    let mut last_click_time = -1.0_f64;
    loop {
        clear_background(MacroquadColor::from_rgba(238, 241, 245, 255));
        if is_key_pressed(KeyCode::Escape) {
            if focus_formula_bar {
                cancel_formula_edit(
                    &mut session,
                    &mut focus_formula_bar,
                    &mut formula_buffer,
                    &mut caret,
                )?;
            } else {
                break;
            }
        }
        if !focus_formula_bar && is_key_pressed(KeyCode::Q) {
            break;
        }
        handle_scroll(&mut session)?;
        handle_mouse(
            &mut session,
            &mut focus_formula_bar,
            &mut formula_buffer,
            &mut caret,
            &mut last_clicked_cell,
            &mut last_click_time,
        )?;
        handle_keyboard(
            &mut session,
            &mut focus_formula_bar,
            &mut formula_buffer,
            &mut caret,
        )?;
        let mut document = session.render_document();
        if focus_formula_bar {
            inject_inline_caret(&mut document, &formula_buffer, caret);
        }
        {
            let mut ui = ply.begin();
            build_document_ui(&mut ui, &document);
        }
        ply.show(|_| {}).await;
        frames += 1;
        if let Some(limit) = exit_after_frames {
            if frames >= limit {
                if let Some(path) = smoke.as_ref() {
                    let report = json!({
                        "ok": true,
                        "mode": "native-visible-loop",
                        "frames": frames,
                        "session": session.report(),
                    });
                    std::fs::write(path, serde_json::to_vec_pretty(&report)?)?;
                }
                break;
            }
        }
        next_frame().await;
    }

    Ok(())
}

fn handle_scroll(session: &mut AppSession) -> Result<(), Box<dyn std::error::Error>> {
    let (wheel_x, wheel_y) = mouse_wheel();
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
    if shift && wheel_y.abs() > f32::EPSILON {
        let delta = if wheel_y > 0.0 { -3 } else { 3 };
        let first_col = (session.viewport_first_col as i32 + delta)
            .clamp(0, (COLS - VISIBLE_COLS) as i32) as usize;
        if first_col != session.viewport_first_col {
            session.dispatch_by_key(
                "viewport:event:scroll_x",
                SourceEvent::ScrollColumns { first_col },
            )?;
        }
    } else if wheel_x.abs() > f32::EPSILON {
        let delta = if wheel_x > 0.0 { 3 } else { -3 };
        let first_col = (session.viewport_first_col as i32 + delta)
            .clamp(0, (COLS - VISIBLE_COLS) as i32) as usize;
        if first_col != session.viewport_first_col {
            session.dispatch_by_key(
                "viewport:event:scroll_x",
                SourceEvent::ScrollColumns { first_col },
            )?;
        }
    } else if wheel_y.abs() > f32::EPSILON {
        let delta = if wheel_y > 0.0 { -3 } else { 3 };
        let first_row = (session.viewport_first_row as i32 + delta)
            .clamp(0, (ROWS - VISIBLE_ROWS) as i32) as usize;
        if first_row != session.viewport_first_row {
            session.dispatch_by_key("viewport:event:scroll", SourceEvent::Scroll { first_row })?;
        }
    }
    Ok(())
}

fn handle_mouse(
    session: &mut AppSession,
    focus_formula_bar: &mut bool,
    formula_buffer: &mut String,
    caret: &mut usize,
    last_clicked_cell: &mut Option<CellRef>,
    last_click_time: &mut f64,
) -> Result<(), Box<dyn std::error::Error>> {
    if !is_mouse_button_pressed(MouseButton::Left) {
        return Ok(());
    }

    let (x, y) = mouse_position();
    if hit_formula_input(x, y) {
        if let Some(cell) = session.selected_cell() {
            session.begin_edit_cell(cell)?;
            *formula_buffer = session.selected_formula_text();
            *caret = caret_from_x(x, formula_buffer, FORMULA_INPUT_X, FORMULA_INPUT_W);
            *focus_formula_bar = true;
        }
        return Ok(());
    }

    if let Some(cell) = hit_cell(x, y, session.viewport_first_row, session.viewport_first_col) {
        if *focus_formula_bar
            && session
                .editing_cell()
                .is_some_and(|editing| editing != cell)
        {
            if let Some(editing) = session.editing_cell() {
                session.update_editing_text(editing, formula_buffer.clone())?;
                session.commit_editing_cell(editing)?;
            }
            *focus_formula_bar = false;
        }

        if *focus_formula_bar && session.selected_cell() == Some(cell) {
            if let Some((cell_x, _)) = cell_rect_origin(session, cell) {
                *caret = caret_from_x(x, formula_buffer, cell_x, CELL_W);
            }
            return Ok(());
        }

        let now = get_time();
        let double_click =
            *last_clicked_cell == Some(cell) && now - *last_click_time <= DOUBLE_CLICK_SECONDS;
        *last_clicked_cell = Some(cell);
        *last_click_time = now;
        if double_click {
            session.begin_edit_cell(cell)?;
            *formula_buffer = session.selected_formula_text();
            *caret = char_count(formula_buffer);
            *focus_formula_bar = true;
        } else {
            session.select_cell(cell)?;
            *formula_buffer = session.selected_formula_text();
            *caret = char_count(formula_buffer);
            *focus_formula_bar = false;
        }
    } else {
        if *focus_formula_bar {
            if let Some(editing) = session.editing_cell() {
                session.update_editing_text(editing, formula_buffer.clone())?;
                session.commit_editing_cell(editing)?;
            }
        }
        *focus_formula_bar = false;
    }
    Ok(())
}

fn handle_keyboard(
    session: &mut AppSession,
    focus_formula_bar: &mut bool,
    formula_buffer: &mut String,
    caret: &mut usize,
) -> Result<(), Box<dyn std::error::Error>> {
    if !*focus_formula_bar {
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::F2) {
            if let Some(cell) = session.selected_cell() {
                session.begin_edit_cell(cell)?;
                *formula_buffer = session.selected_formula_text();
                *caret = char_count(formula_buffer);
                *focus_formula_bar = true;
            }
        }
        while let Some(ch) = get_char_pressed() {
            if !ch.is_control() {
                if let Some(cell) = session.selected_cell() {
                    session.begin_edit_cell(cell)?;
                    formula_buffer.clear();
                    formula_buffer.push(ch);
                    *caret = 1;
                    session.update_editing_text(cell, formula_buffer.clone())?;
                    *focus_formula_bar = true;
                }
                break;
            }
        }
        return Ok(());
    }

    if is_key_pressed(KeyCode::Enter) {
        if let Some(cell) = session.selected_cell() {
            session.update_editing_text(cell, formula_buffer.clone())?;
            session.commit_editing_cell(cell)?;
            *formula_buffer = session.selected_formula_text();
            *caret = char_count(formula_buffer);
        }
        *focus_formula_bar = false;
        return Ok(());
    }

    if is_key_pressed(KeyCode::Home) {
        *caret = 0;
    }
    if is_key_pressed(KeyCode::End) {
        *caret = char_count(formula_buffer);
    }
    if is_key_pressed(KeyCode::Left) {
        *caret = caret.saturating_sub(1);
    }
    if is_key_pressed(KeyCode::Right) {
        *caret = (*caret + 1).min(char_count(formula_buffer));
    }

    let mut changed = false;
    while let Some(ch) = get_char_pressed() {
        if !ch.is_control() {
            insert_char(formula_buffer, *caret, ch);
            *caret += 1;
            changed = true;
        }
    }
    if is_key_pressed(KeyCode::Backspace) {
        if *caret > 0 {
            *caret -= 1;
            remove_char(formula_buffer, *caret);
            changed = true;
        }
    }
    if is_key_pressed(KeyCode::Delete) {
        if *caret < char_count(formula_buffer) {
            remove_char(formula_buffer, *caret);
            changed = true;
        }
    }
    if changed {
        if let Some(cell) = session.selected_cell() {
            session.update_editing_text(cell, formula_buffer.clone())?;
        }
    }
    Ok(())
}

fn cancel_formula_edit(
    session: &mut AppSession,
    focus_formula_bar: &mut bool,
    formula_buffer: &mut String,
    caret: &mut usize,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(cell) = session.selected_cell() {
        session.cancel_editing_cell(cell)?;
        *formula_buffer = session.selected_formula_text();
        *caret = char_count(formula_buffer);
    }
    *focus_formula_bar = false;
    Ok(())
}

fn hit_formula_input(x: f32, y: f32) -> bool {
    (FORMULA_INPUT_X..=FORMULA_INPUT_X + FORMULA_INPUT_W).contains(&x)
        && (FORMULA_INPUT_Y..=FORMULA_INPUT_Y + ROW_H).contains(&y)
}

fn hit_cell(
    x: f32,
    y: f32,
    viewport_first_row: usize,
    viewport_first_col: usize,
) -> Option<CellRef> {
    if x < GRID_X || y < GRID_Y {
        return None;
    }
    let local_x = x - GRID_X;
    let local_y = y - GRID_Y;
    let visible_col = (local_x / STRIDE_X).floor() as usize;
    let visible_row = (local_y / STRIDE_Y).floor() as usize;
    if visible_col >= VISIBLE_COLS || visible_row >= VISIBLE_ROWS {
        return None;
    }
    if local_x - visible_col as f32 * STRIDE_X > CELL_W
        || local_y - visible_row as f32 * STRIDE_Y > ROW_H
    {
        return None;
    }
    let row = viewport_first_row + visible_row;
    let col = viewport_first_col + visible_col;
    (row < ROWS).then(|| CellRef::new(row, col))
}

fn cell_rect_origin(session: &AppSession, cell: CellRef) -> Option<(f32, f32)> {
    if cell.row < session.viewport_first_row
        || cell.row >= session.viewport_first_row + VISIBLE_ROWS
        || cell.col < session.viewport_first_col
        || cell.col >= session.viewport_first_col + VISIBLE_COLS
    {
        return None;
    }
    let visible_row = cell.row - session.viewport_first_row;
    let visible_col = cell.col - session.viewport_first_col;
    Some((
        GRID_X + visible_col as f32 * STRIDE_X,
        GRID_Y + visible_row as f32 * STRIDE_Y,
    ))
}

fn inject_inline_caret(document: &mut Document, buffer: &str, caret: usize) {
    let display = text_with_inline_caret(buffer, caret);
    rewrite_edit_text(&mut document.root, &display);
}

fn rewrite_edit_text(element: &mut Element, display: &str) {
    if element.id == "formula-bar-input" || element.id.ends_with(":editor") {
        element.text = Some(display.to_owned());
    }
    for child in &mut element.children {
        rewrite_edit_text(child, display);
    }
}

fn text_with_inline_caret(text: &str, caret: usize) -> String {
    let mut result = String::with_capacity(text.len() + 1);
    let caret = caret.min(char_count(text));
    for (index, ch) in text.chars().enumerate() {
        if index == caret {
            result.push('|');
        }
        result.push(ch);
    }
    if caret == char_count(text) {
        result.push('|');
    }
    result
}

fn caret_from_x(x: f32, text: &str, input_x: f32, width: f32) -> usize {
    let target = (x - input_x - TEXT_PAD_X).clamp(0.0, width);
    let mut best = 0;
    let mut best_distance = f32::MAX;
    for index in 0..=char_count(text) {
        let distance = (text_width_to_caret(text, index) - target).abs();
        if distance < best_distance {
            best = index;
            best_distance = distance;
        }
    }
    best
}

fn text_width_to_caret(text: &str, caret: usize) -> f32 {
    let prefix = text.chars().take(caret).collect::<String>();
    measure_text(&prefix, None, 13, 1.0).width
}

fn char_count(text: &str) -> usize {
    text.chars().count()
}

fn byte_index(text: &str, char_index: usize) -> usize {
    if char_index == 0 {
        return 0;
    }
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

fn insert_char(text: &mut String, char_index: usize, ch: char) {
    text.insert(byte_index(text, char_index), ch);
}

fn remove_char(text: &mut String, char_index: usize) {
    let start = byte_index(text, char_index);
    let end = byte_index(text, char_index + 1);
    if start < end {
        text.replace_range(start..end, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_caret_matches_edit_index() {
        assert_eq!(text_with_inline_caret("=sum(A0:A2)", 0), "|=sum(A0:A2)");
        assert_eq!(
            text_with_inline_caret("=sum(A0:A2)", char_count("=sum(A0:A2)")),
            "=sum(A0:A2)|"
        );
        assert_eq!(text_with_inline_caret("=sum(A0:A2)", 9), "=sum(A0:A|2)");
    }

    #[test]
    fn left_backspace_three_changes_a2_to_a3_from_end_caret() {
        let mut text = "=sum(A0:A2)".to_owned();
        let mut caret = char_count(&text);
        caret = caret.saturating_sub(1);
        caret = caret.saturating_sub(1);
        remove_char(&mut text, caret);
        insert_char(&mut text, caret, '3');
        caret += 1;
        assert_eq!(text, "=sum(A0:A3)");
        assert_eq!(text_with_inline_caret(&text, caret), "=sum(A0:A3|)");
    }
}
