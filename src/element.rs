use crate::source::SourceId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementKind {
    Panel,
    Row,
    Column,
    Text,
    TextInput,
    Button,
    ScrollArea,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Element {
    pub id: String,
    pub kind: ElementKind,
    pub text: Option<String>,
    pub selected: bool,
    #[serde(skip)]
    pub source: Option<SourceId>,
    pub children: Vec<Element>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub root: Element,
    pub visible_cells: usize,
    pub total_logical_cells: usize,
}

impl Element {
    pub fn new(id: impl Into<String>, kind: ElementKind) -> Self {
        Self {
            id: id.into(),
            kind,
            text: None,
            selected: false,
            source: None,
            children: Vec::new(),
        }
    }

    pub fn text(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: ElementKind::Text,
            text: Some(text.into()),
            selected: false,
            source: None,
            children: Vec::new(),
        }
    }

    pub fn text_input(id: impl Into<String>, text: impl Into<String>, source: SourceId) -> Self {
        Self {
            id: id.into(),
            kind: ElementKind::TextInput,
            text: Some(text.into()),
            selected: false,
            source: Some(source),
            children: Vec::new(),
        }
    }

    pub fn text_input_unbound(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: ElementKind::TextInput,
            text: Some(text.into()),
            selected: false,
            source: None,
            children: Vec::new(),
        }
    }

    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn with_source(mut self, source: SourceId) -> Self {
        self.source = Some(source);
        self
    }

    pub fn with_child(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(Element::count).sum::<usize>()
    }
}
