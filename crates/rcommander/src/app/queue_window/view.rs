//! Drawing the queue window: a large dialog over the window (`theme::large_dialog`) with a
//! one-line row per job - kind, source and target, lane (or "Runs at once"), state, progress -, the marked rows in the
//! theme's selection, a running job marked by an accent stripe and its state in the accent, its
//! file under its path and its bytes, speed and time left at the right edge (RC-010-26), the
//! context menu over the list (`menu_view.rs`), the cursor job's counts or how many jobs are
//! marked under the list with the running jobs' speed together and the speed limit (`speed.rs`)
//! beside them, the keys, and one row of buttons: the selection's at the left, the whole queue's -
//! one pause or resume button - and Close at the right.

use iced::{
    Element, Length,
    alignment::Horizontal,
    widget::{Column, Space, column, container, row, stack},
};
use rc_engine::{JobId, JobKind, JobState, QueueEntry, Reorder, VfsPath};
use rcubes::list::{Event, Heights, Keys, List};

use super::{
    AllToggle, QueueMsg, QueueWindow,
    figures::{detail, live, running_together, share, single},
};
use crate::{
    app::{App, Message},
    format,
    i18n::t,
    theme::{
        self, ROW_HEIGHT, Tokens,
        cubes::lists,
        fit::{self, line},
        focus,
        icon::Icon,
        layout::{self, button_row, primary_icon_button, secondary_button, secondary_icon_button},
        settle,
    },
};

/// The progress column: the bar, then the percentage.
const BAR_LENGTH: f32 = 110.0;
const PERCENT_WIDTH: f32 = 44.0;
/// The accent stripe at the left of a running job's row.
const RUNNING_STRIPE: f32 = 3.0;

fn msg(message: QueueMsg) -> Message {
    Message::Queue(message)
}

