use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use slotmap::{SlotMap, new_key_type};

new_key_type! {
    pub struct SourceId;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceKey(pub String);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceBinding {
    pub key: SourceKey,
    pub generation: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceSnapshot {
    pub key: String,
    pub id: String,
    pub generation: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SourceRegistry {
    entries: SlotMap<SourceId, SourceBinding>,
    by_key: FxHashMap<String, SourceId>,
}

impl SourceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind(&mut self, key: impl Into<String>) -> SourceId {
        let key = key.into();
        if let Some(id) = self.by_key.get(&key) {
            return *id;
        }
        let id = self.entries.insert(SourceBinding {
            key: SourceKey(key.clone()),
            generation: 0,
        });
        self.by_key.insert(key, id);
        id
    }

    pub fn validate_unique_keys<'a>(keys: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
        let mut seen = FxHashSet::default();
        for key in keys {
            if !seen.insert(key) {
                return Err(format!("duplicate source key `{key}`"));
            }
        }
        Ok(())
    }

    pub fn id_for(&self, key: &str) -> Option<SourceId> {
        self.by_key.get(key).copied()
    }

    pub fn key_for(&self, id: SourceId) -> Option<&str> {
        self.entries.get(id).map(|binding| binding.key.0.as_str())
    }

    pub fn generation(&self, id: SourceId) -> Option<u64> {
        self.entries.get(id).map(|binding| binding.generation)
    }

    pub fn validate_event(&self, id: SourceId, generation: u64) -> Result<(), String> {
        match self.entries.get(id) {
            Some(binding) if binding.generation == generation => Ok(()),
            Some(binding) => Err(format!(
                "stale source generation for {}; got {generation}, expected {}",
                binding.key.0, binding.generation
            )),
            None => Err("unknown source id".to_owned()),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.by_key.keys().cloned().collect();
        keys.sort();
        keys
    }

    pub fn snapshots(&self) -> Vec<SourceSnapshot> {
        let mut snapshots = self
            .by_key
            .iter()
            .filter_map(|(key, id)| {
                self.entries.get(*id).map(|binding| SourceSnapshot {
                    key: key.clone(),
                    id: format!("{id:?}"),
                    generation: binding.generation,
                })
            })
            .collect::<Vec<_>>();
        snapshots.sort_by(|left, right| left.key.cmp(&right.key));
        snapshots
    }
}
