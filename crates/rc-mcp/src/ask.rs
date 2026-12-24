//! Who answers when the policy says `ask` (RC-010-13): the person in the window, or nobody.
//!
//! While the rCommander window is open, the question goes there ([`Engine::ask_mcp`]): the call
//! waits up to [`ANSWER_WITHIN`] for the person and runs only on "allow"; "deny" ends it with
//! `denied_by_user`, silence with `timed_out`. A confirmation code counts for nothing then - it
//! would be the agent answering its own question. The question shows the call's arguments
//! through the same mask as every answer, clipped, with control and direction characters
//! spelled out, so a file name cannot dress up as something else. "Allow for this session" is
//! offered for write tools, per MCP session and tool, and for the executing tools that name
//! their target - the terminal `terminal_send_input` types into, the connection `ssh_exec` runs
//! on - per session, tool and target, for the minutes of
//! [`rc_engine::settings::MCP_EXEC_SESSION_MINUTES_KEY`] (RC-010-27); and for
//! `terminal_read_screen`, destructive since RC-080-66, per session and terminal. The engine
//! keeps the grants (`Engine::mcp_grants`), so the window shows them and takes them back.
//!
//! Without a window (`rcommander mcp` serving headless) nobody can be asked: the call is refused
//! with `headless_ask_denied`, unless a person switched on
//! [`rc_engine::settings::MCP_HEADLESS_CODE_KEY`] in the window's settings - then the
//! single-use confirmation code of `confirm.rs` stands in. The gate reads both settings with
//! the policy, in one query ([`GateSettings`]).
//!
//! What the person reads is what runs (RC-080-34): an executing or destructive call an argument
//! of which the mask would change is refused before anyone is asked ([`refuse_masked`]), a value
//! is measured as the call carries it, not as it is shown, and a call that reads a panel's
//! selection, cursor or folder runs with what the question showed of it (`freeze.rs`).
//!
//! The freeze holds on the two ways without a question in the window, too (RC-080-55): a call
//! allowed for the session runs frozen to the panels as they stand when it comes, pinned; and a
//! headless code is issued for the frozen call - its answer names the arguments written out,
//! masked and clipped as the window shows them - and redeeming it runs exactly that call, pinned,
//! whatever the panel shows by then. A panel moved elsewhere meanwhile refuses with
//! `panel_changed`.
//!
//! The question about `workspaces_apply` names the workspace and where its panels go, not only
//! its id (`workspace_shown.rs`, RC-110-21); one about a new host or a copy onto a server names
//! the server, and its grant for the session holds for that server only (`remote_ask.rs`,
//! RC-110-59). What a call names by a number only - a connection, a button, an entry to delete -
//! is written out, and a panel's folder stands behind its server (`named.rs`, RC-130-31). The answer
//! holds for what the question named only: it is read again before the call runs (`about.rs`).

use std::time::Duration;

use rc_engine::{
    CommandClass, Engine, MAX_SHOWN_CHARS, McpArgument, McpAsk, McpPanelContext, McpSessionOffer,
    McpVerdict, PanelId, SCREEN_TOOL, mcp_readable as readable,
};
use rmcp::model::CallToolResult;
use serde_json::{Map, Value};

use crate::{
    about::{self, About, Run},
    answer::{error_result, json_result},
    config::SETTINGS_PAGE,
    confirm::{Held, question, subject_of},
    freeze::{Frozen, as_frozen, freeze, shown_without_a_window},
    gate_settings::GateSettings,
    named::{self, Named},
    remote_ask::{self, Remote},
    server::McpContext,
    workspace_shown,
};

mod texts;

pub(crate) use texts::shown;
use texts::{refuse_masked, too_long_to_show, too_many_to_show};

/// How long a call waits for the person.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(120);

/// How many arguments a question shows, and how many characters of each (`readable`).
const MAX_ARGUMENTS: usize = 32;
pub(crate) const MAX_VALUE_CHARS: usize = MAX_SHOWN_CHARS;

/// What the gate does with a call its policy asks about.
#[derive(Debug)]
pub(crate) enum Gate {
    /// Run it: with the arguments and the pinned panels the question showed, where it froze
    /// them (`freeze.rs`), else as called.
    Run(Option<Frozen>),
    /// End it with this answer.
    Answer(CallToolResult),
}

