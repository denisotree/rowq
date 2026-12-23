//! Where the tests leave their files: in the project's hidden `.tmp`, which git ignores, and
//! nowhere else.

use std::path::{Path, PathBuf};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn no_test_names_another_scratch_directory() {
    // Each is put together here, or this file would be found too.
    let name = "tmp";
    let others = [
        format!("join(\"{name}\")"),
        format!("\"{name}/"),
        format!("`{name}/"),
        format!(" {name}/"),
        format!("CARGO_TARGET_{}DIR", name.to_uppercase()),
    ];
    let mut files = Vec::new();
    sources(&root().join("tests"), &mut files);
    sources(&root().join("src"), &mut files);
    let mut wrong = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            if others.iter().any(|other| line.contains(other)) {
                wrong.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What the program itself writes to the system's directory — a sheet swapped out, an edit
/// that did not parse — stays in the project too while tests run it.
#[cfg(unix)]
#[test]
fn the_system_scratch_directory_of_a_test_is_the_projects() {
    let dir = std::env::temp_dir();
    assert!(dir.starts_with(root().join(".tmp")), "{}", dir.display());
    assert!(dir.is_dir());
}

/// `cargo run` goes through the same runner, and keeps an edit that did not parse where the
/// installed program does. A test run must not reach it.
#[cfg(unix)]
#[test]
fn the_runner_leaves_the_program_alone_and_cleans_up_after_a_test() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let run = |name: &str, script: &str| {
        let program = dir.path().join(name);
        std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::process::Command::new(root().join(".cargo/run-tests-in-scratch.sh"))
            .arg(&program)
            .arg("two words")
            .env("TMPDIR", "/unchanged")
            .output()
            .unwrap()
    };
    let program = run("rowq", "echo \"$TMPDIR|$1\"");
    assert_eq!(
        String::from_utf8_lossy(&program.stdout),
        "/unchanged|two words\n"
    );

    let test = run("rowq-0123abcd", "echo \"$TMPDIR|$1\"; exit 7");
    let out = String::from_utf8_lossy(&test.stdout).into_owned();
    let (scratch, arg) = out.trim_end().split_once('|').unwrap();
    assert_eq!(arg, "two words");
    assert!(Path::new(scratch).starts_with(root().join(".tmp")), "{out}");
    assert!(!Path::new(scratch).exists(), "{scratch} is left behind");
    assert_eq!(test.status.code(), Some(7));
}

/// A run killed outright leaves its directory, and the system gives process numbers out
/// again: the next run with that number neither works in it nor removes it.
#[cfg(unix)]
#[test]
fn the_runner_never_takes_a_directory_that_is_there() {
    // A copy of the runner in a project of its own: the real one may hold such a directory.
    let project = tempfile::tempdir().unwrap();
    let runner = project.path().join(".cargo/run-tests-in-scratch.sh");
    std::fs::create_dir(project.path().join(".cargo")).unwrap();
    std::fs::copy(root().join(".cargo/run-tests-in-scratch.sh"), &runner).unwrap();
    let out = std::process::Command::new("sh")
        .arg("-c")
        // `exec` keeps the process number, so the runner has the one in the name.
        .arg(
            "left=\"$0/.tmp/test-run.$$\"; mkdir -p \"$left\" && echo old > \"$left/kept\" && \
             echo \"$left\" && exec \"$1\" sh -c 'echo \"$TMPDIR\"'",
        )
        .arg(project.path())
        .arg(&runner)
        .output()
        .unwrap();
    let out = String::from_utf8(out.stdout).unwrap();
    let (left, used) = out.trim_end().split_once('\n').unwrap();
    let kept = std::fs::read_to_string(Path::new(left).join("kept"));
    assert_eq!(kept.unwrap(), "old\n");
    assert_ne!(left, used);
}
