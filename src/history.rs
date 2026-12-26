use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

/// In-memory shell command history with `HISTFILE` and `-r`/`-w`/`-a` persistence.
#[derive(Debug, Default)]
pub struct History {
    entries: Vec<String>,
    /// Index of the first entry not yet appended via `history -a`.
    last_appended: usize,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// Load initial history from `$HISTFILE` if set and readable.
    pub fn load_from_env() -> Self {
        let mut h = Self::new();
        if let Ok(path) = env::var("HISTFILE") {
            if !path.is_empty() {
                let _ = h.read_file(Path::new(&path));
                h.last_appended = h.entries.len();
            }
        }
        h
    }

    /// Persist history to `$HISTFILE` on exit if set.
    pub fn save_to_env(&mut self) {
        if let Ok(path) = env::var("HISTFILE") {
            if !path.is_empty() {
                let _ = self.write_file(Path::new(&path));
            }
        }
    }

    pub fn push(&mut self, line: String) {
        if !line.trim().is_empty() {
            self.entries.push(line);
        }
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// `history -r <path>`: append non-empty lines from file into memory.
    pub fn read_file(&mut self, path: &Path) -> Result<(), String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("history: {}: {e}", path.display()))?;
        for line in content.lines() {
            if !line.trim().is_empty() {
                self.entries.push(line.to_string());
            }
        }
        Ok(())
    }

    /// `history -w <path>`: overwrite file with all in-memory history entries.
    pub fn write_file(&mut self, path: &Path) -> Result<(), String> {
        let mut out = String::new();
        for entry in &self.entries {
            out.push_str(entry);
            out.push('\n');
        }
        fs::write(path, out).map_err(|e| format!("history: {}: {e}", path.display()))?;
        self.last_appended = self.entries.len();
        Ok(())
    }

    /// `history -a <path>`: append only entries added since the last append/write.
    pub fn append_file(&mut self, path: &Path) -> Result<(), String> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| format!("history: {}: {e}", path.display()))?;
        for entry in &self.entries[self.last_appended..] {
            writeln!(file, "{entry}")
                .map_err(|e| format!("history: {}: {e}", path.display()))?;
        }
        self.last_appended = self.entries.len();
        Ok(())
    }
}