/// The gate's step for a call its policy asks about; `remote` the server it writes to or the new
/// host it saves, where it does (`remote_ask.rs`).
pub(crate) async fn ask(
    context: &McpContext,
    settings: &GateSettings,
    session: &str,
    tool: &str,
    class: CommandClass,
    arguments: Option<&Map<String, Value>>,
    remote: Option<&Remote>,
) -> Result<Gate, rmcp::ErrorData> {
    let engine = &context.engine;
    // `workspaces_apply` is asked about with its workspace's places written out (RC-110-21).
    let described = match workspace_shown::described(engine, tool, arguments).await {
        Ok(described) => described,
        Err(refusal) => return Ok(Gate::Answer(refusal)),
    };
    let arguments = described.as_ref().or(arguments);
    if let Some(refusal) =
        too_many_to_show(tool, arguments).or_else(|| refuse_masked(tool, class, arguments, engine))
    {
        return Ok(Gate::Answer(refusal));
    }
    // A grant for one server is none for another (RC-110-59).
    let offer = session_offer(settings, class, tool, arguments)
        .map(|(offered, target)| (offered, target.or_else(|| remote.map(Remote::grant))));
    if let Some((_, target)) = &offer
        && engine.mcp_allowed_for_session(session, tool, target.as_deref())
    {
        // No question, but the call runs as the panels stand now, pinned (RC-080-55).
        return Ok(match freeze(engine, tool, arguments) {
            Ok(frozen) => about::granted(context, tool, arguments, remote, frozen).await,
            Err(refusal) => Gate::Answer(refusal),
        });
    }
    // A call allowed for the session shows no question; any other one must fit into it.
    if let Some(refusal) = too_long_to_show(tool, arguments) {
        return Ok(Gate::Answer(refusal));
    }
    if engine.has_window() {
        let frozen = match frozen_to_show(context, tool, class, arguments, true).await {
            Ok(frozen) => frozen,
            Err(refusal) => return Ok(Gate::Answer(refusal)),
        };
        let asked = frozen
            .as_ref()
            .map_or(arguments, |frozen| Some(&frozen.shown));
        let run = Run::of(tool, arguments, frozen.as_ref());
        let about = About::of(context, run, remote).await;
        let mut arguments_shown = shown(tool, asked, engine);
        add_missing(
            &mut arguments_shown,
            remote_ask::shown(remote, tool, run.arguments, engine),
        );
        add_missing(
            &mut arguments_shown,
            names(&about.named, tool, engine, true),
        );
        let ask = McpAsk {
            tool: tool.to_owned(),
            class,
            arguments: arguments_shown,
            panel: asked
                .and_then(|arguments| arguments.get("panel"))
                .and_then(|panel| serde_json::from_value::<PanelId>(panel.clone()).ok()),
            cursor: takes_the_cursor(tool, arguments),
            session: offer.as_ref().map(|(session, _)| *session),
        };
        let panel = match &frozen {
            Some(frozen) => frozen.context.clone(),
            None => {
                let shown = engine.freeze_mcp_panel(ask.panel, ask.cursor);
                McpPanelContext {
                    path: readable(&named::place(context, &shown.path, true).await),
                    ..shown.context
                }
            }
        };
        let verdict = engine
            .ask_mcp_about(ask, panel, context.answer_within)
            .await;
        let refused = match verdict {
            McpVerdict::Allowed | McpVerdict::AllowedForSession => {
                // Its workspace as the question showed it, or not at all (RC-110-21), and so
                // everything else it named (RC-130-31).
                if let Some(refusal) =
                    workspace_shown::changed(engine, tool, described.as_ref()).await
                {
                    return Ok(Gate::Answer(refusal));
                }
                if !about.holds(context, run).await {
                    return Ok(Gate::Answer(about::changed(tool)));
                }
                if verdict == McpVerdict::AllowedForSession
                    && let Some((offered, target)) = offer
                {
                    allow_for_session(engine, session, tool, offered, target);
                }
                return Ok(Gate::Run(frozen));
            }
            McpVerdict::Denied => error_result(
                "denied_by_user",
                &format!(
                    "the person declined {tool} in the rCommander window; nothing was done. Do \
                     not call it again unless they ask for it"
                ),
            ),
            McpVerdict::TimedOut => error_result(
                "timed_out",
                &format!(
                    "nobody answered the question about {tool} in the rCommander window within \
                     {} seconds; nothing was done",
                    context.answer_within.as_secs()
                ),
            ),
            McpVerdict::Busy => error_result(
                "too_many_questions",
                "too many calls wait for the person in the rCommander window; nothing was done",
            ),
            // The window went away in between: as headless.
            McpVerdict::NoWindow => {
                return headless(context, settings, session, tool, class, arguments, remote).await;
            }
        };
        return Ok(Gate::Answer(refused));
    }
    headless(context, settings, session, tool, class, arguments, remote).await
}

