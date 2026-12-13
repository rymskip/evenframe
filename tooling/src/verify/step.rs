//! The steps of a verify run and the commands each one makes.

use crate::{
    CLI_AND_E2E, WORKSPACE_ALL_FEATURES, cargo, generated, glob_imports, project_root, run,
};
use serde::{Deserialize, Serialize};

/// Whether a run may rewrite the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fixes {
    /// Format the code and apply clippy's machine-applicable fixes.
    Apply,
    /// Leave the tree as it is and report.
    Check,
}

/// A verify step, by the name `--pipeline` takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    Advisories,
    GlobImports,
    Fmt,
    Clippy,
    DeriveCheck,
    DeriveUi,
    Tests,
    Generated,
    E2e,
}

/// The directory of each lockfile, the main workspace's first.
const WORKSPACES: [&str; 2] = ["", "tooling/testground/test_plugins"];

impl Step {
    /// Every step, in the order a run takes them.
    pub const ALL: [Step; 9] = [
        Step::Advisories,
        Step::GlobImports,
        Step::Fmt,
        Step::Clippy,
        Step::DeriveCheck,
        Step::DeriveUi,
        Step::Tests,
        Step::Generated,
        Step::E2e,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Step::Advisories => "advisories (every lockfile)",
            Step::GlobImports => "glob imports",
            Step::Fmt => "fmt",
            Step::Clippy => "clippy (workspace, all features, all targets)",
            Step::DeriveCheck => {
                "derive without features, then with metadata, then with SurrealValue"
            }
            Step::DeriveUi => "derive: what it accepts and refuses",
            Step::Tests => "tests (workspace, all features)",
            Step::Generated => "generated output (deno, protoc, flatc)",
            Step::E2e => "e2e tests (testground, all features)",
        }
    }

    /// Whether the step itself can change the tree it checks.
    pub fn fixes(self) -> bool {
        match self {
            Step::Fmt | Step::Clippy => true,
            Step::Advisories
            | Step::GlobImports
            | Step::DeriveCheck
            | Step::DeriveUi
            | Step::Tests
            | Step::Generated
            | Step::E2e => false,
        }
    }

    pub fn run(self, fixes: Fixes) -> bool {
        let test = |arguments: &[&str]| {
            cargo(&[&["test"], &WORKSPACE_ALL_FEATURES[..], arguments].concat())
        };
        match self {
            Step::Advisories => WORKSPACES.into_iter().all(advisories),
            Step::GlobImports => glob_imports::check(),
            Step::Fmt => cargo(fmt_args(fixes)),
            Step::Clippy => clippy(cargo, fixes),
            Step::DeriveCheck => {
                derive_check(&[])
                    && derive_check(&["--features", "metadata"])
                    && derive_check(&["--features", "surrealdb-types"])
            }
            Step::DeriveUi => test(&["--test", "ui"]),
            Step::Tests => test(&TESTS) && test(&["--doc"]),
            Step::Generated => generated::check(),
            Step::E2e => test(&CLI_AND_E2E),
        }
    }
}

/// Every test target but the two with a step of their own.
const TESTS: [&str; 14] = [
    "--lib",
    "--bins",
    "--test",
    "integration",
    "--test",
    "derive",
    "--test",
    "snapshot_tests",
    "--test",
    "surreal_keys",
    "--test",
    "surreal_value",
    "--test",
    "cli",
];

/// Tests the crate that only derives, with the features of `selection`
/// alone rather than those the rest of the workspace turns on.
fn derive_check(selection: &[&str]) -> bool {
    run("cargo", |command| {
        command
            .args(["test", "-p", "derive_check"])
            .args(selection)
            .env("CARGO_RESOLVER_FEATURE_UNIFICATION", "selected");
    })
}

/// Refuses an advisory against the lockfile in `workspace`, a yanked release,
/// and an ignored advisory that no longer applies.
fn advisories(workspace: &str) -> bool {
    let root = project_root();
    run("cargo", |command| {
        command
            .args(["deny", "--manifest-path"])
            .arg(root.join(workspace).join("Cargo.toml"))
            .arg("--config")
            .arg(root.join("deny.toml"))
            .args(["check", "advisories"]);
        // An ignored advisory has to apply to the main workspace; the others
        // need not hold the crate.
        if !workspace.is_empty() {
            command.args(["--allow", "advisory-not-detected"]);
        }
    })
}

/// `cargo fmt` over the workspace: applied, or only checked.
fn fmt_args(fixes: Fixes) -> &'static [&'static str] {
    match fixes {
        Fixes::Apply => &["fmt", "--all"],
        Fixes::Check => &["fmt", "--all", "--", "--check"],
    }
}

/// Clippy over the workspace, refusing every warning. The gate is a build
/// with clippy as the compiler, so the tests reuse it and no dependency is
/// compiled for linting alone. With fixes, a refusal has clippy apply what it
/// can before the gate decides again.
fn clippy(cargo: impl Fn(&[&str]) -> bool, fixes: Fixes) -> bool {
    const GATE: [&str; 4] = ["build", "--workspace", "--all-targets", "--all-features"];
    const FIX: [&str; 7] = [
        "clippy",
        "--fix",
        "--allow-dirty",
        "--allow-staged",
        "--workspace",
        "--all-targets",
        "--all-features",
    ];
    cargo(&GATE)
        || match fixes {
            Fixes::Check => false,
            Fixes::Apply => cargo(&FIX) && cargo(fmt_args(Fixes::Apply)) && cargo(&GATE),
        }
}

