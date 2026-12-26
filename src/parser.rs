/// POSIX-style command line tokenizer, redirection parser, and pipeline splitter.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub path: String,
    pub append: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub args: Vec<String>,
    pub stdout: Option<Redirect>,
    pub stderr: Option<Redirect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Pipe,
    StdoutTrunc,
    StdoutAppend,
    StderrTrunc,
    StderrAppend,
}

/// Parse a raw input line into a pipeline of `CommandSpec`s.
/// Returns an empty vector for blank/whitespace-only lines.
pub fn parse_pipeline(input: &str) -> Result<Vec<CommandSpec>, String> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Ok(Vec::new());
    }

    let mut pipeline = Vec::new();
    let mut current_args = Vec::new();
    let mut current_stdout: Option<Redirect> = None;
    let mut current_stderr: Option<Redirect> = None;

    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Word(w) => {
                current_args.push(w.clone());
                i += 1;
            }
            Token::StdoutTrunc | Token::StdoutAppend | Token::StderrTrunc | Token::StderrAppend => {
                let kind = tokens[i].clone();
                i += 1;
                let Some(Token::Word(path)) = tokens.get(i) else {
                    return Err("syntax error near unexpected token `newline'".to_string());
                };
                match kind {
                    Token::StdoutTrunc => {
                        current_stdout = Some(Redirect {
                            path: path.clone(),
                            append: false,
                        });
                    }
                    Token::StdoutAppend => {
                        current_stdout = Some(Redirect {
                            path: path.clone(),
                            append: true,
                        });
                    }
                    Token::StderrTrunc => {
                        current_stderr = Some(Redirect {
                            path: path.clone(),
                            append: false,
                        });
                    }
                    Token::StderrAppend => {
                        current_stderr = Some(Redirect {
                            path: path.clone(),
                            append: true,
                        });
                    }
                    _ => unreachable!(),
                }
                i += 1;
            }
            Token::Pipe => {
                if current_args.is_empty() {
                    return Err("syntax error near unexpected token `|'".to_string());
                }
                pipeline.push(CommandSpec {
                    args: std::mem::take(&mut current_args),
                    stdout: current_stdout.take(),
                    stderr: current_stderr.take(),
                });
                i += 1;
            }
        }
    }

    if !current_args.is_empty() || current_stdout.is_some() || current_stderr.is_some() {
        pipeline.push(CommandSpec {
            args: current_args,
            stdout: current_stdout,
            stderr: current_stderr,
        });
    }

    Ok(pipeline)
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_word = false;

    while i < len {
        let c = chars[i];

        if c.is_ascii_whitespace() {
            if in_word {
                tokens.push(Token::Word(std::mem::take(&mut current)));
                in_word = false;
            }
            i += 1;
            continue;
        }

        // Unquoted pipe operator
        if c == '|' {
            if in_word {
                tokens.push(Token::Word(std::mem::take(&mut current)));
                in_word = false;
            }
            tokens.push(Token::Pipe);
            i += 1;
            continue;
        }

        // Unquoted redirection operators: >, >>, 1>, 1>>, 2>, 2>>
        if c == '>' {
            if in_word {
                tokens.push(Token::Word(std::mem::take(&mut current)));
                in_word = false;
            }
            if i + 1 < len && chars[i + 1] == '>' {
                tokens.push(Token::StdoutAppend);
                i += 2;
            } else {
                tokens.push(Token::StdoutTrunc);
                i += 1;
            }
            continue;
        }

        if !in_word && (c == '1' || c == '2') && i + 1 < len && chars[i + 1] == '>' {
            let is_err = c == '2';
            if i + 2 < len && chars[i + 2] == '>' {
                tokens.push(if is_err {
                    Token::StderrAppend
                } else {
                    Token::StdoutAppend
                });
                i += 3;
            } else {
                tokens.push(if is_err {
                    Token::StderrTrunc
                } else {
                    Token::StdoutTrunc
                });
                i += 2;
            }
            continue;
        }

        // Single-quoted segment: everything literal until closing '\''
        if c == '\'' {
            in_word = true;
            i += 1;
            while i < len && chars[i] != '\'' {
                current.push(chars[i]);
                i += 1;
            }
            if i >= len {
                return Err("unterminated single quote".to_string());
            }
            i += 1; // skip closing '\''
            continue;
        }

        // Double-quoted segment: backslash escapes only ", \, $, `, \n
        if c == '"' {
            in_word = true;
            i += 1;
            while i < len && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < len {
                    let next = chars[i + 1];
                    if matches!(next, '"' | '\\' | '$' | '`' | '\n') {
                        current.push(next);
                        i += 2;
                        continue;
                    }
                }
                current.push(chars[i]);
                i += 1;
            }
            if i >= len {
                return Err("unterminated double quote".to_string());
            }
            i += 1; // skip closing '"'
            continue;
        }

        // Backslash outside quotes escapes the next character literally
        if c == '\\' {
            in_word = true;
            if i + 1 < len {
                current.push(chars[i + 1]);
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        in_word = true;
        current.push(c);
        i += 1;
    }

    if in_word {
        tokens.push(Token::Word(current));
    }

    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quotes_and_escapes() {
        let p = parse_pipeline(r#"echo 'hello   world' "a\"b\\c" foo\ bar"#).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].args, vec!["echo", "hello   world", r#"a"b\c"#, "foo bar"]);
    }

    #[test]
    fn parses_redirections_and_pipelines() {
        let p = parse_pipeline("cat file.txt 2>> err.log | grep foo > out.txt").unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].args, vec!["cat", "file.txt"]);
        assert_eq!(
            p[0].stderr,
            Some(Redirect {
                path: "err.log".to_string(),
                append: true
            })
        );
        assert_eq!(p[1].args, vec!["grep", "foo"]);
        assert_eq!(
            p[1].stdout,
            Some(Redirect {
                path: "out.txt".to_string(),
                append: false
            })
        );
    }
}
