//! A run's progress, kept in `.verify/<id>.json` so a later run can pick up
//! what it left.

use super::step::Step;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Not started, or stopped before it finished.
    Pending,
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRecord {
    pub step: Step,
    pub outcome: Outcome,
    /// The state of the step's files when it last ran.
    pub fingerprint: Option<String>,
}

impl StepRecord {
    pub fn pending(step: Step) -> Self {
        Self {
            step,
            outcome: Outcome::Pending,
            fingerprint: None,
        }
    }
}

/// What decides which steps a run has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    /// The steps reached by what changed since the branch left this one.
    Since(String),
    Full,
    /// The steps named in `--pipeline`, in that order.
    Steps(Vec<Step>),
}

/// How a run treats what an earlier one finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickUp {
    /// Run every step that has not passed.
    Retry,
    /// Run every step that has not finished; a failed one stays failed.
    Resume,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub scope: Scope,
    pub steps: Vec<StepRecord>,
}

impl RunRecord {
    /// This run's steps for a later run over `selected`. A pass is kept only
    /// while `fingerprint` still gives the state it passed on.
    pub fn pick_up(
        &self,
        selected: &[Step],
        how: PickUp,
        fingerprint: impl Fn(Step) -> Result<String, String>,
    ) -> Result<Vec<StepRecord>, String> {
        selected
            .iter()
            .map(|&step| {
                let Some(earlier) = self.steps.iter().find(|record| record.step == step) else {
                    return Ok(StepRecord::pending(step));
                };
                let kept = match earlier.outcome {
                    Outcome::Passed => earlier.fingerprint == Some(fingerprint(step)?),
                    Outcome::Failed => how == PickUp::Resume,
                    Outcome::Pending => false,
                };
                Ok(if kept {
                    earlier.clone()
                } else {
                    StepRecord::pending(step)
                })
            })
            .collect()
    }
}

/// The directory holding each run's record.
pub struct Runs {
    directory: PathBuf,
}

impl Runs {
    pub fn open(directory: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&directory)
            .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
        Ok(Self { directory })
    }

    fn path(&self, id: &str) -> PathBuf {
        self.directory.join(format!("{id}.json"))
    }

    /// Writes the record beside itself and renames it into place, so a run
    /// stopped mid-write keeps its previous state.
    pub fn save(&self, record: &RunRecord) -> Result<(), String> {
        let path = self.path(&record.id);
        let staged = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(record)
            .map_err(|error| format!("cannot encode the run `{}`: {error}", record.id))?;
        fs::write(&staged, text)
            .and_then(|()| fs::rename(&staged, &path))
            .map_err(|error| format!("cannot save the run at {}: {error}", path.display()))
    }

    /// An id no run has: the time, as the ids sort by age.
    pub fn new_id(&self) -> Result<String, String> {
        let id = jiff::Timestamp::now()
            .strftime("%Y%m%dT%H%M%SZ")
            .to_string();
        if self.path(&id).exists() {
            return Err(format!(
                "a run `{id}` already exists; start again in a second"
            ));
        }
        Ok(id)
    }

    pub fn latest(&self) -> Result<RunRecord, String> {
        let unreadable = |path: &Path, error: &dyn std::fmt::Display| {
            format!("cannot read {}: {error}", path.display())
        };
        let mut paths = Vec::new();
        for entry in
            fs::read_dir(&self.directory).map_err(|error| unreadable(&self.directory, &error))?
        {
            let path = entry
                .map_err(|error| unreadable(&self.directory, &error))?
                .path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                paths.push(path);
            }
        }
        let path = paths
            .into_iter()
            .max()
            .ok_or_else(|| format!("no run to pick up in {}", self.directory.display()))?;
        let text = fs::read_to_string(&path).map_err(|error| unreadable(&path, &error))?;
        serde_json::from_str(&text)
            .map_err(|error| format!("{}; start a new run", unreadable(&path, &error)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Outcome, PickUp, RunRecord, Runs, Scope, StepRecord};
    use crate::verify::step::Step;
    use tempfile::TempDir;

    fn finished(step: Step, outcome: Outcome) -> StepRecord {
        StepRecord {
            step,
            outcome,
            fingerprint: Some("then".to_owned()),
        }
    }

    fn run() -> RunRecord {
        RunRecord {
            id: "20260101T000000Z".to_owned(),
            scope: Scope::Full,
            steps: vec![
                finished(Step::Fmt, Outcome::Passed),
                finished(Step::Clippy, Outcome::Failed),
                StepRecord::pending(Step::Tests),
            ],
        }
    }

    const ALL: [Step; 3] = [Step::Fmt, Step::Clippy, Step::Tests];

    #[test]
    fn a_retry_runs_the_failed_and_the_unfinished() {
        let steps = run()
            .pick_up(&ALL, PickUp::Retry, |_| Ok("then".to_owned()))
            .unwrap();
        assert_eq!(
            steps,
            [
                finished(Step::Fmt, Outcome::Passed),
                StepRecord::pending(Step::Clippy),
                StepRecord::pending(Step::Tests),
            ]
        );
    }

    #[test]
    fn a_resume_leaves_the_failed_step_failed_even_after_an_edit() {
        let steps = run()
            .pick_up(&ALL, PickUp::Resume, |_| Ok("now".to_owned()))
            .unwrap();
        assert_eq!(
            steps,
            [
                StepRecord::pending(Step::Fmt),
                finished(Step::Clippy, Outcome::Failed),
                StepRecord::pending(Step::Tests),
            ]
        );
    }

    #[test]
    fn a_pass_is_dropped_once_its_files_change() {
        let steps = run()
            .pick_up(&[Step::Fmt], PickUp::Retry, |_| Ok("now".to_owned()))
            .unwrap();
        assert_eq!(steps, [StepRecord::pending(Step::Fmt)]);
    }

    #[test]
    fn a_pick_up_follows_the_new_selection() {
        let steps = run()
            .pick_up(&[Step::Fmt, Step::E2e], PickUp::Retry, |_| {
                Ok("then".to_owned())
            })
            .unwrap();
        assert_eq!(
            steps,
            [
                finished(Step::Fmt, Outcome::Passed),
                StepRecord::pending(Step::E2e),
            ]
        );
    }

    #[test]
    fn a_tree_that_cannot_be_read_keeps_no_pass() {
        let failure = run().pick_up(&ALL, PickUp::Retry, |_| Err("no git".to_owned()));
        assert_eq!(failure, Err("no git".to_owned()));
    }

    #[test]
    fn the_latest_run_is_read_back() {
        let directory = TempDir::new().unwrap();
        let runs = Runs::open(directory.path().join("runs")).unwrap();
        assert!(runs.latest().unwrap_err().contains("no run to pick up"));

        let earlier = RunRecord {
            id: "20250101T000000Z".to_owned(),
            ..run()
        };
        runs.save(&run()).unwrap();
        runs.save(&earlier).unwrap();
        assert_eq!(runs.latest().unwrap(), run());
    }

    #[test]
    fn a_damaged_record_is_refused() {
        let directory = TempDir::new().unwrap();
        let runs = Runs::open(directory.path().to_owned()).unwrap();
        std::fs::write(directory.path().join("1.json"), "{}").unwrap();
        assert!(runs.latest().unwrap_err().contains("start a new run"));
    }
}
