//! Whether the pull request CI is running for changes documentation alone:
//! prints `docs-only=true` or `docs-only=false`, a line for
//! `$GITHUB_OUTPUT`, and says why on standard error.
//!
//! `.github/actions/docs-only` runs it in every job that builds or tests,
//! and the job's other steps run unless it said `true`. Anything it cannot
//! establish is `false`: everything runs.
//!
//! It is a program of its own, and not a `cargo xtask` task, because it has
//! to cost less than what it saves: it uses the standard library alone, so
//! CI compiles this one file with `rustc` in about a second, where xtask
//! needs the build cache and its dependencies. So it takes nothing from the
//! rest of xtask, and nothing outside this file but its tests.

use std::env;
use std::fmt;
use std::path::Path;
use std::process::Command;

/// What GitHub says of the run, from the action's environment.
#[derive(Debug, Clone, Copy)]
struct Run<'a> {
    /// The event's name, such as `pull_request`.
    event: &'a str,
    /// The branch the pull request is to be merged into.
    base: &'a str,
    /// The repository's default branch.
    default_branch: &'a str,
    /// The pull request's head commit.
    head: &'a str,
}

/// Why everything runs.
#[derive(Debug, PartialEq, Eq)]
enum Everything {
    /// The run is not for a pull request, as a push to `main` is not.
    NotAPullRequest,
    /// The pull request is stacked on another branch. Moving it to the
    /// default branch later starts no new run, and its checks would then
    /// stand for the lower branch's code too.
    Stacked,
    /// The commit checked out is not the merge of the pull request's head
    /// into its base, so its first parent is not what to compare with.
    NotTheMerge,
    /// git could not be run, or failed.
    Git(String),
    /// No file differs.
    NothingChanged,
    /// This file is not documentation.
    Changed(String),
}

impl fmt::Display for Everything {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAPullRequest => write!(f, "this is not a pull request's run"),
            Self::Stacked => write!(f, "the pull request is not into the default branch"),
            Self::NotTheMerge => write!(f, "HEAD is not the merge of the pull request's head"),
            Self::Git(why) => write!(f, "the changed files are unknown: {why}"),
            Self::NothingChanged => write!(f, "no file changed"),
            Self::Changed(path) => write!(f, "{path} is not documentation"),
        }
    }
}

/// Markdown outside the crates that a build or a test reads: README.md is
/// compiled into xtask's tests, which check it names what xtask has. The
/// test `no_source_reads_a_file_that_counts_as_documentation` finds what is
/// missing here.
const READ_BY_TESTS: &[&str] = &["README.md"];

/// The workspace's crates. Any file in them can be an input to a build or a
/// test (a fixture, a crate's documentation), Markdown too.
const CRATES: &[&str] = &["crates/", "xtask/"];

/// Whether the file at `path`, relative to the repository's root, is
/// documentation that no build or test reads.
fn is_documentation(path: &str) -> bool {
    if READ_BY_TESTS.contains(&path) || CRATES.iter().any(|crates| path.starts_with(crates)) {
        return false;
    }
    path.starts_with("docs/")
        || path.starts_with(".claude/rules/")
        || Path::new(path).extension().is_some_and(|is| is == "md")
}

/// Whether `changed`, git's NUL-terminated paths, are documentation alone;
/// if so, how many there are.
fn documentation_alone(changed: &[u8]) -> Result<usize, Everything> {
    let mut count = 0;
    for path in changed.split(|&byte| byte == 0).filter(|p| !p.is_empty()) {
        match str::from_utf8(path) {
            Ok(path) if is_documentation(path) => count += 1,
            _ => {
                return Err(Everything::Changed(
                    String::from_utf8_lossy(path).into_owned(),
                ));
            }
        }
    }
    if count == 0 {
        return Err(Everything::NothingChanged);
    }
    Ok(count)
}

/// Runs `git` in the current directory and returns what it printed.
fn git(args: &[&str]) -> Result<Vec<u8>, Everything> {
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|error| Everything::Git(format!("git did not start: {error}")))?;
    if !output.status.success() {
        return Err(Everything::Git(format!(
            "git {}: {}: {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

/// Whether the pull request `run` is for changes documentation alone; if so,
/// how many files.
///
/// GitHub checks out the merge of a pull request's head into its base: what
/// the pull request changes is what differs from the merge's first parent.
fn examine(run: Run<'_>) -> Result<usize, Everything> {
    if run.event != "pull_request" {
        return Err(Everything::NotAPullRequest);
    }
    if run.base.is_empty() || run.base != run.default_branch {
        return Err(Everything::Stacked);
    }
    let parents = git(&["rev-parse", "HEAD^@"])?;
    let parents = String::from_utf8_lossy(&parents);
    let parents: Vec<&str> = parents.lines().collect();
    let base = match parents[..] {
        [base, head] if head == run.head => base,
        _ => return Err(Everything::NotTheMerge),
    };
    // Without rename detection a renamed file is both its old path, deleted,
    // and its new one, added: code renamed to Markdown is code changed.
    documentation_alone(&git(&[
        "diff-tree",
        "-r",
        "-z",
        "--name-only",
        "--no-renames",
        base,
        "HEAD",
    ])?)
}

fn main() {
    let variable = |name| env::var(name).unwrap_or_default();
    let (event, base) = (variable("EVENT"), variable("BASE"));
    let (default_branch, head) = (variable("DEFAULT_BRANCH"), variable("HEAD"));
    let examined = examine(Run {
        event: &event,
        base: &base,
        default_branch: &default_branch,
        head: &head,
    });
    match &examined {
        Ok(count) => eprintln!("Documentation alone changed ({count} files): nothing to build."),
        Err(why) => eprintln!("Everything runs: {why}."),
    }
    println!("docs-only={}", examined.is_ok());
}

#[cfg(test)]
mod tests;