impl App {
    /// `base` with the queue window over it, while it is open.
    pub(crate) fn queue_layer<'a>(
        &'a self,
        base: Element<'a, Message>,
        tokens: &'static Tokens,
    ) -> Element<'a, Message> {
        // In a window of its own it draws there (`queue_window_view`).
        let Some(window) = self
            .queue_window
            .as_ref()
            .filter(|_| !self.dialog_windows.queue_own)
        else {
            return base;
        };
        let head = Message::titled_head(self.queue_title());
        // A large dialog: the list gets the window's room.
        let layer = theme::large_dialog(head, self.queue_card(window, tokens), tokens);
        stack![base, layer].into()
    }

    /// The queue's own window (RC-010-14): the same card, the system's title bar its head.
    pub(crate) fn queue_window_view(&self, tokens: &'static Tokens) -> Element<'_, Message> {
        match &self.queue_window {
            Some(window) => layout::window_body(self.queue_card(window, tokens), tokens),
            None => Space::new().into(),
        }
    }

    /// The window's title: the list shown and how many jobs it holds.
    pub(crate) fn queue_title(&self) -> String {
        self.queue_window
            .as_ref()
            .map_or_else(String::new, |window| {
                t!(
                    "queue.title",
                    name = super::lists_view::shown_name(window),
                    count = window.entries.len()
                )
            })
    }

    fn queue_card<'a>(
        &'a self,
        window: &'a QueueWindow,
        tokens: &'static Tokens,
    ) -> Element<'a, Message> {
        // The lanes and the heights are laid down with the entries, not at every frame
        // (`laid.rs`, RC-120-28). One lane for every job says nothing: its room goes to the
        // paths (RC-010-26).
        let one_lane = self.file_ops.hide_single_lane && single(&window.lanes);
        let list: Element<'a, Message> = if window.entries.is_empty() {
            container(line(t!("queue.empty")).color(tokens.text_secondary))
                .height(Length::Fill)
                .into()
        } else {
            // The jobs are one stop of the ring; the window moves the selection itself.
            let jobs = focus::choice(
                self.jobs(window, one_lane, tokens),
                "queue.jobs",
                None,
                None,
            );
            super::menu_view::with_menu(jobs, window, tokens)
        };
        let selected = window.selected.and_then(|job| window.entry(job));
        // The cursor job's counts and speed, or how many are marked: the rows stay one line.
        let detail = if window.marked.is_empty() {
            selected
                .and_then(|entry| detail(&entry.job))
                .unwrap_or_default()
        } else {
            t!("queue.marked", count = window.marked.len())
        };
        // Several jobs running: their speed together at the right (RC-010-26).
        let together = running_together(&window.entries)
            .filter(|_| !self.file_ops.hide_total_speed)
            .map(|(count, speed)| {
                t!(
                    "queue.running_together",
                    count = count,
                    speed = format::size(speed)
                )
            })
            .unwrap_or_default();
        let mut body = column![
            super::lists_view::lists_bar(window, tokens),
            list,
            row![
                fit::prose(detail)
                    .color(tokens.text_secondary)
                    .width(Length::Fill),
                fit::prose(together).color(tokens.text_secondary),
                super::speed::control(window, tokens),
            ]
            .spacing(16)
            .align_y(iced::Alignment::Center),
        ]
        .spacing(10);
        if let Some(field) = &window.limit_field {
            body = body.push(super::speed::field(field, tokens));
        }
        if let Some(confirm) = &window.confirm {
            let (question, yes, no) = confirm.texts();
            // Enter says yes.
            let name = question.clone();
            let row = button_row(
                Some(primary_icon_button(
                    Icon::Close,
                    yes,
                    Some(msg(QueueMsg::Confirm)),
                )),
                [secondary_button(no, Some(msg(QueueMsg::Keep)))],
                [Element::from(
                    fit::prose(question).color(tokens.status.danger),
                )],
            );
            body = body.push(settle::question(name, row));
        }
        body.push(fit::help_line(t!("queue.keys"), tokens))
            .push(self.queue_buttons(window, selected))
            .into()
    }

    /// The list of the jobs; only the rows in sight are built (RC-080-45).
    fn jobs<'a>(
        &'a self,
        window: &'a QueueWindow,
        one_lane: bool,
        tokens: &'static Tokens,
    ) -> List<'a, JobId, Message> {
        let entries = &window.entries;
        let held = self.modifiers_held();
        let keys = Keys::new(entries.len(), move |row| entries[row].job.id);
        let name = move |row: usize| route(&entries[row].job.kind);
        let row = move |row: usize| {
            let lane = window.lanes.get(row).filter(|_| !one_lane);
            self.entry_row(&entries[row], lane.cloned(), tokens)
        };
        let heights = Heights::some_higher(lists::JOB_ROW, ROW_HEIGHT, &window.tall);
        List::new("queue.jobs", keys, &window.drawn, name, row)
            .heights(heights)
            .look(lists::jobs())
            .stays()
            .row_style(move |row, _, _| {
                // The list counts the cursor as chosen while nothing is marked; here it is not.
                let job = entries[row].job.id;
                let cursor = window.selected == Some(job);
                let marked = window.marked.contains(&job);
                lists::row(tokens, cursor, marked, theme::alternate(row))
            })
            .on_event(move |event| match event {
                Event::Click { key, ctrl, shift } => msg(QueueMsg::Click {
                    job: key,
                    ctrl,
                    shift,
                }),
                // A double click is two clicks here, with the keys that are held.
                Event::Open(key) => msg(QueueMsg::Click {
                    job: key,
                    ctrl: held.ctrl,
                    shift: held.shift,
                }),
                Event::Menu { key, .. } => msg(QueueMsg::RowMenu(key)),
                // The keys are the window's and nothing is dragged, so no other event comes. Every
                // button that goes down sends this one already.
                _ => Message::Press,
            })
    }

    /// One job's row; `lane` is `None` while the window leaves its column out.
    fn entry_row<'a>(
        &'a self,
        entry: &'a QueueEntry,
        lane: Option<String>,
        tokens: &'static Tokens,
    ) -> Element<'a, Message> {
        let job = &entry.job;
        let share = share(job);
        let lane_shown = lane.is_some();
        let state = match entry.place {
            // Put back after a restart, or paused once its connection retries were spent.
            _ if job.resumable => t!("queue.state.interrupted").to_owned(),
            Some(place) => t!("queue.waiting_place", place = place + 1),
            None => state_label(job.state).to_owned(),
        };
        let running = job.state == JobState::Running;
        // A running job's file under its path, its bytes, speed and time left at the row's right
        // edge, as they come in: the same columns as the row above, the figures laid over them.
        let live = live(job).map(|(file, progress)| {
            let mut cells: Vec<Element<'a, Message>> = vec![
                Space::new().width(Length::FillPortion(2)).into(),
                fit::path_cell(file, 8, true, tokens),
            ];
            if lane_shown {
                cells.push(Space::new().width(Length::FillPortion(3)).into());
            }
            cells.extend([
                Space::new().width(Length::FillPortion(3)).into(),
                Space::new().width(BAR_LENGTH).into(),
                Space::new().width(PERCENT_WIDTH).into(),
            ]);
            let columns = fit::table_row(false, tokens, cells);
            let figures = container(line(progress).color(tokens.text_secondary))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Right)
                .align_y(iced::Alignment::Center);
            stack![columns, figures]
        });
        let state_color = if running {
            tokens.accent_text
        } else {
            tokens.text
        };
        let mut cells = vec![
            fit::cell(kind_label(&job.kind), 2, false, tokens),
            fit::path_cell(route(&job.kind), 8, false, tokens),
        ];
        cells.extend(lane.map(|lane| fit::path_cell(lane, 3, true, tokens)));
        cells.extend([
            fit::cut(state, theme::UI_FONT, Some(state_color), 3, tokens),
            theme::cubes::progress(kind_label(&job.kind), share, 6.0, BAR_LENGTH),
            line(format::percent(share)).width(PERCENT_WIDTH).into(),
        ]);
        // Every row keeps the stripe's room, so the columns stay in line.
        let stripe = container(Space::new())
            .width(RUNNING_STRIPE)
            .height(Length::Fill)
            .style(move |_| {
                container::Style::default().background(if running {
                    tokens.accent
                } else {
                    iced::Color::TRANSPARENT
                })
            });
        let content = Column::new()
            .push(fit::table_row(false, tokens, cells))
            .extend(live.map(Element::from));
        // The list draws the selection and the stripe behind it.
        row![stripe, content]
            .spacing(3)
            .height(Length::Shrink)
            .into()
    }

    /// One row: the selection's buttons at the left (disabled where they do not apply to it) and
    /// "Move to list", then Answer (Enter, while the cursor's job asks), the whole queue's buttons
    /// and Close. Pause and Resume take the selection too (RC-120-49): Resume while one of it is
    /// paused.
    fn queue_buttons<'a>(
        &'a self,
        window: &'a QueueWindow,
        selected: Option<&'a QueueEntry>,
    ) -> Element<'a, Message> {
        let chosen = window.chosen_entries();
        let waiting = chosen.iter().any(|entry| entry.place.is_some());
        let pause = if window.paused().is_empty() {
            let pausable = !window.pausable().is_empty();
            secondary_icon_button(
                Icon::Pause,
                t!("queue.pause"),
                pausable.then(|| msg(QueueMsg::Pause)),
            )
        } else {
            secondary_icon_button(
                Icon::Resume,
                t!("queue.resume"),
                Some(msg(QueueMsg::Resume)),
            )
        };
        // Waiting jobs leave the queue; started ones are cancelled after a yes.
        let (remove_icon, remove) = match chosen[..] {
            [one] if super::selection::started(one) => (Icon::Close, t!("ops.cancel")),
            _ => (Icon::Delete, t!("queue.remove")),
        };
        let reorder = |icon: Icon, label: &'static str, step: Reorder| {
            secondary_icon_button(icon, label, waiting.then(|| msg(QueueMsg::Move(step))))
        };
        let mut job = vec![
            reorder(Icon::MoveUp, t!("queue.up"), Reorder::Up),
            reorder(Icon::MoveDown, t!("queue.down"), Reorder::Down),
            // To the front: the arrow up to the line.
            reorder(Icon::Upload, t!("queue.front"), Reorder::Front),
            pause,
            secondary_icon_button(
                remove_icon,
                remove,
                (!chosen.is_empty()).then(|| msg(QueueMsg::Remove)),
            ),
        ];
        job.extend(super::lists_view::move_to(window));
        let answer = selected
            .filter(|entry| {
                entry.job.question.is_some() && self.file_ops.jobs.get(entry.job.id).is_some()
            })
            .map(|entry| {
                primary_icon_button(
                    Icon::GoTo,
                    t!("queue.answer"),
                    Some(msg(QueueMsg::Answer(entry.job.id))),
                )
            });
        let (icon, label, all) = match window.all {
            AllToggle::Resume => (
                Icon::Resume,
                t!("queue.resume_all"),
                Some(msg(QueueMsg::ResumeAll)),
            ),
            AllToggle::Pause => (
                Icon::Pause,
                t!("queue.pause_all"),
                Some(msg(QueueMsg::PauseAll)),
            ),
        };
        let queue = [
            secondary_icon_button(icon, label, all),
            secondary_icon_button(
                Icon::Delete,
                t!("queue.clear_finished"),
                Some(msg(QueueMsg::ClearFinished)),
            ),
            secondary_icon_button(Icon::Close, t!("queue.close"), Some(msg(QueueMsg::Close))),
        ];
        button_row(answer, queue, job)
    }
}

