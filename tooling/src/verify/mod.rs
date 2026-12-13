//! `verify`: every check the repository holds itself to, as named steps. A
//! run takes the steps the branch's changes reach, cheapest first, and stops
//! at the first failure. A later run can pick up what it left.

mod git;
mod record;
mod scope;
mod step;

pub use record::{PickUp, Scope};
pub use step::{Fixes, Step};

use crate::{header, project_root};
use record::{Outcome, RunRecord, Runs, StepRecord};
use std::time::Instant;

/// The branch a run compares with unless told otherwise.
pub const BASE: &str = "origin/main";

pub enum Request {
    New(Scope),
    /// Carry on the latest run, over the scope it had.
    PickUp(PickUp),
}

/// What a run does about a failed step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFailure {
    Stop,
    KeepGoing,
}

pub fn cmd_verify(request: Request, fixes: Fixes, on_failure: OnFailure) -> bool {
    match verify(request, fixes, on_failure) {
        Ok(passed) => passed,
        Err(problem) => {
            eprintln!("verify: {problem}");
            false
        }
    }
}

fn verify(request: Request, fixes: Fixes, on_failure: OnFailure) -> Result<bool, String> {
    let runs = Runs::open(project_root().join(".verify"))?;
    let mut record = match request {
        Request::New(scope) => RunRecord {
            id: runs.new_id()?,
            steps: select(&scope)?
                .into_iter()
                .map(StepRecord::pending)
                .collect(),
            scope,
        },
        Request::PickUp(how) => {
            let mut record = runs.latest()?;
            let selected = select(&record.scope)?;
            let tree = git::tree()?;
            record.steps =
                record.pick_up(&selected, how, |step| scope::fingerprint(step, &tree))?;
            for step in &record.steps {
                match step.outcome {
                    Outcome::Passed => println!("  already passed: {}", step.step.label()),
                    Outcome::Failed => println!("  left failed: {}", step.step.label()),
                    Outcome::Pending => {}
                }
            }
            record
        }
    };
    println!("verify run `{}`", record.id);
    execute(
        &mut record,
        on_failure,
        |record| runs.save(record),
        |step| scope::fingerprint(step, &git::tree()?),
        |step| {
            header(step.label());
            let started = Instant::now();
            let passed = step.run(fixes);
            println!("({}s)", started.elapsed().as_secs());
            passed
        },
    )?;
    Ok(report(&record))
}

/// The steps of `scope`, printing why each one runs.
fn select(scope: &Scope) -> Result<Vec<Step>, String> {
    let base = match scope {
        Scope::Full => return Ok(Step::ALL.to_vec()),
        Scope::Steps(steps) => return Ok(steps.clone()),
        Scope::Since(base) => base,
    };
    let selection = scope::select(&git::changed_files(base)?);
    println!("selected by what changed since {base}:");
    for (step, reason) in &selection {
        println!("  {}: {reason}", step.label());
    }
    Ok(selection.into_iter().map(|(step, _)| step).collect())
}

/// Runs each pending step of `record`, saving it as it goes.
fn execute(
    record: &mut RunRecord,
    on_failure: OnFailure,
    save: impl Fn(&RunRecord) -> Result<(), String>,
    fingerprint: impl Fn(Step) -> Result<String, String>,
    mut run: impl FnMut(Step) -> bool,
) -> Result<(), String> {
    save(record)?;
    for position in 0..record.steps.len() {
        let Some(pending) = record
            .steps
            .get_mut(position)
            .filter(|step| step.outcome == Outcome::Pending)
        else {
            continue;
        };
        // A step that fixes the tree passes on what it leaves; any other, on
        // what it started with, whatever is edited meanwhile.
        let before = fingerprint(pending.step)?;
        let passed = run(pending.step);
        pending.fingerprint = Some(if pending.step.fixes() {
            fingerprint(pending.step)?
        } else {
            before
        });
        pending.outcome = if passed {
            Outcome::Passed
        } else {
            Outcome::Failed
        };
        save(record)?;
        if !passed && on_failure == OnFailure::Stop {
            break;
        }
    }
    Ok(())
}

/// Prints how the run ended and returns whether every step passed.
fn report(record: &RunRecord) -> bool {
    let unfinished: Vec<&StepRecord> = record
        .steps
        .iter()
        .filter(|step| step.outcome != Outcome::Passed)
        .collect();
    if unfinished.is_empty() {
        println!("\n=== all checks passed (run `{}`) ===", record.id);
        return true;
    }
    eprintln!(
        "\n=== verify failed ({}/{} steps) ===",
        unfinished.len(),
        record.steps.len()
    );
    for step in unfinished {
        let state = match step.outcome {
            Outcome::Failed => "FAIL",
            Outcome::Pending => "NOT RUN",
            Outcome::Passed => "PASS",
        };
        eprintln!("  {state}: {}", step.step.label());
    }
    eprintln!("run what is left with `verify --retry`, or `--resume` to leave out what failed");
    false
}

