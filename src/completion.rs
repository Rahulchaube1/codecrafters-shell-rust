use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use crate::path;

/// A programmable completion specification registered via `complete`.
#[derive(Debug, Clone)]
pub enum CompletionSpec {
    /// `complete -W "<words>" <cmd>`
    Wordlist(String),
    /// `complete -C <command> <cmd>`
    Command(String),
}

impl CompletionSpec {
    pub fn format_for_print(&self, target: &str) -> String {
        match self {
            CompletionSpec::Wordlist(w) => format!("complete -W '{w}' {target}"),
            CompletionSpec::Command(c) => {
                if c.contains(char::is_whitespace) {
                    format!("complete -C '{c}' {target}")
                } else {
                    format!("complete -C {c} {target}")
                }
            }
        }
    }
}

/// Registry for programmable completions (`complete -W` and `complete -C`).
#[derive(Debug, Default, Clone)]
pub struct CompletionRegistry {
    specs: BTreeMap<String, CompletionSpec>,
}

impl CompletionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_wordlist(&mut self, cmd: String, wordlist: String) {
        self.specs.insert(cmd, CompletionSpec::Wordlist(wordlist));
    }

    pub fn register_command(&mut self, cmd: String, helper_cmd: String) {
        self.specs.insert(cmd, CompletionSpec::Command(helper_cmd));
    }

    pub fn remove(&mut self, cmd: &str) -> bool {
        self.specs.remove(cmd).is_some()
    }

    pub fn clear(&mut self) {
        self.specs.clear();
    }

    pub fn get(&self, cmd: &str) -> Option<&CompletionSpec> {
        self.specs.get(cmd)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &CompletionSpec)> {
        self.specs.iter()
    }

    /// Return sorted, deduplicated candidate words for `cmd`,
    /// or `None` if `cmd` has no registered programmable completion spec.
    pub fn complete(
        &self,
        cmd: &str,
        cur_word: &str,
        prev_word: &str,
        comp_line: &str,
    ) -> Option<Vec<String>> {
        let spec = self.specs.get(cmd)?;
        let mut matches = BTreeSet::new();

        match spec {
            CompletionSpec::Wordlist(wordlist) => {
                for word in wordlist.split_whitespace() {
                    if word.starts_with(cur_word) {
                        matches.insert(word.to_string());
                    }
                }
            }
            CompletionSpec::Command(helper) => {
                let mut parts = helper.split_whitespace();
                let Some(prog) = parts.next() else {
                    return Some(Vec::new());
                };
                let exe = path::find_in_path(prog).unwrap_or_else(|| prog.into());
                let mut command = Command::new(exe);
                for extra in parts {
                    command.arg(extra);
                }
                command
                    .arg(cmd)
                    .arg(cur_word)
                    .arg(prev_word)
                    .env("COMP_LINE", comp_line)
                    .env("COMP_POINT", comp_line.len().to_string());

                if let Ok(output) = command.output() {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    for line in stdout.lines() {
                        let trimmed = line.trim_end_matches('\r');
                        if !trimmed.is_empty() && trimmed.starts_with(cur_word) {
                            matches.insert(trimmed.to_string());
                        }
                    }
                }
            }
        }

        Some(matches.into_iter().collect())
    }
}