/// What a job does.
fn kind_label(kind: &JobKind) -> &'static str {
    match kind {
        JobKind::Copy { .. } | JobKind::CopyAs { .. } => t!("queue.kind.copy"),
        JobKind::Move { .. } | JobKind::MoveAs { .. } => t!("queue.kind.move"),
        JobKind::Delete { .. } => t!("queue.kind.delete"),
        JobKind::Mkdir { .. } => t!("queue.kind.mkdir"),
        JobKind::Rename { .. } => t!("queue.kind.rename"),
        JobKind::Extract { .. } => t!("queue.kind.extract"),
        JobKind::Pack { .. } => t!("queue.kind.pack"),
        JobKind::ArchiveUpdate { .. } => t!("queue.kind.archive_update"),
        JobKind::Scan { .. } => t!("queue.kind.scan"),
        _ => t!("queue.kind.other"),
    }
}

/// The first source, how many more, and the target: `a.txt and 2 more -> D:\out`.
fn route(kind: &JobKind) -> String {
    let shown = |path: &VfsPath| rc_engine::shown_path(path).display().to_string();
    if let JobKind::Scan {
        sources,
        written: Some(written),
        ..
    } = kind
    {
        // The check after unpacking or copying: its source is the folder they share.
        return t!(
            "queue.new_files",
            count = written.count,
            folder = sources.first().map(shown).unwrap_or_default()
        );
    }
    let (first, count, target) = match kind {
        JobKind::Copy { sources, target }
        | JobKind::Move { sources, target }
        | JobKind::Pack {
            sources, target, ..
        } => (sources.first(), sources.len(), Some(target)),
        JobKind::Extract {
            archives, target, ..
        } => (archives.first(), archives.len(), Some(target)),
        JobKind::Delete { sources, .. } | JobKind::Scan { sources, .. } => {
            (sources.first(), sources.len(), None)
        }
        JobKind::CopyAs { source, target } | JobKind::MoveAs { source, target } => {
            (Some(source), 1, Some(target))
        }
        JobKind::Rename { dir, .. } => (Some(dir), 1, None),
        _ => (None, 0, kind.lane()),
    };
    let from = first.map(shown).unwrap_or_default();
    let from = if count > 1 {
        t!("queue.sources", first = from, count = count - 1)
    } else {
        from
    };
    match target {
        Some(target) if !from.is_empty() => t!("queue.route", from = from, to = shown(target)),
        Some(target) => shown(target),
        None => from,
    }
}

fn state_label(state: JobState) -> &'static str {
    match state {
        JobState::Queued => t!("queue.state.queued"),
        JobState::Counting => t!("queue.state.counting"),
        JobState::Running => t!("queue.state.running"),
        JobState::Paused => t!("ops.paused"),
        JobState::Waiting => t!("queue.state.asking"),
        JobState::Completed => t!("queue.state.completed"),
        JobState::Cancelled => t!("queue.state.cancelled"),
        JobState::Failed => t!("queue.state.failed"),
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
