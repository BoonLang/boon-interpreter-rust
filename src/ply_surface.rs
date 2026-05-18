use crate::{Document, Element, ElementKind};
use ply_engine::math::Dimensions;
use ply_engine::prelude::*;
use ply_engine::render_commands::RenderCommandConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

pub static DEFAULT_FONT: FontAsset = FontAsset::Bytes {
    file_name: "FiraSans-Regular.otf",
    data: include_bytes!("/usr/share/fonts/opentype/fira/FiraSans-Regular.otf"),
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlyEvidence {
    pub backend: &'static str,
    pub crate_version: &'static str,
    pub target: &'static str,
    pub ply_initialized: bool,
    pub render_commands: usize,
    pub rectangles: usize,
    pub texts: usize,
    pub borders: usize,
    pub unique_ids: usize,
}

pub fn evaluate_ply_headless(document: &Document) -> PlyEvidence {
    let mut ply = Ply::<()>::new_headless(Dimensions::new(1200.0, 800.0));
    ply.set_measure_text_function(|text, config| {
        let size = f32::from(config.font_size.max(12));
        Dimensions::new(text.chars().count() as f32 * size * 0.56, size * 1.25)
    });
    {
        let mut ui = ply.begin();
        build_document_ui(&mut ui, document);
    }
    let commands = ply.eval();
    let mut rectangles = 0;
    let mut texts = 0;
    let mut borders = 0;
    let mut ids = BTreeSet::new();
    for command in &commands {
        ids.insert(command.id);
        match command.config {
            RenderCommandConfig::Rectangle(_) => rectangles += 1,
            RenderCommandConfig::Text(_) => texts += 1,
            RenderCommandConfig::Border(_) => borders += 1,
            _ => {}
        }
    }
    PlyEvidence {
        backend: "ply-engine",
        crate_version: "1.1.1",
        target: "headless-native-surface",
        ply_initialized: true,
        render_commands: commands.len(),
        rectangles,
        texts,
        borders,
        unique_ids: ids.len(),
    }
}

pub fn build_document_ui(ui: &mut Ui<'_, ()>, document: &Document) {
    build_element(ui, &document.root, 0);
}

fn build_element(ui: &mut Ui<'_, ()>, element: &Element, depth: usize) {
    match element.kind {
        ElementKind::Text => {
            let text = element.text.as_deref().unwrap_or("");
            let background = if element.selected {
                0xD9ECFF
            } else if depth == 1 {
                0xD9E4F5
            } else {
                0xF7F9FC
            };
            let mut node = ui
                .element()
                .id(("node", stable_id(&element.id)))
                .height(fixed!(22.0))
                .width(fixed!(84.0))
                .background_color(background);
            if element.selected {
                node = node.border(|border| border.color(0x2F6FB8).all(2));
            }
            node.layout(|layout| layout.padding((4, 4, 2, 2)).align(Left, CenterY))
                .children(|ui| {
                    ui.text(text, |text| text.font_size(13).color(0x1F2630));
                });
        }
        ElementKind::TextInput => {
            let text = element.text.as_deref().unwrap_or("");
            let width = if element.id == "formula-bar-input" {
                fixed!(720.0)
            } else {
                fixed!(84.0)
            };
            let mut node = ui
                .element()
                .id(("node", stable_id(&element.id)))
                .height(fixed!(22.0))
                .width(width)
                .background_color(if element.selected { 0xFFFFFF } else { 0xFBFCFE });
            node = node.border(|border| {
                if element.selected {
                    border.color(0x2F6FB8).all(2)
                } else {
                    border.color(0x9AA8B8).all(1)
                }
            });
            node.layout(|layout| layout.padding((4, 4, 2, 2)).align(Left, CenterY))
                .children(|ui| {
                    ui.text(text, |text| text.font_size(13).color(0x2F6FB8));
                });
        }
        ElementKind::Row => {
            ui.element()
                .id(("node", stable_id(&element.id)))
                .height(fixed!(24.0))
                .width(grow!())
                .layout(|layout| layout.direction(LeftToRight).gap(2))
                .children(|ui| {
                    for child in &element.children {
                        build_element(ui, child, depth + 1);
                    }
                });
        }
        ElementKind::Column
        | ElementKind::Panel
        | ElementKind::ScrollArea
        | ElementKind::Button => {
            ui.element()
                .id(("node", stable_id(&element.id)))
                .width(grow!())
                .height(grow!())
                .background_color(0xEEF1F5)
                .layout(|layout| layout.direction(TopToBottom).gap(2).padding((8, 8, 8, 8)))
                .children(|ui| {
                    for child in &element.children {
                        build_element(ui, child, depth + 1);
                    }
                });
        }
    }
}

fn stable_id(value: &str) -> u32 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish() as u32
}