/// The call frozen to what a question shows of it (`freeze.rs`), and what the freeze wrote out
/// held to the limits of the question as the call was; `Ok(None)` for a tool that reads no panel.
/// The question is the `person`'s in the window, or an agent's answer.
async fn frozen_to_show(
    context: &McpContext,
    tool: &str,
    class: CommandClass,
    arguments: Option<&Map<String, Value>>,
    person: bool,
) -> Result<Option<Frozen>, CallToolResult> {
    let engine = &context.engine;
    let mut frozen = freeze(engine, tool, arguments)?;
    if let Some(frozen) = &mut frozen {
        let asked = Some(&frozen.shown);
        if let Some(refusal) = too_many_to_show(tool, asked)
            .or_else(|| refuse_masked(tool, class, asked, engine))
            .or_else(|| too_long_to_show(tool, asked))
        {
            return Err(refusal);
        }
        // Not among what is held to the limits: a server's name is not the call's to shorten.
        named::name_panels(context, frozen, person).await;
    }
    Ok(frozen)
}

/// What the question names besides the arguments, ready to show.
fn names(named: &Named, tool: &str, engine: &Engine, person: bool) -> Vec<McpArgument> {
    shown(tool, Some(&named.arguments(person)), engine)
}

/// Adds the arguments of `more` whose names are not `shown` yet.
fn add_missing(shown: &mut Vec<McpArgument>, more: Vec<McpArgument>) {
    for argument in more {
        if !shown.iter().any(|there| there.name == argument.name) {
            shown.push(argument);
        }
    }
}

/// What "allow for this session" would grant this call, and the target it is bound to: a
/// write tool the whole session, an executing tool that names its target ([`exec_target`])
/// that target for the setting's minutes ([`GateSettings::exec_minutes`]), `terminal_read_screen`
/// its terminal for the session; any other destructive tool, an executing one without a target
/// or with 0 minutes nothing.
fn session_offer(
    settings: &GateSettings,
    class: CommandClass,
    tool: &str,
    arguments: Option<&Map<String, Value>>,
) -> Option<(McpSessionOffer, Option<String>)> {
    // Reading a terminal's screen asks as a destructive call does (RC-080-66, owner 2026-11-05):
    // it shows what was typed there. The person may allow it on that terminal for the session.
    if tool == SCREEN_TOOL {
        let target = numbered_target("terminal", arguments)?;
        return Some((McpSessionOffer::Session, Some(target)));
    }
    match class {
        CommandClass::Write => Some((McpSessionOffer::Session, None)),
        CommandClass::Exec => {
            let target = exec_target(tool, arguments)?;
            let minutes = settings.exec_minutes;
            (minutes > 0).then_some((McpSessionOffer::Minutes(minutes), Some(target)))
        }
        CommandClass::Read | CommandClass::Destructive | CommandClass::GuiOnly => None,
    }
}

/// The target an executing tool's grant is bound to: the terminal `terminal_send_input` types
/// into, the connection `ssh_exec` runs on, as `name=value`. Every other executing tool starts
/// something new with each call and is asked each time.
fn exec_target(tool: &str, arguments: Option<&Map<String, Value>>) -> Option<String> {
    let name = match tool {
        "terminal_send_input" => "terminal",
        "ssh_exec" => "connection_id",
        _ => return None,
    };
    numbered_target(name, arguments)
}

/// A grant's target from the number the call gives under `name`, as `name=value`; `None`
/// without one.
fn numbered_target(name: &str, arguments: Option<&Map<String, Value>>) -> Option<String> {
    let value = arguments?.get(name)?;
    (value.is_u64() || value.is_i64()).then(|| format!("{name}={value}"))
}

