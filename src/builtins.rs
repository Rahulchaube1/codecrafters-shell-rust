use std::env;
use std::io::Write;
use std::path::Path;

use crate::completion::CompletionRegistry;
use crate::history::History;
use crate::path;

/// All shell builtins recognized by `type`, execution, and Tab completion.
pub const BUILTINS: &[&str] = &["echo", "exit", "type", "pwd", "cd", "history", "complete"];

pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

/// Outcome of running a builtin command.
pub enum BuiltinAction {
    Continue,
    Exit(i32),
}

/// Execute a builtin writing to arbitrary `stdout` and `stderr` sinks
/// (supports normal terminal output, file redirections, and pipelines).
pub fn run_builtin(
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    history: &mut History,
    completions: &mut CompletionRegistry,
) -> BuiltinAction {
    if args.is_empty() {
        return BuiltinAction::Continue;
    }

    match args[0].as_str() {
        "exit" => {
            let code = args
                .get(1)
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(0);
            BuiltinAction::Exit(code)
        }
        "echo" => {
            let line = args[1..].join(" ");
            let _ = writeln!(stdout, "{line}");
            let _ = stdout.flush();
            BuiltinAction::Continue
        }
        "pwd" => {
            match env::current_dir() {
                Ok(dir) => {
                    let _ = writeln!(stdout, "{}", dir.display());
                    let _ = stdout.flush();
                }
                Err(e) => {
                    let _ = writeln!(stderr, "pwd: {e}");
                }
            }
            BuiltinAction::Continue
        }
        "cd" => {
            let target = args.get(1).map(|s| s.as_str()).unwrap_or("~");
            let resolved = if target == "~" {
                env::var("HOME").unwrap_or_else(|_| "/".to_string())
            } else if let Some(rest) = target.strip_prefix("~/") {
                let home = env::var("HOME").unwrap_or_else(|_| "/".to_string());
                format!("{home}/{rest}")
            } else {
                target.to_string()
            };
            if env::set_current_dir(&resolved).is_err() {
                let _ = writeln!(stderr, "cd: {target}: No such file or directory");
                let _ = stderr.flush();
            }
            BuiltinAction::Continue
        }
        "type" => {
            for name in &args[1..] {
                if is_builtin(name) {
                    let _ = writeln!(stdout, "{name} is a shell builtin");
                } else if let Some(full) = path::find_in_path(name) {
                    let _ = writeln!(stdout, "{name} is {}", full.display());
                } else {
                    let _ = writeln!(stdout, "{name}: not found");
                }
            }
            let _ = stdout.flush();
            BuiltinAction::Continue
        }
        "history" => {
            if args.len() >= 3 {
                match args[1].as_str() {
                    "-r" => {
                        if let Err(e) = history.read_file(Path::new(&args[2])) {
                            let _ = writeln!(stderr, "{e}");
                        }
                        return BuiltinAction::Continue;
                    }
                    "-w" => {
                        if let Err(e) = history.write_file(Path::new(&args[2])) {
                            let _ = writeln!(stderr, "{e}");
                        }
                        return BuiltinAction::Continue;
                    }
                    "-a" => {
                        if let Err(e) = history.append_file(Path::new(&args[2])) {
                            let _ = writeln!(stderr, "{e}");
                        }
                        return BuiltinAction::Continue;
                    }
                    _ => {}
                }
            }
            let entries = history.entries();
            let start = if let Some(n_str) = args.get(1) {
                if let Ok(n) = n_str.parse::<usize>() {
                    entries.len().saturating_sub(n)
                } else {
                    0
                }
            } else {
                0
            };
            for (idx, entry) in entries.iter().enumerate().skip(start) {
                let _ = writeln!(stdout, "{:>5}  {entry}", idx + 1);
            }
            let _ = stdout.flush();
            BuiltinAction::Continue
        }
        "complete" => {
            handle_complete(&args[1..], stdout, stderr, completions);
            BuiltinAction::Continue
        }
        _ => BuiltinAction::Continue,
    }
}

fn handle_complete(
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    completions: &mut CompletionRegistry,
) {
    if args.is_empty() {
        for (cmd, spec) in completions.iter() {
            let _ = writeln!(stdout, "{}", spec.format_for_print(cmd));
        }
        let _ = stdout.flush();
        return;
    }

    match args[0].as_str() {
        "-p" => {
            if args.len() == 1 {
                for (cmd, spec) in completions.iter() {
                    let _ = writeln!(stdout, "{}", spec.format_for_print(cmd));
                }
            } else {
                for cmd in &args[1..] {
                    if let Some(spec) = completions.get(cmd) {
                        let _ = writeln!(stdout, "{}", spec.format_for_print(cmd));
                    } else {
                        let _ = writeln!(stderr, "complete: {cmd}: no completion specification");
                    }
                }
            }
            let _ = stdout.flush();
            let _ = stderr.flush();
        }
        "-W" => {
            if args.len() < 3 {
                let _ = writeln!(stderr, "complete: -W: option requires an argument");
                let _ = stderr.flush();
                return;
            }
            let wordlist = &args[1];
            for cmd in &args[2..] {
                completions.register_wordlist(cmd.clone(), wordlist.clone());
            }
        }
        "-C" => {
            if args.len() < 3 {
                let _ = writeln!(stderr, "complete: -C: option requires an argument");
                let _ = stderr.flush();
                return;
            }
            let helper = &args[1];
            for cmd in &args[2..] {
                completions.register_command(cmd.clone(), helper.clone());
            }
        }
        "-r" => {
            if args.len() == 1 {
                completions.clear();
            } else {
                for cmd in &args[1..] {
                    if !completions.remove(cmd) {
                        let _ = writeln!(stderr, "complete: {cmd}: no completion specification");
                    }
                }
                let _ = stderr.flush();
            }
        }
        _ => {
            for cmd in args {
                if let Some(spec) = completions.get(cmd) {
                    let _ = writeln!(stdout, "{}", spec.format_for_print(cmd));
                } else {
                    let _ = writeln!(stderr, "complete: {cmd}: no completion specification");
                }
            }
            let _ = stdout.flush();
            let _ = stderr.flush();
        }
    }
}
