mod bench_fixture;
mod bump;
mod generated;
mod glob_imports;
mod verify;

use clap::{Parser, Subcommand};
use std::process::{Command, ExitCode, Stdio};

#[derive(Parser)]
#[command(name = "tooling", about = "Evenframe development tooling")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Validate generated output with Deno, protoc, and flatc.
    Generated,
    /// Run tests (unit, snapshot, e2e)
    Test {
        /// Run only snapshot tests
        #[arg(long, group = "suite")]
        snapshot: bool,

        /// Run only e2e tests (testground)
        #[arg(long, group = "suite")]
        e2e: bool,

        /// Run only the derive's tests
        #[arg(long, group = "suite")]
        derive: bool,

        /// Extra arguments passed through to cargo test
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        extra: Vec<String>,
    },

    /// Manage insta snapshots
    Snapshot {
        #[command(subcommand)]
        action: SnapshotAction,
    },

    /// Run the checks the branch's changes reach, applying the formatter and
    /// clippy's fixes. Each run keeps its progress in `.verify/`.
    Verify {
        /// Run every step, whatever changed
        #[arg(long, conflicts_with = "base")]
        full: bool,

        /// The branch to compare with: what changed since this one left it
        /// decides the steps
        #[arg(long, value_name = "REF", default_value = verify::BASE)]
        base: String,

        /// The steps to run, in order, comma separated, whatever changed
        #[arg(long, value_enum, value_delimiter = ',', conflicts_with_all = ["full", "base"])]
        pipeline: Vec<verify::Step>,

        /// Run what the latest run has not passed
        #[arg(long, conflicts_with_all = ["full", "base", "pipeline"])]
        retry: bool,

        /// Carry on the latest run, skipping the steps that failed, which
        /// stay failed
        #[arg(long, conflicts_with_all = ["full", "base", "pipeline", "retry"])]
        resume: bool,

        /// Run past a failure instead of stopping at the first
        #[arg(long)]
        keep_going: bool,

        /// Leave the tree as it is: report formatting and lints instead of
        /// fixing them
        #[arg(long)]
        check: bool,
    },

    /// Bump the version of every published crate, repin dependencies on
    /// them, and refresh every tracked lockfile
    Bump {
        #[arg(value_enum)]
        level: bump::BumpLevel,
    },

    /// Write a synthetic project for timing evenframe at scale
    BenchFixture {
        /// Directory to write the project into
        out: std::path::PathBuf,

        /// Number of modules; each links into the one before it
        #[arg(long, default_value_t = 40)]
        modules: usize,

        /// Groups of four types (table, object, enum, recursive object) per module
        #[arg(long, default_value_t = 8)]
        types: usize,
    },
}

