use std::process;

use codecrafters_shell::builtins::BuiltinAction;
use codecrafters_shell::completion::CompletionRegistry;
use codecrafters_shell::executor;
use codecrafters_shell::history::History;
use codecrafters_shell::line_editor;
use codecrafters_shell::parser;

fn main() {
    let mut history = History::load_from_env();
    let mut completions = CompletionRegistry::new();

    loop {
        let line = match line_editor::read_command_line(&history, &completions) {
            Ok(Some(l)) => l,
            Ok(None) => {
                history.save_to_env();
                break;
            }
            Err(_) => {
                history.save_to_env();
                break;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        history.push(line.clone());

        let pipeline = match parser::parse_pipeline(&line) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{e}");
                continue;
            }
        };

        if let BuiltinAction::Exit(code) =
            executor::execute_pipeline(&pipeline, &mut history, &mut completions)
        {
            history.save_to_env();
            process::exit(code);
        }
    }
}
