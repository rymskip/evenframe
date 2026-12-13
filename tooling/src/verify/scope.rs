//! Which steps a file reaches. A change to a file runs those steps, and a
//! step's earlier pass holds for as long as none of those files changed.

use super::git;
use super::step::Step;
use std::collections::{BTreeMap, BTreeSet};

use Step::{Advisories, Clippy, DeriveCheck, DeriveUi, E2e, Fmt, Generated, GlobImports, Tests};

/// The steps that run in every scoped run: each takes seconds, and an
/// advisory can appear without any file changing.
const ALWAYS: [Step; 3] = [Advisories, GlobImports, Fmt];

/// What each path reaches beyond `ALWAYS`; the first rule whose prefix the
/// path starts with decides. A path with no rule reaches every step.
const RULES: &[(&str, &[Step])] = &[
    // The snapshots hold the generated output that `generated` checks.
    ("evenframe_core/tests/", &[Clippy, Tests, Generated]),
    (
        "evenframe_core/",
        &[Clippy, DeriveCheck, DeriveUi, Tests, E2e],
    ),
    (
        "evenframe_derive/",
        &[Clippy, DeriveCheck, DeriveUi, Tests, E2e],
    ),
    ("evenframe_plugin/", &[Clippy, Tests, E2e]),
    ("evenframe/tests/", &[Clippy, Tests]),
    ("evenframe/", &[Clippy, DeriveCheck, DeriveUi, Tests, E2e]),
    ("tooling/derive_check/tests/ui/", &[DeriveUi]),
    (
        "tooling/derive_check/",
        &[Clippy, DeriveCheck, DeriveUi, Tests],
    ),
    ("tooling/generated_check/", &[Generated]),
    ("tooling/testground/test_plugins/", &[E2e]),
    ("tooling/testground/tests/", &[Clippy, E2e]),
    // A core test scans the testground, and `generated` compiles its codec.
    ("tooling/testground/", &[Clippy, Tests, Generated, E2e]),
    ("tooling/tests_macros/", &[Clippy, Tests]),
    ("tooling/src/generated.rs", &[Clippy, Tests, Generated]),
    ("tooling/src/", &[Clippy, Tests]),
    (".agents/", &[]),
    (".changeset/", &[]),
    ("website/", &[]),
    ("AGENTS.md", &[]),
    ("LICENSE", &[]),
    ("README.md", &[]),
    (".gitignore", &[]),
];

/// The steps `path` reaches beyond the ones that always run, or `None` when
/// no rule covers it.
fn rule(path: &str) -> Option<&'static [Step]> {
    // A manifest can change what every crate in the workspace is built from.
    let manifest = path.ends_with("Cargo.toml") || path.ends_with("Cargo.lock");
    if manifest && !path.starts_with("tooling/testground/test_plugins/") {
        return None;
    }
    RULES
        .iter()
        .find(|(prefix, _)| path.starts_with(prefix))
        .map(|(_, steps)| *steps)
}

/// Why a step runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Always,
    /// The first changed file that reaches it.
    Changed(String),
    /// A changed file no rule covers, which reaches everything.
    Unmapped(String),
}

impl std::fmt::Display for Reason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reason::Always => write!(formatter, "in every run"),
            Reason::Changed(path) => write!(formatter, "{path}"),
            Reason::Unmapped(path) => write!(formatter, "{path}, which reaches every step"),
        }
    }
}

/// The steps `changed` reaches, in pipeline order, each with its reason.
pub fn select(changed: &BTreeSet<String>) -> Vec<(Step, Reason)> {
    let unmapped = changed.iter().find(|path| rule(path).is_none());
    Step::ALL
        .into_iter()
        .filter_map(|step| {
            let reason = if ALWAYS.contains(&step) {
                Reason::Always
            } else if let Some(path) = unmapped {
                Reason::Unmapped(path.clone())
            } else {
                Reason::Changed(changed.iter().find(|path| reaches(path, step))?.clone())
            };
            Some((step, reason))
        })
        .collect()
}

/// Whether what `path` holds can change what `step` reports.
fn reaches(path: &str, step: Step) -> bool {
    match step {
        Fmt | GlobImports => path.ends_with(".rs") || rule(path).is_none(),
        Advisories => path.ends_with("Cargo.lock") || rule(path).is_none(),
        Clippy | DeriveCheck | DeriveUi | Tests | Generated | E2e => {
            rule(path).is_none_or(|steps| steps.contains(&step))
        }
    }
}

/// The state of every file that reaches `step`, as one hash.
pub fn fingerprint(step: Step, tree: &BTreeMap<String, String>) -> Result<String, String> {
    git::hash(listing(step, tree))
}

fn listing(step: Step, tree: &BTreeMap<String, String>) -> String {
    tree.iter()
        .filter(|(path, _)| reaches(path, step))
        .fold(String::new(), |listing, (path, hash)| {
            listing + hash + " " + path + "\n"
        })
}

