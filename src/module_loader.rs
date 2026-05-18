use crate::parser::{BoonModule, Diagnostic, parse_module};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, hash_map::DefaultHasher};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoadedProgram {
    pub root: String,
    pub source_hash: u64,
    pub modules: BTreeMap<String, BoonModule>,
    pub module_cache_hits: usize,
    pub module_cache_misses: usize,
}

#[derive(Clone, Debug)]
pub struct ModuleLoader {
    root: PathBuf,
    cache: BTreeMap<String, BoonModule>,
    hits: usize,
    misses: usize,
}

impl ModuleLoader {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            cache: BTreeMap::new(),
            hits: 0,
            misses: 0,
        }
    }

    pub fn load_program(&mut self, entry: &str) -> Result<LoadedProgram, Vec<Diagnostic>> {
        let mut modules = BTreeMap::new();
        let mut pending = vec![entry.to_owned()];
        let mut diagnostics = Vec::new();
        let mut combined_source = String::new();

        while let Some(path) = pending.pop() {
            if modules.contains_key(&path) {
                continue;
            }
            match self.load_module(&path) {
                Ok(module) => {
                    let source = fs::read_to_string(self.root.join(&path)).unwrap_or_default();
                    combined_source.push_str(&path);
                    combined_source.push('\n');
                    combined_source.push_str(&source);
                    for call in &module.module_calls {
                        if let Some(module_path) = module_path_for_call(call) {
                            if !modules.contains_key(&module_path) {
                                pending.push(module_path);
                            }
                        }
                    }
                    modules.insert(path, module);
                }
                Err(mut errors) => diagnostics.append(&mut errors),
            }
        }

        for module in modules.values() {
            for call in &module.module_calls {
                if let Some(module_path) = module_path_for_call(call) {
                    let function = call.rsplit('/').next().unwrap_or("");
                    if let Some(target) = modules.get(&module_path) {
                        if !target.functions.iter().any(|def| def.name == function) {
                            diagnostics.push(Diagnostic {
                                path: module.path.clone(),
                                message: format!(
                                    "missing function `{function}` in `{module_path}`"
                                ),
                                line: 1,
                            });
                        }
                    }
                }
            }
        }

        if diagnostics.is_empty() {
            Ok(LoadedProgram {
                root: entry.to_owned(),
                source_hash: hash_text(&combined_source),
                modules,
                module_cache_hits: self.hits,
                module_cache_misses: self.misses,
            })
        } else {
            Err(diagnostics)
        }
    }

    fn load_module(&mut self, path: &str) -> Result<BoonModule, Vec<Diagnostic>> {
        if let Some(module) = self.cache.get(path) {
            self.hits += 1;
            return Ok(module.clone());
        }
        self.misses += 1;
        let full_path = self.root.join(path);
        let source = match fs::read_to_string(&full_path) {
            Ok(source) => source,
            Err(error) => {
                return Err(vec![Diagnostic {
                    path: path.to_owned(),
                    message: format!("cannot read module `{}`: {error}", display_path(&full_path)),
                    line: 1,
                }]);
            }
        };
        let module = parse_module(path, &source)?;
        self.cache.insert(path.to_owned(), module.clone());
        Ok(module)
    }
}

fn module_path_for_call(call: &str) -> Option<String> {
    let mut parts: Vec<&str> = call.split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    if is_host_module(parts[0]) {
        return None;
    }
    parts.pop();
    Some(format!("{}.bn", parts.join("/")))
}

fn is_host_module(name: &str) -> bool {
    matches!(
        name,
        "Bool"
            | "Document"
            | "Element"
            | "Expression"
            | "Graph"
            | "Grid"
            | "List"
            | "Map"
            | "Math"
            | "Text"
    )
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_to_module_path() {
        assert_eq!(
            module_path_for_call("Sheet/Model/initial").as_deref(),
            Some("Sheet/Model.bn")
        );
    }
}
