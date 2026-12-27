//! A run's way through the dialog: Start and Undo ask the engine, the answers land in the
//! dialog, the queued job goes to the operations' bar, and when it is over the panel selects
//! the renamed entries, the table shows their names and the log gets the pairs carried out.

use std::collections::HashMap;

use rc_engine::{
    Change, Command, JobChange, JobId, JobReport, JobSnapshot, JobState, SUBFOLDER_SEPARATOR,
};

use super::{Answer, Call, Preview, Queued, Running, Status, failure, fields};
use crate::{
    app::{
        App, Effect,
        file_ops::{FileOpsMsg, FollowUp, Submitted},
    },
    i18n::{error_text, t},
};

/// What a run that did not complete says: rolled back by its own job, with the first error; the
/// entries it left under temporary names, each with the name it was to get (RC-080-64); or that
/// Undo reverses what was done.
fn stopped_text(job: Option<&JobSnapshot>) -> String {
    let report = job.and_then(|job| job.report.as_ref());
    match report {
        Some(JobReport::RenameStopped {
            rolled_back: true, ..
        }) => {
            let code = job
                .and_then(|job| job.failures.last())
                .map_or("io", |failure| failure.code.as_str());
            t!("multi_rename.rolled_back", error = error_text(code))
        }
        Some(JobReport::RenameStopped { parked, .. }) if !parked.is_empty() => {
            let names = parked
                .iter()
                .map(|name| format!("{} -> {}", name.temp, name.new))
                .collect::<Vec<_>>()
                .join(", ");
            t!("multi_rename.parked", names = names)
        }
        _ => t!("multi_rename.stopped").to_owned(),
    }
}

impl App {
    /// Start: the run of the previewed input, only without a conflict.
    pub(super) fn mr_start(&mut self) -> Vec<Effect> {
        let Some(dialog) = self
            .multi_rename
            .as_mut()
            .filter(|dialog| dialog.can_start())
        else {
            return Vec::new();
        };
        let Ok(mut request) = dialog.request() else {
            return Vec::new();
        };
        // Exactly the names on screen, or nothing: the values are there already.
        request.values_within = None;
        request.expected = Some(dialog.new_names());
        dialog.pending_pairs = dialog.list.changes();
        dialog.asked = true;
        dialog.status = Status::Busy;
        let apply = Command::MultiRenameApply(request);
        vec![Effect::MultiRename(Call::Run {
            undo: false,
            command: apply,
        })]
    }

    /// Undo: the latest run reversed, this dialog's or an earlier one.
    pub(super) fn mr_undo(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.multi_rename.as_mut().filter(|dialog| !dialog.busy()) else {
            return Vec::new();
        };
        dialog.asked = true;
        dialog.status = Status::Busy;
        vec![Effect::MultiRename(Call::Run {
            undo: true,
            command: Command::MultiRenameUndo,
        })]
    }

    pub(super) fn mr_answer(&mut self, answer: Answer) -> Vec<Effect> {
        let Some(dialog) = self.multi_rename.as_mut() else {
            return Vec::new();
        };
        match answer {
            Answer::Stale => {}
            Answer::Preview(generation, plan) => {
                if generation == dialog.generation {
                    dialog.preview = match *plan {
                        Ok(plan) => {
                            let conflicts = plan.conflict_count();
                            let changes = plan
                                .items
                                .iter()
                                .filter(|item| item.change != Change::Unchanged)
                                .count();
                            let left = plan.pending_count();
                            dialog.list.set_items(plan.items);
                            if left > 0 {
                                dialog.preview = Preview::Reading { left };
                                let read_on = dialog.read_on().map(Effect::MultiRename);
                                return read_on.into_iter().collect();
                            }
                            Preview::Ready { changes, conflicts }
                        }
                        Err(error) => Preview::Failed(error),
                    };
                }
            }
            Answer::Fields(catalogue) => dialog.fields = fields::placeholders(&catalogue),
            Answer::Presets(Ok((presets, last))) => {
                dialog.presets = presets;
                dialog.last = last;
            }
            Answer::Presets(Err(code)) => dialog.status = failure(code),
            Answer::Queued {
                result: Err(code), ..
            } => {
                dialog.asked = false;
                dialog.pending_pairs.clear();
                dialog.status = failure(code);
                // The names on screen are not those the files give now: shown anew.
                if code == "rename_preview_outdated" {
                    return self.mr_refresh(false);
                }
            }
            Answer::Queued {
                undo,
                result: Ok(queued),
            } => return self.mr_queued(undo, *queued),
            Answer::Logged(Ok(count)) => {
                dialog.status = Status::Info(t!("multi_rename.logged", count = count));
            }
            Answer::Logged(Err(error)) => {
                dialog.status = Status::Error(t!("multi_rename.log_failed", error = error));
            }
            answer @ (Answer::Names(_) | Answer::Editing(_) | Answer::NextStep(_)) => {
                return self.mr_names_answer(answer);
            }
        }
        Vec::new()
    }

