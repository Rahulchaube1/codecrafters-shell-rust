use std::collections::{BTreeMap, BTreeSet};

/// Registry for programmable completions (`complete -W "..." <cmd>`).
#[derive(Debug, Default, Clone)]
pub struct CompletionRegistry {
    /// Command name -> raw wordlist string (preserved for `complete -p`).
    specs: BTreeMap<String, String>,
}

impl CompletionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, cmd: String, wordlist: String) {
        self.specs.insert(cmd, wordlist);
    }

    pub fn remove(&mut self, cmd: &str) -> bool {
        self.specs.remove(cmd).is_some()
    }

    pub fn clear(&mut self) {
        self.specs.clear();
    }

    pub fn get(&self, cmd: &str) -> Option<&str> {
        self.specs.get(cmd).map(|s| s.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.specs.iter()
    }

    /// Return sorted, deduplicated candidate words for `cmd` matching `prefix`,
    /// or `None` if `cmd` has no registered programmable completion spec.
    pub fn complete(&self, cmd: &str, prefix: &str) -> Option<Vec<String>> {
        let wordlist = self.specs.get(cmd)?;
        let mut matches = BTreeSet::new();
        for word in wordlist.split_whitespace() {
            if word.starts_with(prefix) {
                matches.insert(word.to_string());
            }
        }
        Some(matches.into_iter().collect())
    }
}
