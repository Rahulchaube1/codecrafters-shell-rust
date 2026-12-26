use std::io::Write;
use std::process::{Command, Stdio};

fn run_shell(input: &str) -> (String, String, i32) {
    let bin = env!("CARGO_BIN_EXE_codecrafters-shell");
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn shell");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn builtins_quoting_navigation_and_redirection() {
    let dir = std::env::temp_dir().join(format!("shell_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out_file = dir.join("out.txt");
    let err_file = dir.join("err.txt");

    let script = format!(
        "echo 'hello   world' \"a\\\"b\\\\c\"\n\
         type echo\n\
         type nonexistent_xyz_cmd\n\
         cd {}\n\
         pwd\n\
         echo line1 > {}\n\
         echo line2 >> {}\n\
         cd /definitely_missing_dir_xyz 2> {}\n\
         exit 0\n",
        dir.display(),
        out_file.display(),
        out_file.display(),
        err_file.display()
    );

    let (stdout, _stderr, code) = run_shell(&script);
    assert_eq!(code, 0);
    assert!(stdout.contains("hello   world a\"b\\c\n"));
    assert!(stdout.contains("echo is a shell builtin\n"));
    assert!(stdout.contains("nonexistent_xyz_cmd: not found\n"));
    assert!(stdout.contains(&format!("{}\n", dir.display())));

    let out_content = std::fs::read_to_string(&out_file).unwrap();
    assert_eq!(out_content, "line1\nline2\n");
    let err_content = std::fs::read_to_string(&err_file).unwrap();
    assert!(err_content.contains("No such file or directory"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multi_stage_pipelines_with_builtins_and_externals() {
    let script = "echo hello world | tr a-z A-Z | rev\n\
                  type echo | wc -w\n\
                  exit 0\n";
    let (stdout, _stderr, code) = run_shell(script);
    assert_eq!(code, 0);
    assert!(stdout.contains("DLROW OLLEH\n"));
    assert!(stdout.contains("5\n"));
}

#[test]
fn history_listing_and_file_operations() {
    let dir = std::env::temp_dir().join(format!("shell_hist_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let hist_file = dir.join("hist.txt");

    let script = format!(
        "echo alpha\n\
         echo beta\n\
         history 2\n\
         history -w {}\n\
         echo gamma\n\
         history -a {}\n\
         exit 0\n",
        hist_file.display(),
        hist_file.display(),
    );

    let (stdout, _stderr, code) = run_shell(&script);
    assert_eq!(code, 0);
    assert!(stdout.contains("    2  echo beta\n"));
    assert!(stdout.contains("    3  history 2\n"));

    let saved = std::fs::read_to_string(&hist_file).unwrap();
    assert!(saved.contains("echo alpha\n"));
    assert!(saved.contains("echo gamma\n"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn programmable_and_filename_completion() {
    // 1. Programmable completion builtin (`complete -W`, `complete -p`, missing spec)
    let script = "type complete\n\
                  complete -p mycmd\n\
                  complete -W \"apple apricot banana\" mycmd\n\
                  complete -p mycmd\n\
                  exit 0\n";
    let (stdout, stderr, code) = run_shell(script);
    assert_eq!(code, 0);
    assert!(stdout.contains("complete is a shell builtin\n"));
    assert!(stderr.contains("complete: mycmd: no completion specification\n"));
    assert!(stdout.contains("complete -W 'apple apricot banana' mycmd\n"));

    // 2. Filename & nested directory completion
    let dir = std::env::temp_dir().join(format!("shell_fn_comp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sub = dir.join("subdir");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(dir.join("pear-17.txt"), b"x").unwrap();
    std::fs::write(sub.join("nested-1.txt"), b"x").unwrap();

    let matches = codecrafters_shell::path::complete_filenames(&format!("{}/pear-", dir.display()));
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].display_name, "pear-17.txt");
    assert!(!matches[0].is_dir);

    let dir_matches =
        codecrafters_shell::path::complete_filenames(&format!("{}/sub", dir.display()));
    assert_eq!(dir_matches.len(), 1);
    assert_eq!(dir_matches[0].display_name, "subdir/");
    assert!(dir_matches[0].is_dir);

    let nested =
        codecrafters_shell::path::complete_filenames(&format!("{}/subdir/nes", dir.display()));
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].display_name, "nested-1.txt");

    let _ = std::fs::remove_dir_all(&dir);
}
