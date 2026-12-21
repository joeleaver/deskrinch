//! The classification of paths, and that no source reads a file it takes for
//! documentation. `xtask/tests/docs_only.rs` runs the program itself.

use std::fs;
use std::process::Command;

use super::*;

fn changed(paths: &[&str]) -> Result<usize, Everything> {
    documentation_alone(paths.join("\0").as_bytes())
}

fn everything_for(path: &str) -> Result<usize, Everything> {
    Err(Everything::Changed(path.to_owned()))
}

#[test]
fn documentation_alone_is_recognised() {
    let docs = [
        "CLAUDE.md",
        "NOTES.md",
        "docs/design.md",
        "docs/images/panel.png",
        ".claude/rules/rust.md",
    ];
    assert_eq!(changed(&docs), Ok(docs.len()));
}

#[test]
fn anything_else_is_not_documentation() {
    for path in [
        "crates/deskrinch-panel/src/lib.rs",
        "Cargo.toml",
        "Cargo.lock",
        ".github/workflows/ci.yml",
        ".rumdl.toml",
        ".claude/settings.json",
        "LICENSE-MIT",
        "docs",
        "docs.rs",
        "notes.md.rs",
        "crates/docs/lib.rs",
    ] {
        assert_eq!(changed(&[path]), everything_for(path));
    }
}

#[test]
fn markdown_a_build_or_test_may_read_is_not_documentation() {
    for path in [
        "README.md",
        "crates/deskrinch-panel/README.md",
        "xtask/tests/fixtures/a.md",
    ] {
        assert_eq!(changed(&[path]), everything_for(path));
    }
}

#[test]
fn one_other_file_among_documentation_is_enough() {
    let code = "xtask/src/main.rs";
    assert_eq!(changed(&["CLAUDE.md", code]), everything_for(code));
    assert_eq!(changed(&[code, "CLAUDE.md"]), everything_for(code));
}

#[test]
fn nothing_changed_is_not_documentation_alone() {
    assert_eq!(changed(&[]), Err(Everything::NothingChanged));
}

#[test]
fn a_path_that_is_not_utf8_is_not_documentation() {
    assert!(matches!(
        documentation_alone(b"docs/\xff.md\0"),
        Err(Everything::Changed(_))
    ));
}

/// Whether `source` has a string literal ending in the file name of `path`,
/// as `include_str!`, a path joined at run time or a manifest's `readme`
/// does.
fn names(source: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    source.contains(&format!("/{name}\"")) || source.contains(&format!("\"{name}\""))
}

#[test]
fn no_source_reads_a_file_that_counts_as_documentation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let output = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "-z"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let listed = String::from_utf8(output.stdout).unwrap();
    let files: Vec<&str> = listed.split_terminator('\0').collect();
    let sources: Vec<(&str, String)> = files
        .iter()
        // The program's own tests name documentation they never read.
        .filter(|path| !path.starts_with("xtask/src/bin/docs-only/"))
        .filter(|path| **path != "xtask/tests/docs_only.rs")
        .filter(|path| {
            let path = Path::new(path);
            path.extension().is_some_and(|is| is == "rs") || path.ends_with("Cargo.toml")
        })
        // One deleted in the working tree is still listed.
        .filter_map(|path| Some((*path, fs::read_to_string(root.join(path)).ok()?)))
        .collect();
    let readers = |path: &str| -> Vec<&str> {
        let reading = sources.iter().filter(|(_, source)| names(source, path));
        reading.map(|(reader, _)| *reader).collect()
    };

    // What is known to be read is found, so the search works.
    for path in READ_BY_TESTS {
        assert!(!readers(path).is_empty(), "nothing reads {path} any more");
    }
    for path in files.iter().filter(|path| is_documentation(path)) {
        let readers = readers(path);
        assert!(
            readers.is_empty(),
            "{path} counts as documentation, but {readers:?} read it: \
             add it to READ_BY_TESTS"
        );
    }
}