#[derive(Subcommand)]
enum SnapshotAction {
    /// Accept all pending snapshot changes
    Accept,
    /// Interactively review pending snapshot changes
    Review,
    /// Regenerate all snapshots by running tests then accepting
    Update,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let ok = match cli.command {
        Cmd::Generated => generated::check(),
        Cmd::Test {
            snapshot,
            e2e,
            derive,
            extra,
        } => cmd_test(
            if snapshot {
                Suite::Snapshot
            } else if e2e {
                Suite::E2e
            } else if derive {
                Suite::Derive
            } else {
                Suite::All
            },
            &extra,
        ),
        Cmd::Snapshot { action } => cmd_snapshot(action),
        Cmd::Verify {
            full,
            base,
            pipeline,
            retry,
            resume,
            keep_going,
            check,
        } => verify::cmd_verify(
            if retry {
                verify::Request::PickUp(verify::PickUp::Retry)
            } else if resume {
                verify::Request::PickUp(verify::PickUp::Resume)
            } else if full {
                verify::Request::New(verify::Scope::Full)
            } else if pipeline.is_empty() {
                verify::Request::New(verify::Scope::Since(base))
            } else {
                verify::Request::New(verify::Scope::Steps(pipeline))
            },
            if check {
                verify::Fixes::Check
            } else {
                verify::Fixes::Apply
            },
            if keep_going {
                verify::OnFailure::KeepGoing
            } else {
                verify::OnFailure::Stop
            },
        ),
        Cmd::Bump { level } => bump::cmd_bump(level),
        Cmd::BenchFixture {
            out,
            modules,
            types,
        } => bench_fixture::cmd_bench_fixture(&out, modules, types),
    };

    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The one feature resolution every test build uses, the one clippy checks.
/// Cargo unifies a dependency's features only within one invocation, so an
/// invocation selecting other packages or features rebuilds the whole tree.
const WORKSPACE_ALL_FEATURES: [&str; 2] = ["--workspace", "--all-features"];

/// Runs cargo with clippy compiling the workspace's own crates, so one build
/// serves the lints and the tests, and any warning fails it. Passed as
/// arguments, as tests that run cargo would inherit environment variables.
fn cargo(args: &[&str]) -> bool {
    run("cargo", |command| {
        command
            .args(["--config", "build.rustc-workspace-wrapper='clippy-driver'"])
            .args(["--config", "build.warnings='deny'"])
            .args(args);
    })
}

/// The end-to-end tests, with the CLI's own: cargo builds the evenframe
/// binary both suites run only when a test of its crate is selected.
const CLI_AND_E2E: [&str; 4] = ["--test", "cli", "--test", "e2e"];

fn cmd_test(suite: Suite, extra: &[String]) -> bool {
    let test = |label: &str, targets: &[&str]| {
        header(label);
        let extra: Vec<&str> = extra.iter().map(String::as_str).collect();
        cargo(&[&["test"], &WORKSPACE_ALL_FEATURES[..], targets, &extra].concat())
    };
    let generated = || {
        header("generated output (deno, protoc, flatc)");
        generated::check()
    };
    match suite {
        Suite::All => test("tests (workspace, all features)", &[]) && generated(),
        Suite::Snapshot => test("snapshot tests", &["--test", "snapshot_tests"]) && generated(),
        Suite::E2e => test("e2e tests", &CLI_AND_E2E),
        Suite::Derive => test("derive tests", &DERIVE),
    }
}

/// The test targets over the derive.
const DERIVE: [&str; 8] = [
    "--test",
    "derive",
    "--test",
    "surreal_keys",
    "--test",
    "surreal_value",
    "--test",
    "ui",
];

/// The tests `test` runs.
enum Suite {
    All,
    Snapshot,
    E2e,
    Derive,
}

fn cmd_snapshot(action: SnapshotAction) -> bool {
    match action {
        SnapshotAction::Accept => run("cargo", |c| {
            c.args(["insta", "accept"]);
        }),
        SnapshotAction::Review => run("cargo", |c| {
            c.args(["insta", "review"]);
        }),
        SnapshotAction::Update => {
            header("regenerating snapshots");
            // A snapshot that changed fails its test; accepting is the point.
            if !cargo(
                &[
                    &["test"],
                    &WORKSPACE_ALL_FEATURES[..],
                    &["--test", "snapshot_tests"],
                ]
                .concat(),
            ) {
                println!("snapshot tests reported changes; accepting them");
            }
            header("accepting snapshots");
            run("cargo", |c| {
                c.args(["insta", "accept"]);
            })
        }
    }
}

fn header(label: &str) {
    println!("\n--- {label} ---");
}

fn project_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tooling should be in workspace root")
        .to_path_buf()
}

fn run(program: &str, configure: impl FnOnce(&mut Command)) -> bool {
    let mut cmd = Command::new(program);
    configure(&mut cmd);
    cmd.stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    match cmd.status() {
        Ok(status) => {
            if !status.success() {
                eprintln!("command failed with {status}");
            }
            status.success()
        }
        Err(e) => {
            eprintln!("failed to run {program}: {e}");
            false
        }
    }
}
