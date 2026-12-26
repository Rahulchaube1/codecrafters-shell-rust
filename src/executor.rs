use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::process::{Child, Command, Stdio};
use std::thread;

use crate::builtins::{is_builtin, run_builtin, BuiltinAction};
use crate::completion::CompletionRegistry;
use crate::history::History;
use crate::parser::{CommandSpec, Redirect};
use crate::path;

/// Open a redirection target file (creating or truncating/appending as specified).
fn open_redirect(redir: &Redirect) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.create(true).write(true);
    if redir.append {
        opts.append(true);
    } else {
        opts.truncate(true);
    }
    opts.open(&redir.path)
}

/// Create a connected OS pipe `(reader_file, writer_file)` with `O_CLOEXEC` so child
/// processes never inherit unrelated pipe write-ends (preventing pipeline EOF deadlocks).
#[cfg(target_os = "linux")]
fn create_os_pipe() -> io::Result<(File, File)> {
    use std::os::fd::FromRawFd;
    const O_CLOEXEC: i32 = 0x80000;
    extern "C" {
        fn pipe2(fds: *mut i32, flags: i32) -> i32;
    }
    let mut fds = [0i32; 2];
    let rc = unsafe { pipe2(fds.as_mut_ptr(), O_CLOEXEC) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let reader = unsafe { File::from_raw_fd(fds[0]) };
    let writer = unsafe { File::from_raw_fd(fds[1]) };
    Ok((reader, writer))
}

#[cfg(all(unix, not(target_os = "linux")))]
fn create_os_pipe() -> io::Result<(File, File)> {
    use std::os::fd::FromRawFd;
    extern "C" {
        fn pipe(fds: *mut i32) -> i32;
    }
    let mut fds = [0i32; 2];
    let rc = unsafe { pipe(fds.as_mut_ptr()) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let reader = unsafe { File::from_raw_fd(fds[0]) };
    let writer = unsafe { File::from_raw_fd(fds[1]) };
    Ok((reader, writer))
}

/// Execute a parsed pipeline (single command or multi-stage pipeline).
pub fn execute_pipeline(
    pipeline: &[CommandSpec],
    history: &mut History,
    completions: &mut CompletionRegistry,
) -> BuiltinAction {
    if pipeline.is_empty() {
        return BuiltinAction::Continue;
    }

    if pipeline.len() == 1 {
        return execute_single(&pipeline[0], history, completions);
    }

    execute_multi_stage(pipeline, history, completions);
    BuiltinAction::Continue
}

fn execute_single(
    cmd: &CommandSpec,
    history: &mut History,
    completions: &mut CompletionRegistry,
) -> BuiltinAction {
    if cmd.args.is_empty() {
        // Still create redirected files if specified with no command.
        if let Some(r) = &cmd.stdout {
            let _ = open_redirect(r);
        }
        if let Some(r) = &cmd.stderr {
            let _ = open_redirect(r);
        }
        return BuiltinAction::Continue;
    }

    let name = &cmd.args[0];

    if is_builtin(name) {
        let mut out_file = match &cmd.stdout {
            Some(r) => match open_redirect(r) {
                Ok(f) => Some(f),
                Err(e) => {
                    eprintln!("{}: {e}", r.path);
                    return BuiltinAction::Continue;
                }
            },
            None => None,
        };
        let mut err_file = match &cmd.stderr {
            Some(r) => match open_redirect(r) {
                Ok(f) => Some(f),
                Err(e) => {
                    eprintln!("{}: {e}", r.path);
                    return BuiltinAction::Continue;
                }
            },
            None => None,
        };

        let mut std_out = io::stdout();
        let mut std_err = io::stderr();
        let out_sink: &mut dyn Write = match out_file.as_mut() {
            Some(f) => f,
            None => &mut std_out,
        };
        let err_sink: &mut dyn Write = match err_file.as_mut() {
            Some(f) => f,
            None => &mut std_err,
        };
        return run_builtin(&cmd.args, out_sink, err_sink, history, completions);
    }

    let Some(exe_path) = path::find_in_path(name) else {
        eprintln!("{name}: command not found");
        return BuiltinAction::Continue;
    };

    let mut command = Command::new(&exe_path);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.arg0(name);
    }
    command.args(&cmd.args[1..]);

    if let Some(r) = &cmd.stdout {
        match open_redirect(r) {
            Ok(f) => {
                command.stdout(Stdio::from(f));
            }
            Err(e) => {
                eprintln!("{}: {e}", r.path);
                return BuiltinAction::Continue;
            }
        }
    }
    if let Some(r) = &cmd.stderr {
        match open_redirect(r) {
            Ok(f) => {
                command.stderr(Stdio::from(f));
            }
            Err(e) => {
                eprintln!("{}: {e}", r.path);
                return BuiltinAction::Continue;
            }
        }
    }

    match command.status() {
        Ok(_) => {}
        Err(e) => eprintln!("{name}: {e}"),
    }
    BuiltinAction::Continue
}

#[cfg(unix)]
fn execute_multi_stage(
    pipeline: &[CommandSpec],
    history: &mut History,
    completions: &mut CompletionRegistry,
) {
    let n = pipeline.len();
    let mut prev_read: Option<File> = None;
    let mut children: Vec<Child> = Vec::new();
    let mut threads: Vec<thread::JoinHandle<()>> = Vec::new();

    for (idx, cmd) in pipeline.iter().enumerate() {
        let is_last = idx + 1 == n;
        let (next_read, next_write) = if !is_last {
            match create_os_pipe() {
                Ok((r, w)) => (Some(r), Some(w)),
                Err(e) => {
                    eprintln!("pipe error: {e}");
                    break;
                }
            }
        } else {
            (None, None)
        };

        let stdin_file = prev_read.take();
        prev_read = next_read;

        if cmd.args.is_empty() {
            drop(stdin_file);
            drop(next_write);
            continue;
        }

        let name = &cmd.args[0];

        if is_builtin(name) {
            // Run builtin in a thread with its own output pipe so upstream/downstream run concurrently.
            let args_clone = cmd.args.clone();
            let stdout_redir = cmd.stdout.clone();
            let stderr_redir = cmd.stderr.clone();
            let history_snapshot = history.entries().to_vec();
            let mut local_completions = completions.clone();
            let handle = thread::spawn(move || {
                drop(stdin_file);

                let mut out_file = match stdout_redir {
                    Some(r) => open_redirect(&r).ok(),
                    None => next_write,
                };
                let mut err_file = stderr_redir.and_then(|r| open_redirect(&r).ok());

                let mut std_out = io::stdout();
                let mut std_err = io::stderr();
                let out_sink: &mut dyn Write = match out_file.as_mut() {
                    Some(f) => f,
                    None => &mut std_out,
                };
                let err_sink: &mut dyn Write = match err_file.as_mut() {
                    Some(f) => f,
                    None => &mut std_err,
                };
                let mut local_hist = History::new();
                for entry in history_snapshot {
                    local_hist.push(entry);
                }
                let _ = run_builtin(
                    &args_clone,
                    out_sink,
                    err_sink,
                    &mut local_hist,
                    &mut local_completions,
                );
            });
            threads.push(handle);
            continue;
        }

        let Some(exe_path) = path::find_in_path(name) else {
            eprintln!("{name}: command not found");
            drop(stdin_file);
            drop(next_write);
            continue;
        };

        let mut command = Command::new(&exe_path);
        {
            use std::os::unix::process::CommandExt;
            command.arg0(name);
        }
        command.args(&cmd.args[1..]);

        if let Some(f) = stdin_file {
            command.stdin(Stdio::from(f));
        }

        if let Some(r) = &cmd.stdout {
            if let Ok(f) = open_redirect(r) {
                command.stdout(Stdio::from(f));
            }
            drop(next_write);
        } else if let Some(w) = next_write {
            command.stdout(Stdio::from(w));
        }

        if let Some(r) = &cmd.stderr {
            if let Ok(f) = open_redirect(r) {
                command.stderr(Stdio::from(f));
            }
        }

        match command.spawn() {
            Ok(child) => children.push(child),
            Err(e) => eprintln!("{name}: {e}"),
        }
    }

    drop(prev_read);

    for mut child in children {
        let _ = child.wait();
    }
    for handle in threads {
        let _ = handle.join();
    }
}

#[cfg(not(unix))]
fn execute_multi_stage(
    pipeline: &[CommandSpec],
    history: &mut History,
    completions: &mut CompletionRegistry,
) {
    if let Some(last) = pipeline.last() {
        let _ = execute_single(last, history, completions);
    }
}