#[cfg(test)]
mod tests {
    use super::{ALWAYS, RULES, Reason, listing, rule, select};
    use crate::project_root;
    use crate::verify::step::Step;
    use std::collections::{BTreeMap, BTreeSet};

    fn changed(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    /// The steps a change to `paths` selects beyond those of every run.
    fn selected(paths: &[&str]) -> Vec<Step> {
        select(&changed(paths))
            .into_iter()
            .map(|(step, _)| step)
            .filter(|step| !ALWAYS.contains(step))
            .collect()
    }

    #[test]
    fn a_clean_branch_runs_only_what_every_run_does() {
        let steps: Vec<Step> = select(&changed(&[]))
            .into_iter()
            .map(|(step, _)| step)
            .collect();
        assert_eq!(steps, ALWAYS);
    }

    #[test]
    fn a_change_runs_the_steps_it_reaches() {
        assert_eq!(selected(&["website/src/app.html", "README.md"]), []);
        assert_eq!(
            selected(&["tooling/src/bump.rs"]),
            [Step::Clippy, Step::Tests]
        );
        assert_eq!(
            selected(&["tooling/testground/test_plugins/test_user/src/lib.rs"]),
            [Step::E2e]
        );
        assert_eq!(
            selected(&["evenframe_core/src/lib.rs"]),
            [
                Step::Clippy,
                Step::DeriveCheck,
                Step::DeriveUi,
                Step::Tests,
                Step::E2e
            ]
        );
    }

    #[test]
    fn changes_add_up_and_each_step_names_the_file_behind_it() {
        let selection = select(&changed(&[
            "evenframe/tests/surreal_keys.rs",
            "tooling/generated_check/deno.json",
        ]));
        let reason = |wanted: Step| {
            selection
                .iter()
                .find(|(step, _)| *step == wanted)
                .map(|(_, reason)| reason.clone())
        };
        assert_eq!(
            reason(Step::Tests),
            Some(Reason::Changed(
                "evenframe/tests/surreal_keys.rs".to_owned()
            ))
        );
        assert_eq!(
            reason(Step::Generated),
            Some(Reason::Changed(
                "tooling/generated_check/deno.json".to_owned()
            ))
        );
        assert_eq!(reason(Step::E2e), None);
    }

    #[test]
    fn a_file_no_rule_covers_runs_everything_and_is_named() {
        for path in [
            "Cargo.lock",
            "evenframe_core/Cargo.toml",
            "rust-toolchain.toml",
            "a_new_crate/src/lib.rs",
        ] {
            let selection = select(&changed(&["README.md", path]));
            let steps: Vec<Step> = selection.iter().map(|(step, _)| *step).collect();
            assert_eq!(steps, Step::ALL, "{path}");
            assert!(
                selection.contains(&(Step::E2e, Reason::Unmapped(path.to_owned()))),
                "{path}"
            );
        }
    }

    #[test]
    fn a_fingerprint_moves_only_with_the_files_that_reach_the_step() {
        let mut tree = BTreeMap::from([
            ("evenframe/tests/cli.rs".to_owned(), "a".to_owned()),
            ("README.md".to_owned(), "b".to_owned()),
            ("Cargo.lock".to_owned(), "c".to_owned()),
        ]);
        let (tests, e2e) = (listing(Step::Tests, &tree), listing(Step::E2e, &tree));

        tree.insert("README.md".to_owned(), "changed".to_owned());
        assert_eq!(listing(Step::Tests, &tree), tests);

        tree.insert("evenframe/tests/cli.rs".to_owned(), "changed".to_owned());
        assert_ne!(listing(Step::Tests, &tree), tests);
        assert_eq!(listing(Step::E2e, &tree), e2e);

        tree.insert("Cargo.lock".to_owned(), "changed".to_owned());
        assert_ne!(listing(Step::E2e, &tree), e2e);

        tree.remove("evenframe/tests/cli.rs");
        tree.insert("Cargo.lock".to_owned(), "c".to_owned());
        assert_ne!(listing(Step::Tests, &tree), tests, "a deletion counts");
    }

    #[test]
    fn every_rule_names_something_that_exists_and_can_match() {
        for (position, (prefix, _)) in RULES.iter().enumerate() {
            assert!(project_root().join(prefix).exists(), "{prefix}");
            assert!(
                !RULES
                    .iter()
                    .take(position)
                    .any(|(earlier, _)| prefix.starts_with(earlier)),
                "an earlier rule hides {prefix}"
            );
        }
    }

    #[test]
    fn every_workspace_member_has_a_rule() {
        let manifest = std::fs::read_to_string(project_root().join("Cargo.toml")).unwrap();
        let manifest: toml_edit::DocumentMut = manifest.parse().unwrap();
        for member in manifest["workspace"]["members"].as_array().unwrap() {
            let source = format!("{}/src/lib.rs", member.as_str().unwrap());
            assert!(rule(&source).is_some(), "{source}");
        }
    }
}
