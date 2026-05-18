use chumsky::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub path: String,
    pub message: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionDef {
    pub id: u64,
    pub name: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedFormula {
    pub cell: String,
    pub formula: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoonModule {
    pub path: String,
    pub functions: Vec<FunctionDef>,
    pub bindings: Vec<String>,
    pub module_calls: Vec<String>,
    pub seed_formulas: Vec<SeedFormula>,
    pub source_markers: usize,
}

pub fn parse_module(path: &str, source: &str) -> Result<BoonModule, Vec<Diagnostic>> {
    let mut diagnostics = validate_source_syntax(path, source);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let mut functions = Vec::new();
    let mut bindings = Vec::new();
    let mut calls = BTreeSet::new();
    let mut seed_formulas = Vec::new();
    let mut source_markers = 0;

    for (index, raw_line) in source.lines().enumerate() {
        let line_no = index + 1;
        let line = raw_line.split("--").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        source_markers += line.matches("SOURCE").count();
        if let Some(name) = parse_function_name(line) {
            if name.is_empty() {
                diagnostics.push(Diagnostic {
                    path: path.to_owned(),
                    message: "function name is empty".to_owned(),
                    line: line_no,
                });
            } else {
                functions.push(FunctionDef {
                    id: stable_id(path, name, line_no),
                    name: name.to_owned(),
                    line: line_no,
                });
            }
        } else if let Some((name, _)) = line.split_once(':') {
            let name = name.trim();
            if is_identifier(name) {
                bindings.push(name.to_owned());
            }
        }

        for call in discover_module_calls(line) {
            calls.insert(call);
        }
        if let Some(seed) = discover_seed_formula(line, line_no) {
            seed_formulas.push(seed);
        }
    }

    if diagnostics.is_empty() {
        Ok(BoonModule {
            path: path.to_owned(),
            functions,
            bindings,
            module_calls: calls.into_iter().collect(),
            seed_formulas,
            source_markers,
        })
    } else {
        Err(diagnostics)
    }
}

fn parse_function_name(line: &str) -> Option<&str> {
    text::ascii::keyword::<&str, _, extra::Default>("FUNCTION")
        .padded()
        .ignore_then(text::ascii::ident().padded())
        .then_ignore(just('('))
        .then_ignore(any().repeated())
        .parse(line)
        .into_result()
        .ok()
}

fn discover_seed_formula(line: &str, line_no: usize) -> Option<SeedFormula> {
    let rest = line.trim().strip_prefix("[cell:")?.trim();
    let (cell, rest) = rest.split_once("formula:")?;
    let formula = rest.trim().strip_prefix("TEXT {")?.strip_suffix("}]")?;
    Some(SeedFormula {
        cell: cell.trim().to_owned(),
        formula: formula.trim().to_owned(),
        line: line_no,
    })
}

pub fn validate_source_syntax(path: &str, source: &str) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let line_no = index + 1;
        if line.contains("LINK") {
            diagnostics.push(Diagnostic {
                path: path.to_owned(),
                message: "`LINK` is not valid Boon execution syntax; use SOURCE fields".to_owned(),
                line: line_no,
            });
        }
        if line.contains("|> SOURCE") {
            diagnostics.push(Diagnostic {
                path: path.to_owned(),
                message: "`|> SOURCE` is not valid; put SOURCE at the direct event/value field"
                    .to_owned(),
                line: line_no,
            });
        }
    }
    diagnostics
}

fn is_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
}

fn discover_module_calls(line: &str) -> Vec<String> {
    let mut calls = Vec::new();
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        while start < bytes.len() && !(bytes[start].is_ascii_alphabetic() || bytes[start] == b'_') {
            start += 1;
        }
        let mut end = start;
        while end < bytes.len() {
            let ch = bytes[end];
            if ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'/' {
                end += 1;
            } else {
                break;
            }
        }
        if end > start && end < bytes.len() && bytes[end] == b'(' {
            let word = &line[start..end];
            if word.contains('/') {
                calls.push(word.to_owned());
            }
        }
        start = end.saturating_add(1);
    }
    calls
}

fn stable_id(path: &str, name: &str, line: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    name.hash(&mut hasher);
    line.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_legacy_source_forms() {
        for code in [
            "x: LINK",
            "x: foo |> LINK { bar }",
            "x: foo |> SOURCE",
            "x: foo |> SOURCE { bar }",
        ] {
            assert!(parse_module("bad.bn", code).is_err(), "{code}");
        }
    }

    #[test]
    fn accepts_source_records_and_calls() {
        let module = parse_module(
            "RUN.bn",
            "source: [event: [press: SOURCE]]\nresult: Sheet/Model/initial(rows: 100)",
        )
        .unwrap();
        assert_eq!(module.source_markers, 1);
        assert_eq!(module.module_calls, vec!["Sheet/Model/initial"]);
    }
}