#[cfg(test)]
mod tests {
    use super::record::{Outcome, RunRecord, StepRecord};
    use super::{OnFailure, Scope, Step, execute, report};
    use std::cell::{Cell, RefCell};

    fn record(steps: Vec<StepRecord>) -> RunRecord {
        RunRecord {
            id: "run".to_owned(),
            scope: Scope::Full,
            steps,
        }
    }

    fn pending(steps: &[Step]) -> RunRecord {
        record(steps.iter().copied().map(StepRecord::pending).collect())
    }

    fn outcomes(record: &RunRecord) -> Vec<Outcome> {
        record.steps.iter().map(|step| step.outcome).collect()
    }

    /// Runs `record` with `failing` failing, and returns the steps that ran.
    fn ran(record: &mut RunRecord, failing: Step, on_failure: OnFailure) -> Vec<Step> {
        let mut ran = Vec::new();
        execute(
            record,
            on_failure,
            |_| Ok(()),
            |_| Ok("state".to_owned()),
            |step| {
                ran.push(step);
                step != failing
            },
        )
        .unwrap();
        ran
    }

    #[test]
    fn a_run_stops_at_the_first_failure() {
        let mut run = pending(&[Step::Fmt, Step::Clippy, Step::Tests]);
        assert_eq!(
            ran(&mut run, Step::Clippy, OnFailure::Stop),
            [Step::Fmt, Step::Clippy]
        );
        assert_eq!(
            outcomes(&run),
            [Outcome::Passed, Outcome::Failed, Outcome::Pending]
        );
        assert!(!report(&run));
    }

    #[test]
    fn keep_going_runs_past_a_failure_and_still_fails() {
        let mut run = pending(&[Step::Clippy, Step::Tests]);
        assert_eq!(
            ran(&mut run, Step::Clippy, OnFailure::KeepGoing),
            [Step::Clippy, Step::Tests]
        );
        assert_eq!(outcomes(&run), [Outcome::Failed, Outcome::Passed]);
        assert!(!report(&run));
    }

    #[test]
    fn finished_steps_are_not_run_and_a_failed_one_fails_the_run() {
        let finished = |step, outcome| StepRecord {
            step,
            outcome,
            fingerprint: Some("state".to_owned()),
        };
        let mut run = record(vec![
            finished(Step::Fmt, Outcome::Passed),
            finished(Step::Clippy, Outcome::Failed),
            StepRecord::pending(Step::Tests),
        ]);
        assert_eq!(
            ran(&mut run, Step::Advisories, OnFailure::Stop),
            [Step::Tests]
        );
        assert!(!report(&run));
    }

    #[test]
    fn a_fixing_step_records_the_tree_it_leaves_and_another_the_one_it_met() {
        let version = Cell::new(0);
        let mut run = pending(&[Step::Fmt, Step::Tests]);
        execute(
            &mut run,
            OnFailure::Stop,
            |_| Ok(()),
            |_| Ok(version.get().to_string()),
            |_| {
                version.set(version.get() + 1);
                true
            },
        )
        .unwrap();
        let fingerprints: Vec<Option<&str>> = run
            .steps
            .iter()
            .map(|step| step.fingerprint.as_deref())
            .collect();
        assert_eq!(fingerprints, [Some("1"), Some("1")]);
    }

    #[test]
    fn progress_is_saved_after_every_step() {
        let saved = RefCell::new(Vec::new());
        let mut run = pending(&[Step::Fmt, Step::Tests]);
        execute(
            &mut run,
            OnFailure::Stop,
            |record| {
                saved.borrow_mut().push(outcomes(record));
                Ok(())
            },
            |_| Ok("state".to_owned()),
            |_| true,
        )
        .unwrap();
        assert_eq!(
            saved.into_inner(),
            [
                [Outcome::Pending, Outcome::Pending],
                [Outcome::Passed, Outcome::Pending],
                [Outcome::Passed, Outcome::Passed],
            ]
        );
    }

    #[test]
    fn a_record_that_cannot_be_saved_runs_nothing() {
        let mut run = pending(&[Step::Fmt]);
        let failure = execute(
            &mut run,
            OnFailure::Stop,
            |_| Err("disk full".to_owned()),
            |_| Ok("state".to_owned()),
            |_| panic!("no step should run"),
        );
        assert_eq!(failure, Err("disk full".to_owned()));
    }
}
