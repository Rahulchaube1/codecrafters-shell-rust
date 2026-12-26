# CodeCrafters Shell (Rust — Zero Dependencies)

A clean, modular, zero-dependency POSIX-style shell in pure Rust (`std` only) covering every stage and extension of CodeCrafters **Build your own Shell**:

- **Core**: REPL, `exit`, `echo`, `type`, `PATH` executable discovery (with Unix executable-bit check), external program execution (`arg0` preserved)
- **Navigation**: `pwd`, `cd` (absolute, relative, `~` home directory)
- **Quoting**: single quotes, double quotes, backslash escapes, adjacent segment concatenation
- **Redirection**: `>`, `1>`, `2>`, `>>`, `1>>`, `2>>` for both builtins and external commands
- **Autocompletion**: raw-mode TTY Tab completion (builtins + `PATH` executables, LCP extension, bell + double-Tab listing)
- **Pipelines**: concurrent multi-stage OS pipelines (`cmd1 | cmd2 | cmd3 ...`) across external programs and builtins
- **History**: `history [n]`, `history -r/-w/-a`, Up/Down arrow navigation, and `$HISTFILE` startup/exit persistence