/// Remembers the person's "allow for this session"; one with minutes is dropped when they are
/// up, so the window's status bar stops showing it.
fn allow_for_session(
    engine: &Engine,
    session: &str,
    tool: &str,
    offered: McpSessionOffer,
    target: Option<String>,
) {
    let within = match offered {
        McpSessionOffer::Session => None,
        McpSessionOffer::Minutes(minutes) => Some(Duration::from_secs(u64::from(minutes) * 60)),
    };
    engine.allow_mcp_for_session(session, tool, target, within);
    if let Some(within) = within {
        let engine = engine.clone();
        tokio::spawn(async move {
            tokio::time::sleep(within).await;
            engine.prune_mcp_grants();
        });
    }
}

/// No window to ask in: refused, or the confirmation code where a person allowed that.
async fn headless(
    context: &McpContext,
    settings: &GateSettings,
    session: &str,
    tool: &str,
    class: CommandClass,
    arguments: Option<&Map<String, Value>>,
    remote: Option<&Remote>,
) -> Result<Gate, rmcp::ErrorData> {
    if !settings.headless_codes {
        return Ok(Gate::Answer(error_result(
            "headless_ask_denied",
            &format!(
                "{tool} needs a person's answer, and no rCommander window is open to ask in; \
                 nothing was done. Ask the person to start rCommander, or to allow confirmation \
                 codes without a window under {SETTINGS_PAGE}"
            ),
        )));
    }
    let offered = arguments
        .and_then(|arguments| arguments.get("confirmation"))
        .and_then(Value::as_str);
    let confirmations = &context.confirmations;
    // A code runs the call it was issued for, frozen then, if this is the same call (RC-080-55).
    if let Some(code) = offered
        && let Some(held) = confirmations.redeem_for(session, tool, code, |held| match held {
            Some(held) => subject_of(Some(&as_frozen(arguments, held))),
            None => subject_of(arguments),
        })
    {
        let run = Run::of(tool, arguments, held.frozen.as_ref());
        // Where it names something else by now, the person is asked anew (RC-130-31).
        if held.about.holds(context, run).await {
            return Ok(Gate::Run(held.frozen));
        }
    }
    let engine = &context.engine;
    let frozen = match frozen_to_show(context, tool, class, arguments, false).await {
        Ok(frozen) => frozen,
        Err(refusal) => return Ok(Gate::Answer(refusal)),
    };
    let (subject, mut arguments_shown) = match &frozen {
        Some(frozen) => (
            subject_of(Some(&frozen.arguments)),
            shown(tool, Some(&shown_without_a_window(frozen)), engine),
        ),
        None => (subject_of(arguments), shown(tool, arguments, engine)),
    };
    let run = Run::of(tool, arguments, frozen.as_ref());
    let about = About::of(context, run, remote).await;
    let told = remote.map(Remote::told);
    add_missing(
        &mut arguments_shown,
        remote_ask::shown(told.as_ref(), tool, run.arguments, engine),
    );
    add_missing(
        &mut arguments_shown,
        names(&about.named, tool, engine, false),
    );
    let held = Held { frozen, about };
    let code = confirmations.ask_for(session, tool, subject.as_deref(), held);
    Ok(Gate::Answer(json_result(&question(
        tool,
        &code,
        class.as_str(),
        &arguments_shown,
    ))?))
}

/// Whether the call opens the entry under the cursor whatever is selected: `file_open` without
/// a `path` (RC-080-12), so the question names that entry rather than the selection.
fn takes_the_cursor(tool: &str, arguments: Option<&Map<String, Value>>) -> bool {
    tool == "file_open"
        && arguments
            .and_then(|arguments| arguments.get("path"))
            .is_none_or(Value::is_null)
}

/// Lets the tests of other modules keep the confirmation-code path: what a person switches on
/// in the window's settings.
#[cfg(test)]
pub(crate) async fn allow_headless_codes(db: &rc_db::Db) {
    db.set(rc_engine::settings::MCP_HEADLESS_CODE_KEY, &true)
        .await
        .expect("stores the setting");
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ask_shown_tests.rs"]
mod shown_tests;

#[cfg(test)]
#[path = "ask_offer_tests.rs"]
mod offer_tests;

#[cfg(test)]
#[path = "ask_screen_tests.rs"]
mod screen_tests;