#[cfg(test)]
mod tests {
    use super::{CLI_AND_E2E, Fixes, TESTS, WORKSPACE_ALL_FEATURES, WORKSPACES, clippy, fmt_args};
    use crate::project_root;
    use std::cell::RefCell;
    use std::collections::BTreeSet;

    const GATE: &str = "build --workspace --all-targets --all-features";
    const FIX: &str =
        "clippy --fix --allow-dirty --allow-staged --workspace --all-targets --all-features";

    /// Whether `clippy` passes and the cargo invocations it makes, the first
    /// answering `first` and the rest `rest`.
    fn invocations(fixes: Fixes, first: bool, rest: bool) -> (bool, Vec<String>) {
        let made = RefCell::new(Vec::new());
        let passed = clippy(
            |args| {
                made.borrow_mut().push(args.join(" "));
                if made.borrow().len() == 1 {
                    first
                } else {
                    rest
                }
            },
            fixes,
        );
        (passed, made.into_inner())
    }

    #[test]
    fn a_checking_run_formats_and_fixes_nothing() {
        assert_eq!(fmt_args(Fixes::Check), ["fmt", "--all", "--", "--check"]);
        assert_eq!(
            invocations(Fixes::Check, false, true),
            (false, vec![GATE.to_owned()])
        );
    }

    #[test]
    fn a_clean_tree_is_linted_once() {
        assert_eq!(
            invocations(Fixes::Apply, true, true),
            (true, vec![GATE.to_owned()])
        );
    }

    #[test]
    fn a_refused_tree_is_fixed_formatted_and_linted_again() {
        let (passed, made) = invocations(Fixes::Apply, false, true);
        assert!(passed);
        assert_eq!(made, [GATE, FIX, "fmt --all", GATE]);
    }

    #[test]
    fn a_fix_that_fails_fails_the_step() {
        let (passed, made) = invocations(Fixes::Apply, false, false);
        assert!(!passed);
        assert_eq!(made, [GATE, FIX]);
    }

    /// The files git tracks that match `pattern`.
    fn tracked(pattern: &str) -> BTreeSet<String> {
        let output = std::process::Command::new("git")
            .args([
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                pattern,
            ])
            .current_dir(project_root())
            .output()
            .unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn every_integration_test_belongs_to_a_step() {
        let named: BTreeSet<&str> = TESTS.into_iter().chain(CLI_AND_E2E).chain(["ui"]).collect();
        for path in tracked(":(glob)**/tests/*.rs")
            .into_iter()
            .chain(tracked(":(glob)**/tests/*/main.rs"))
        {
            let target = path
                .trim_end_matches("/main.rs")
                .trim_end_matches(".rs")
                .rsplit('/')
                .next()
                .unwrap()
                .to_owned();
            assert!(named.contains(target.as_str()), "no step runs {path}");
        }
    }

    #[test]
    fn every_lockfile_is_checked_for_advisories() {
        let checked: BTreeSet<String> = WORKSPACES
            .into_iter()
            .map(|workspace| {
                format!("{workspace}/Cargo.lock")
                    .trim_start_matches('/')
                    .to_owned()
            })
            .collect();
        assert_eq!(tracked(":(glob)**/Cargo.lock"), checked);
    }

    #[derive(serde::Deserialize)]
    struct UnitGraph {
        units: Vec<Unit>,
    }

    #[derive(serde::Deserialize)]
    struct Unit {
        target: Target,
        mode: String,
        features: Vec<String>,
        profile: Profile,
    }

    #[derive(serde::Deserialize)]
    struct Target {
        name: String,
        kind: Vec<String>,
    }

    #[derive(serde::Deserialize)]
    struct Profile {
        debuginfo: serde_json::Value,
        opt_level: String,
    }

    /// What cargo would compile for `args`, each unit by what sets it apart.
    fn units(args: &[&str]) -> Vec<String> {
        let output = std::process::Command::new("cargo")
            .args(args)
            .args(["-Z", "unstable-options", "--unit-graph"])
            .current_dir(project_root())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let graph: UnitGraph = serde_json::from_slice(&output.stdout).unwrap();
        graph
            .units
            .iter()
            .map(|unit| {
                format!(
                    "{} {:?} {} {:?} debug={} opt={}",
                    unit.target.name,
                    unit.target.kind,
                    unit.mode,
                    unit.features,
                    unit.profile.debuginfo,
                    unit.profile.opt_level
                )
            })
            .collect()
    }

    #[test]
    fn the_tests_compile_nothing_the_lint_build_has_not() {
        let gate = units(&GATE.split(' ').collect::<Vec<&str>>());
        let engines = gate
            .iter()
            .filter(|unit| unit.starts_with("surrealdb_core [\"lib\"] build "))
            .count();
        assert_eq!(engines, 1, "SurrealDB's engine is compiled once");

        let built: BTreeSet<String> = gate.into_iter().collect();
        for targets in [&TESTS[..], &CLI_AND_E2E[..]] {
            let arguments = [&["test", "--no-run"], &WORKSPACE_ALL_FEATURES[..], targets].concat();
            let missing: Vec<String> = units(&arguments)
                .into_iter()
                .filter(|unit| !built.contains(unit))
                .collect();
            assert_eq!(missing, Vec::<String>::new());
        }
    }
}
