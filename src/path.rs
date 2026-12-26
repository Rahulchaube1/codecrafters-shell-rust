use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Check if a path is an executable regular file.
pub fn is_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Find the first executable matching `name` across `PATH`.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return if is_executable(&p) { Some(p) } else { None };
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Return all sorted, deduplicated executable names matching `prefix` from builtins and `PATH`.
pub fn complete_command_names(prefix: &str, builtins: &[&str]) -> Vec<String> {
    let mut matches = BTreeSet::new();

    for &b in builtins {
        if b.starts_with(prefix) {
            matches.insert(b.to_string());
        }
    }

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let fname = entry.file_name();
                let Some(name_str) = fname.to_str() else {
                    continue;
                };
                if name_str.starts_with(prefix) && is_executable(&entry.path()) {
                    matches.insert(name_str.to_string());
                }
            }
        }
    }

    matches.into_iter().collect()
}

/// Compute the longest common prefix of a non-empty sorted list of strings.
pub fn longest_common_prefix(items: &[String]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let last = items.last().unwrap();
    first
        .chars()
        .zip(last.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a)
        .collect()
}

/// A filename/directory Tab-completion candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilenameMatch {
    /// Full argument token including any directory prefix (e.g. `dir/sub/` or `dir/file.txt`).
    pub full_token: String,
    /// Basename for double-Tab listing (with trailing `/` for directories).
    pub display_name: String,
    pub is_dir: bool,
}

/// Complete file and directory names for `arg_prefix` (supports nested paths like `dir/sub/fi`).
pub fn complete_filenames(arg_prefix: &str) -> Vec<FilenameMatch> {
    let (dir_prefix, file_prefix, search_dir) = if let Some(slash) = arg_prefix.rfind('/') {
        let dp = &arg_prefix[..=slash];
        let fp = &arg_prefix[slash + 1..];
        (dp, fp, Path::new(dp))
    } else {
        ("", arg_prefix, Path::new("."))
    };

    let Ok(entries) = fs::read_dir(search_dir) else {
        return Vec::new();
    };

    let mut matches = Vec::new();
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let Some(name_str) = fname.to_str() else {
            continue;
        };
        if !name_str.starts_with(file_prefix) {
            continue;
        }
        let is_dir = entry.path().is_dir();
        let display_name = if is_dir {
            format!("{name_str}/")
        } else {
            name_str.to_string()
        };
        let full_token = format!("{dir_prefix}{display_name}");
        matches.push(FilenameMatch {
            full_token,
            display_name,
            is_dir,
        });
    }

    matches.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    matches
}
