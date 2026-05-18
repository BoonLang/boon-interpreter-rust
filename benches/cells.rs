use boon_interpreter_rust::{AppSession, SourceEvent};

fn main() {
    divan::main();
}

#[divan::bench(args = [100])]
fn warm_cells_interactions(iterations: usize) {
    let mut session = AppSession::load_examples().unwrap();
    for index in 0..iterations {
        divan::black_box(
            session
                .dispatch_by_key("cell:0:0:display:double_click", SourceEvent::DoubleClick)
                .unwrap(),
        );
        divan::black_box(
            session
                .dispatch_by_key(
                    "cell:0:0:editor:text",
                    SourceEvent::Text((index % 100).to_string()),
                )
                .unwrap(),
        );
        divan::black_box(
            session
                .dispatch_by_key(
                    "cell:0:0:editor:key_down",
                    SourceEvent::KeyDown("Enter".to_owned()),
                )
                .unwrap(),
        );
        divan::black_box(session.render_document());
    }
}
