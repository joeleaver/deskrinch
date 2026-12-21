//! CI's `docs-only` program, run in scratch repositories checked out as
//! GitHub checks out a pull request: the merge of its head into its base.

// `cfg(test)` marks it as test code, where clippy allows `unwrap`.
#[cfg(test)]
mod docs_only {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::TempDir;

    /// A repository whose `main` holds some code and documentation, and a branch
    /// `change` cut from it.
    struct Repository(TempDir);

    impl Repository {
        fn new() -> Self {
            let repository = Self(tempfile::tempdir().unwrap());
            repository.git(&["init", "--quiet", "--initial-branch=main"]);
            repository.write("src/lib.rs", "//! Code.\n//! More of it.\n");
            repository.write("docs/old.md", "# Old\n");
            repository.write("CLAUDE.md", "# Notes\n");
            repository.commit();
            repository.git(&["switch", "--quiet", "--create", "change"]);
            repository
        }

        fn git(&self, args: &[&str]) -> String {
            let output = Command::new("git")
                .arg("-C")
                .arg(self.0.path())
                .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
                .args(["-c", "commit.gpgSign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?}: {output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        }

        fn write(&self, path: &str, contents: &str) {
            let full = self.0.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, contents).unwrap();
        }

        fn remove(&self, path: &str) {
            fs::remove_file(self.0.path().join(path)).unwrap();
        }

        fn commit(&self) {
            self.git(&["add", "--all"]);
            self.git(&["commit", "--quiet", "--allow-empty", "--message=A commit"]);
        }

        /// Commits the branch, moves `main` on with a change of code, checks out
        /// the branch's merge into it as GitHub does, and returns the branch's
        /// head.
        fn merge(&self) -> String {
            self.commit();
            let head = self.git(&["rev-parse", "HEAD"]);
            self.git(&["switch", "--quiet", "main"]);
            self.write("landed/lib.rs", "//! Landed meanwhile.\n");
            self.commit();
            self.git(&["switch", "--quiet", "--detach"]);
            self.git(&["merge", "--quiet", "--no-ff", "--message=Merge", "change"]);
            head
        }

        /// Commits the branch, merges it and runs the program for its pull
        /// request into `main`.
        fn examine(&self) -> Examined {
            let head = self.merge();
            examine(self.0.path(), "pull_request", "main", &head)
        }
    }

    /// What the program printed.
    #[derive(Debug)]
    struct Examined {
        line: String,
        why: String,
    }

    impl Examined {
        #[track_caller]
        fn is_documentation_alone(&self) {
            assert_eq!(self.line, "docs-only=true\n", "{self:?}");
        }

        /// Everything runs, for a reason that has `why` in it.
        #[track_caller]
        fn is_everything(&self, why: &str) {
            assert_eq!(self.line, "docs-only=false\n", "{self:?}");
            assert!(self.why.contains(why), "{self:?}");
        }
    }

    /// Runs the program in `directory`, told what the action tells it.
    fn examine(directory: &Path, event: &str, base: &str, head: &str) -> Examined {
        let output = Command::new(env!("CARGO_BIN_EXE_docs-only"))
            .current_dir(directory)
            .env("EVENT", event)
            .env("BASE", base)
            .env("DEFAULT_BRANCH", "main")
            .env("HEAD", head)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        Examined {
            line: String::from_utf8(output.stdout).unwrap(),
            why: String::from_utf8(output.stderr).unwrap(),
        }
    }

    #[test]
    fn documentation_added_changed_and_deleted_is_documentation_alone() {
        let repository = Repository::new();
        repository.write("CLAUDE.md", "# Other notes\n");
        repository.write("docs/new.md", "# New\n");
        repository.remove("docs/old.md");
        repository.examine().is_documentation_alone();
    }

    #[test]
    fn documentation_renamed_is_documentation_alone() {
        let repository = Repository::new();
        repository.git(&["mv", "docs/old.md", "docs/new.md"]);
        repository.examine().is_documentation_alone();
    }

    #[test]
    fn code_changed_runs_everything() {
        let repository = Repository::new();
        repository.write("src/lib.rs", "//! Other code.\n");
        repository.examine().is_everything("src/lib.rs");
    }

    #[test]
    fn code_and_documentation_changed_run_everything() {
        let repository = Repository::new();
        repository.write("CLAUDE.md", "# Other notes\n");
        repository.write("src/lib.rs", "//! Other code.\n");
        repository.examine().is_everything("src/lib.rs");
    }

    #[test]
    fn code_deleted_runs_everything() {
        let repository = Repository::new();
        repository.remove("src/lib.rs");
        repository.examine().is_everything("src/lib.rs");
    }

    #[test]
    fn code_renamed_to_markdown_runs_everything() {
        let repository = Repository::new();
        // Whatever the user's configuration says of renames.
        repository.git(&["config", "diff.renames", "copies"]);
        repository.git(&["mv", "src/lib.rs", "docs/lib.md"]);
        repository.examine().is_everything("src/lib.rs");
    }

    #[test]
    fn markdown_renamed_to_code_runs_everything() {
        let repository = Repository::new();
        repository.git(&["mv", "docs/old.md", "src/old.rs"]);
        repository.examine().is_everything("src/old.rs");
    }

    #[test]
    fn no_change_runs_everything() {
        Repository::new().examine().is_everything("no file changed");
    }

    #[test]
    fn a_run_that_is_not_a_pull_request_s_runs_everything() {
        let repository = Repository::new();
        repository.write("CLAUDE.md", "# Other notes\n");
        let head = repository.merge();
        for event in ["push", "workflow_dispatch", ""] {
            examine(repository.0.path(), event, "main", &head).is_everything("not a pull request");
        }
    }

    #[test]
    fn a_pull_request_into_another_branch_runs_everything() {
        let repository = Repository::new();
        repository.write("CLAUDE.md", "# Other notes\n");
        let head = repository.merge();
        for base in ["feature", ""] {
            examine(repository.0.path(), "pull_request", base, &head)
                .is_everything("default branch");
        }
    }

    #[test]
    fn a_checkout_that_is_not_the_head_s_merge_runs_everything() {
        let repository = Repository::new();
        repository.write("CLAUDE.md", "# Other notes\n");
        let head = repository.merge();
        let examine = |head: &str| examine(repository.0.path(), "pull_request", "main", head);
        examine("").is_everything("not the merge");
        examine(&repository.git(&["rev-parse", "main"])).is_everything("not the merge");
        repository.git(&["checkout", "--quiet", "change"]);
        examine(&head).is_everything("not the merge");
    }

    /// CI's checkout has the merge and its parents (`fetch-depth: 2`), which is
    /// enough; with the merge alone, what changed is unknown.
    #[test]
    fn a_shallow_checkout_needs_the_merge_s_parents() {
        let repository = Repository::new();
        repository.write("CLAUDE.md", "# Other notes\n");
        let head = repository.merge();
        repository.git(&["branch", "merge"]);
        let url = format!("file://{}", repository.0.path().display());
        let clone = |depth: &str| {
            let into = format!("clone-{depth}");
            repository.git(&[
                "clone", "--quiet", "--depth", depth, "--branch", "merge", &url, &into,
            ]);
            let directory = repository.0.path().join(into);
            examine(&directory, "pull_request", "main", &head)
        };
        clone("2").is_documentation_alone();
        clone("1").is_everything("not the merge");
    }

    #[test]
    fn a_directory_that_is_no_repository_runs_everything() {
        let directory = tempfile::tempdir().unwrap();
        examine(directory.path(), "pull_request", "main", "0").is_everything("unknown");
    }
}
