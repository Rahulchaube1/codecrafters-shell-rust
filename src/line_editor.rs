use std::io::{self, BufRead, Read, Write};

use crate::builtins::BUILTINS;
use crate::completion::CompletionRegistry;
use crate::history::History;
use crate::path;

/// Read a single command line with `$ ` prompt, supporting raw-mode Tab completion
/// and Up/Down history navigation on Linux TTYs, and falling back to line-buffered stdin otherwise.
pub fn read_command_line(
    history: &History,
    completions: &CompletionRegistry,
) -> io::Result<Option<String>> {
    print!("$ ");
    io::stdout().flush()?;

    #[cfg(target_os = "linux")]
    {
        if is_stdin_tty() {
            return read_tty_line(history, completions);
        }
    }

    let _ = completions;
    let mut line = String::new();
    let n = io::stdin().lock().read_line(&mut line)?;
    if n == 0 {
        return Ok(None);
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(Some(line))
}

#[cfg(target_os = "linux")]
mod linux_tty {
    use std::io;

    const STDIN_FD: i32 = 0;
    const TCSANOW: i32 = 0;
    const ICANON: u32 = 0x0000_0002;
    const ECHO: u32 = 0x0000_0008;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Termios {
        c_iflag: u32,
        c_oflag: u32,
        c_cflag: u32,
        c_lflag: u32,
        c_line: u8,
        c_cc: [u8; 32],
        c_ispeed: u32,
        c_ospeed: u32,
    }

    extern "C" {
        fn isatty(fd: i32) -> i32;
        fn tcgetattr(fd: i32, termios_p: *mut Termios) -> i32;
        fn tcsetattr(fd: i32, optional_actions: i32, termios_p: *const Termios) -> i32;
    }

    pub fn is_stdin_tty() -> bool {
        unsafe { isatty(STDIN_FD) != 0 }
    }

    pub struct RawModeGuard {
        orig: Termios,
    }

    impl RawModeGuard {
        pub fn enter() -> io::Result<Self> {
            let mut orig = unsafe { std::mem::zeroed::<Termios>() };
            if unsafe { tcgetattr(STDIN_FD, &mut orig) } != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = orig;
            raw.c_lflag &= !(ICANON | ECHO);
            if unsafe { tcsetattr(STDIN_FD, TCSANOW, &raw) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { orig })
        }
    }

    impl Drop for RawModeGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = tcsetattr(STDIN_FD, TCSANOW, &self.orig);
            }
        }
    }
}

#[cfg(target_os = "linux")]
use linux_tty::{is_stdin_tty, RawModeGuard};