    /// The engine queued the run or the undo: its job goes to the operations' bar, which reads
    /// both panels again when it is over.
    fn mr_queued(&mut self, undo: bool, queued: Queued) -> Vec<Effect> {
        let Some(dialog) = self.multi_rename.as_mut() else {
            return Vec::new();
        };
        dialog.asked = false;
        let id = queued.job.id;
        let pairs = std::mem::take(&mut dialog.pending_pairs);
        dialog.running = Some(Running {
            job: id,
            undo,
            run: queued.run,
            dir: queued.dir,
            pairs: if undo { Vec::new() } else { pairs },
            before: dialog.list.names().to_vec(),
        });
        let submitted = Submitted {
            panel: dialog.panel,
            follow: FollowUp::Refresh,
            background: true,
            folders: Vec::new(),
            result: Ok(vec![queued.job]),
            detail: None,
            refused: None,
            asked: None,
            last_copies: None,
        };
        let mut effects = self.on_file_ops(FileOpsMsg::Submitted(Box::new(submitted)));
        // A job over before this answer came: its end was announced already.
        let state = self.engine.ops().job(id).ok().map(|job| job.state);
        if let Some(state) = state.filter(|state| state.is_finished()) {
            effects.extend(self.mr_finished(id, state));
        }
        effects
    }

    /// A change of a job the queue announced: the end of this dialog's run or undo.
    pub(in crate::app) fn multi_rename_job(
        &mut self,
        job: JobId,
        change: &JobChange,
    ) -> Vec<Effect> {
        match change {
            JobChange::Finished { state } => self.mr_finished(job, *state),
            _ => Vec::new(),
        }
    }

    /// After missed events (RC-110-27): a run or undo the queue has ended, or knows no longer,
    /// ends here too, so the dialog does not stay busy; one that still runs is left alone.
    pub(in crate::app) fn multi_rename_resync(&mut self) -> Vec<Effect> {
        let running = self
            .multi_rename
            .as_ref()
            .and_then(|dialog| dialog.running.as_ref());
        let Some(job) = running.map(|running| running.job) else {
            return Vec::new();
        };
        match self.engine.ops().job(job) {
            Ok(snapshot) if snapshot.state.is_finished() => self.mr_finished(job, snapshot.state),
            Ok(_) => Vec::new(),
            Err(_) => self.mr_finished(job, JobState::Cancelled),
        }
    }

    fn mr_finished(&mut self, job: JobId, state: JobState) -> Vec<Effect> {
        let Some(dialog) = self.multi_rename.as_mut() else {
            return Vec::new();
        };
        let Some(running) = dialog.running.take_if(|running| running.job == job) else {
            return Vec::new();
        };
        let completed = state == JobState::Completed;
        let mut effects = Vec::new();
        if running.undo {
            // An undo leaves no run to go on from (F5).
            dialog.next_names = None;
            if completed && let Some(names) = dialog.undo_names.pop() {
                dialog.list.set_names(names);
            }
            dialog.status = if completed {
                Status::Info(t!("multi_rename.undone").to_owned())
            } else {
                Status::Error(t!("multi_rename.undo_stopped").to_owned())
            };
        } else {
            if dialog.log {
                effects.push(Effect::MultiRename(Call::Log {
                    db: self.db.clone(),
                    run: running.run.clone(),
                    dir: running.dir.clone(),
                    pairs: running.pairs.clone(),
                    path: dialog.log_path.trim().to_owned(),
                }));
            }
            if completed {
                let renamed: HashMap<&str, &str> = running
                    .pairs
                    .iter()
                    .map(|(old, new)| (old.as_str(), new.as_str()))
                    .collect();
                // Entries moved into a subfolder have left the folder, and the table.
                let names: Vec<String> = running
                    .before
                    .iter()
                    .map(|name| renamed.get(name.as_str()).copied().unwrap_or(name.as_str()))
                    .filter(|name| !name.contains(SUBFOLDER_SEPARATOR))
                    .map(str::to_owned)
                    .collect();
                if dialog.selected {
                    let panel = Some(dialog.panel);
                    effects.push(Effect::Dispatch(
                        dialog.panel,
                        vec![
                            Command::DeselectAll { panel },
                            Command::ToggleSelection {
                                panel,
                                names: names.clone(),
                            },
                        ],
                    ));
                }
                dialog.list.set_names(names);
                dialog.ran(running.before);
                dialog.status = Status::Info(t!("multi_rename.done", count = running.pairs.len()));
            } else {
                dialog.next_names = None;
                let job = self.engine.ops().job(job).ok();
                dialog.status = Status::Error(stopped_text(job.as_ref()));
            }
        }
        if !dialog.open {
            self.multi_rename = None;
            return effects;
        }
        effects.extend(self.mr_refresh(false));
        effects
    }
}