#[cfg(target_os = "linux")]
fn read_tty_line(
    history: &History,
    completions: &CompletionRegistry,
) -> io::Result<Option<String>> {
    let _guard = RawModeGuard::enter()?;
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout();

    let mut buffer = String::new();
    let mut saved_draft = String::new();
    let mut hist_pos: Option<usize> = None;
    let mut tab_pressed = false;
    let mut byte = [0u8; 1];

    loop {
        let n = stdin.read(&mut byte)?;
        if n == 0 {
            if buffer.is_empty() {
                return Ok(None);
            }
            return Ok(Some(buffer));
        }

        match byte[0] {
            b'\n' | b'\r' => {
                stdout.write_all(b"\n")?;
                stdout.flush()?;
                return Ok(Some(buffer));
            }
            0x04 => {
                // Ctrl+D
                if buffer.is_empty() {
                    return Ok(None);
                }
            }
            0x7f | 0x08 => {
                // Backspace
                tab_pressed = false;
                if buffer.pop().is_some() {
                    stdout.write_all(b"\x08 \x08")?;
                    stdout.flush()?;
                }
            }
            b'\t' => {
                if let Some(last_space) = buffer.rfind(' ') {
                    // Argument completion: programmable completion first, then filename completion.
                    let arg_prefix = buffer[last_space + 1..].to_string();
                    let arg_len = arg_prefix.len();
                    let before = &buffer[..last_space];
                    let cmd_name = before.split_whitespace().next().unwrap_or("").to_string();
                    let prev_word = before
                        .split_whitespace()
                        .last()
                        .unwrap_or(&cmd_name)
                        .to_string();

                    if let Some(prog_matches) =
                        completions.complete(&cmd_name, &arg_prefix, &prev_word, &buffer)
                    {
                        apply_word_completion(
                            &mut buffer,
                            arg_len,
                            &prog_matches,
                            &mut tab_pressed,
                            &mut stdout,
                        )?;
                    } else {
                        let file_matches = path::complete_filenames(&arg_prefix);
                        match file_matches.len() {
                            0 => {
                                stdout.write_all(b"\x07")?;
                                stdout.flush()?;
                                tab_pressed = false;
                            }
                            1 => {
                                let m = &file_matches[0];
                                let suffix = &m.full_token[arg_len..];
                                buffer.push_str(suffix);
                                if !m.is_dir {
                                    buffer.push(' ');
                                    write!(stdout, "{suffix} ")?;
                                } else {
                                    write!(stdout, "{suffix}")?;
                                }
                                stdout.flush()?;
                                tab_pressed = false;
                            }
                            _ => {
                                let full_tokens: Vec<String> = file_matches
                                    .iter()
                                    .map(|m| m.full_token.clone())
                                    .collect();
                                let lcp = path::longest_common_prefix(&full_tokens);
                                if lcp.len() > arg_len {
                                    let suffix = &lcp[arg_len..];
                                    buffer.push_str(suffix);
                                    write!(stdout, "{suffix}")?;
                                    stdout.flush()?;
                                    tab_pressed = false;
                                } else if !tab_pressed {
                                    stdout.write_all(b"\x07")?;
                                    stdout.flush()?;
                                    tab_pressed = true;
                                } else {
                                    let listing: Vec<&str> = file_matches
                                        .iter()
                                        .map(|m| m.display_name.as_str())
                                        .collect();
                                    write!(stdout, "\n{}\n$ {buffer}", listing.join("  "))?;
                                    stdout.flush()?;
                                    tab_pressed = false;
                                }
                            }
                        }
                    }
                } else {
                    // Command-name Tab completion (builtins + PATH executables)
                    let matches = path::complete_command_names(&buffer, BUILTINS);
                    let buf_len = buffer.len();
                    apply_word_completion(
                        &mut buffer,
                        buf_len,
                        &matches,
                        &mut tab_pressed,
                        &mut stdout,
                    )?;
                }
            }
            0x1b => {
                // ANSI escape sequence (e.g., Up/Down arrow keys: ESC [ A / ESC [ B)
                tab_pressed = false;
                let mut seq = [0u8; 2];
                if stdin.read_exact(&mut seq).is_ok() && seq[0] == b'[' {
                    let entries = history.entries();
                    match seq[1] {
                        b'A' => {
                            // Up arrow
                            if !entries.is_empty() {
                                let new_pos = match hist_pos {
                                    None => {
                                        saved_draft = buffer.clone();
                                        entries.len() - 1
                                    }
                                    Some(0) => 0,
                                    Some(p) => p - 1,
                                };
                                hist_pos = Some(new_pos);
                                buffer = entries[new_pos].clone();
                                write!(stdout, "\r$ {buffer}\x1b[K")?;
                                stdout.flush()?;
                            }
                        }
                        b'B' => {
                            // Down arrow
                            if let Some(p) = hist_pos {
                                if p + 1 < entries.len() {
                                    hist_pos = Some(p + 1);
                                    buffer = entries[p + 1].clone();
                                } else {
                                    hist_pos = None;
                                    buffer = saved_draft.clone();
                                }
                                write!(stdout, "\r$ {buffer}\x1b[K")?;
                                stdout.flush()?;
                            }
                        }
                        _ => {}
                    }
                }
            }
            b if b >= 0x20 => {
                tab_pressed = false;
                let ch = b as char;
                buffer.push(ch);
                stdout.write_all(&[b])?;
                stdout.flush()?;
            }
            _ => {}
        }
    }
}

#[cfg(target_os = "linux")]
fn apply_word_completion(
    buffer: &mut String,
    prefix_len: usize,
    matches: &[String],
    tab_pressed: &mut bool,
    stdout: &mut io::Stdout,
) -> io::Result<()> {
    match matches.len() {
        0 => {
            stdout.write_all(b"\x07")?;
            stdout.flush()?;
            *tab_pressed = false;
        }
        1 => {
            let full = &matches[0];
            let suffix = &full[prefix_len..];
            buffer.push_str(suffix);
            buffer.push(' ');
            write!(stdout, "{suffix} ")?;
            stdout.flush()?;
            *tab_pressed = false;
        }
        _ => {
            let lcp = path::longest_common_prefix(matches);
            if lcp.len() > prefix_len {
                let suffix = &lcp[prefix_len..];
                buffer.push_str(suffix);
                write!(stdout, "{suffix}")?;
                stdout.flush()?;
                *tab_pressed = false;
            } else if !*tab_pressed {
                stdout.write_all(b"\x07")?;
                stdout.flush()?;
                *tab_pressed = true;
            } else {
                let listing = matches.join("  ");
                write!(stdout, "\n{listing}\n$ {buffer}")?;
                stdout.flush()?;
                *tab_pressed = false;
            }
        }
    }
    Ok(())
}
