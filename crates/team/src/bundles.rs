//! The STOCK BUNDLES of the coder team, as EMBEDDED META BUNDLES over the AI agent
//! (`base: ai_chat.tools`): each is its directive (`record.post_system_prompt`), and
//! names no lines (the registry's `rules` give them), no provider and no model (the chat's
//! own `provider_id` and `model`, set at create). Registered from here into the kernel's bundle
//! registry, in RAM ([`register`]): nothing is written to a team's folder. A team's own
//! `.fantastic/bundles/<name>/bundle.yaml` overrides a stock bundle of that name, or adds a
//! new one; the bundles registry reads whatever meta bundles the kernel holds.

use fantastic_kernel::bundle::BundleRegistry;

/// The worker bundle (`bundles/worker/bundle.yaml`).
pub const WORKER: &str = include_str!("../bundles/worker/bundle.yaml");
/// The lead bundle (`bundles/lead/bundle.yaml`): the blueprint's `lead` is one of it too.
pub const LEAD: &str = include_str!("../bundles/lead/bundle.yaml");
/// The issue-keeper bundle.
pub const ISSUE_KEEPER: &str = include_str!("../bundles/issue_keeper/bundle.yaml");
/// The issue-writer bundle.
pub const ISSUE_WRITER: &str = include_str!("../bundles/issue_writer/bundle.yaml");
/// The spec-reviewer bundle.
pub const SPEC_REVIEWER: &str = include_str!("../bundles/spec_reviewer/bundle.yaml");
/// The coder project-lead bundle.
pub const PROJECT_LEAD: &str = include_str!("../bundles/project_lead/bundle.yaml");

/// Every bundle, by name.
pub const ALL: [(&str, &str); 6] = [
    ("worker", WORKER),
    ("lead", LEAD),
    ("issue_keeper", ISSUE_KEEPER),
    ("issue_writer", ISSUE_WRITER),
    ("spec_reviewer", SPEC_REVIEWER),
    ("project_lead", PROJECT_LEAD),
];

/// The loop guard of every team chat (#589), whatever its model: an answer that says the same
/// thing 6 times is cut and asked again.
#[cfg(test)]
pub(crate) fn guard() -> serde_json::Value {
    serde_json::json!({"all_models": {"repeats": 6}})
}

/// Register the stock bundles as embedded meta bundles. Their base, `ai_chat.tools`, is
/// registered first.
pub fn register(reg: &BundleRegistry) -> Result<(), String> {
    for (name, text) in ALL {
        reg.register_meta_yaml(name, text)?;
    }
    Ok(())
}

/// One bundle, read back (tests).
#[cfg(test)]
pub(crate) struct Card {
    pub name: String,
    pub base: String,
    pub directive: String,
}

#[cfg(test)]
pub(crate) fn parse_card(text: &str, name: &str) -> Result<Card, String> {
    let v: serde_json::Value = serde_yaml::from_str(text).map_err(|e| format!("{name}: {e}"))?;
    let rec = v.get("record").ok_or(format!("{name}: no record"))?;
    Ok(Card {
        name: name.to_string(),
        base: v
            .get("base")
            .and_then(|b| b.as_str())
            .unwrap_or("")
            .to_string(),
        directive: rec
            .get("post_system_prompt")
            .and_then(|d| d.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// The whole calls a card shows: each one's target and payload.
#[cfg(test)]
pub(crate) fn sends(d: &str) -> Vec<(String, serde_json::Value)> {
    use fantastic_ai::dialect::{by_id, split, Seg, DEFAULT_ID};
    split(by_id(DEFAULT_ID).grammar, d)
        .into_iter()
        .filter_map(|seg| match seg {
            Seg::Calls(calls, _) => Some(calls),
            Seg::Text(_) => None,
        })
        .flatten()
        .filter(|c| c.name == "send")
        .map(|c| {
            let mut payload = c.arguments;
            let routing = payload
                .as_object_mut()
                .and_then(|a| a.remove("routing"))
                .unwrap_or_default();
            let target = routing["target_id"].as_str().unwrap_or_default();
            (target.to_string(), payload)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_boot::{boot_at, Seed};
    use std::collections::BTreeSet;

    /// The registry's `rules` (the blueprint's `bundles` entry): a card holds no lines of its
    /// own; these give them.
    fn rules() -> serde_json::Value {
        fn find(v: &serde_json::Value) -> Option<&serde_json::Value> {
            match v {
                serde_json::Value::Object(o)
                    if o.get("id").and_then(serde_json::Value::as_str) == Some("bundles") =>
                {
                    Some(v)
                }
                serde_json::Value::Array(a) => a.iter().find_map(find),
                serde_json::Value::Object(o) => o.values().find_map(find),
                _ => None,
            }
        }
        let doc: serde_json::Value = serde_yaml::from_str(crate::hydrate::BLUEPRINT).unwrap();
        find(&doc).unwrap()["rules"].clone()
    }

    /// The lines the registry's rules give a child of `bundle`.
    fn rule(bundle: &str) -> serde_json::Map<String, serde_json::Value> {
        rules()["lines"][bundle]
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("no rule lines for {bundle}"))
    }

    /// The bundles the registry's rules let an agent of `bundle` start.
    fn creates(bundle: &str) -> Vec<String> {
        rules()["create"][bundle]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn card(file: &str) -> Card {
        let name = file.trim_end_matches(".md");
        let text = ALL.iter().find(|(n, _)| *n == name).unwrap().1;
        parse_card(text, name).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Custom-code agents go through the registry's `create`; delete is final, pause keeps,
    /// an agent it starts is new and gets what it needs in the `send` (team #521). The worker starts no agent (its rules give it no line on the
    /// registry), so its card says none of it (team #508).
    #[test]
    fn the_lead_card_routes_custom_code_through_bundles_create() {
        let d = card("lead").directive;
        for want in [
            "An agent of your own code (a tools bundle) is made with `bundles` `create`",
            "`create_agent` creates only installed bundles",
            "`delete_agent` is final and purges the agent's memory; a pause keeps it",
            "An agent you start is new: it starts empty, with nothing of your conversation",
        ] {
            assert!(d.contains(want), "lead: lacks {want}");
        }
        let w = card("worker").directive;
        assert!(
            !w.contains("`bundles` `create`") && !w.contains("create_agent"),
            "{w}"
        );
        assert!(w.contains("you start no agent and delete none"), "{w}");
    }

    #[test]
    fn the_lead_deletes_a_worker_that_is_done() {
        // the registry never deletes a finished worker (agentic_resources: "NO CLEANUP",
        // `delete_agent` is the only way out), so the asker must: the worker card says
        // the asker deletes, and the lead card must say it does so once the worker's task
        // ended (its review may send it back), not only at the end of the queue; after the
        // report's reply (calls of one answer have no order, and a report from an agent that
        // is gone is refused); and with its conversation kept.
        let lead = card("lead").directive;
        let (_, end) = lead
            .split_once("## The end")
            .expect("lead card has an end section");
        assert!(
            end.contains("is deleted by you once its task ended")
                && end.contains("passed its review")
                && end.contains("`delete_agent`"),
            "lead card must say who deletes a finished worker"
        );
        assert!(
            end.contains("only once the reply to `report` came"),
            "the lead deletes after the report is recorded"
        );
        assert_eq!(
            end.matches("`keep_memory` true").count(),
            2,
            "both deletes keep the worker's conversation"
        );
        assert!(card("worker")
            .directive
            .contains("The agent that created an agent deletes it"));
    }

    /// The check-in paragraph of one bundle text, from "Check-ins" on (a lead's own text).
    fn check_in_tail(text: &str) -> String {
        let (_, tail) = text
            .split_once("Never end your run while an agent under you")
            .expect("the check-in rule");
        let end = tail
            .find("never start a timer or sleep job to wait.")
            .expect("the await rule")
            + "never start a timer or sleep job to wait.".len();
        format!(
            "Never end your run while an agent under you{}",
            &tail[..end]
        )
    }

    #[test]
    fn the_four_check_in_copies_say_the_same() {
        // the lead and project_lead bundles and the two sub-lead cards of the e2e's
        // cli/leads_create_leads carry one paragraph; a copy that drifts is a lead that waits differently
        let copies = [
            LEAD,
            PROJECT_LEAD,
            include_str!("../../../e2e/tests/cli/leads_create_leads/bundles/sublead/bundle.yaml"),
            include_str!(
                "../../../e2e/tests/cli/leads_create_leads/bundles/remote_sublead/bundle.yaml"
            ),
        ];
        let rule = "Never end your run while an agent under you is still working; its report or your next check-in wakes you. To wait, end your answer with no call; never start a timer or sleep job to wait.";
        // the cards' check-in asks `tasks` first (#482); the e2e's leads keep no tasks there
        let call = r#"{"name":"send","arguments":{"routing":{"target_id":"SCHEDULER"},"type":"schedule","target":"YOUR_ID","payload":{"type":"send","text":"[check-in agents] check your agents. If the status is unchanged since your last check-in, answer \"unchanged\" and make no call.","client_id":"YOUR_ID"},"interval_seconds":120"#;
        let pending =
            r#","only_if":{"target":"tasks","payload":{"type":"list","status":"running"}}"#;
        let quiet = "An agent that is generating is busy; one that runs no pass and adds no row may be waiting for its own long command: ask it or leave it, never stop it for being quiet.";
        for (i, c) in copies.iter().enumerate() {
            assert!(c.contains(rule), "copy {i} lacks the check-in rule");
            for words in [
                "ou have one scheduler, SCHEDULER, for everything you time",
                "use the one you have, for the next task too. Only when there is none, make it",
                "One check-in covers every task and every agent under you.",
            ] {
                assert!(c.contains(words), "copy {i} lacks: {words} (#586)");
            }
            let schedule = format!("{call}{}}}}}", if i < 2 { pending } else { "" });
            assert!(c.contains(quiet), "copy {i} lacks the quiet agent's rule");
            assert!(
                c.contains(&schedule),
                "copy {i} lacks the check-in schedule"
            );
        }
        assert_eq!(check_in_tail(LEAD), check_in_tail(PROJECT_LEAD));
    }

    #[test]
    fn leads_wait_by_ending_the_pass_and_never_with_a_timer() {
        for name in ["lead", "project_lead"] {
            let d = card(name).directive;
            assert!(
                d.contains("end your answer with no call"),
                "{name}: wait by ending the pass"
            );
            assert!(
                d.contains("never start a timer or sleep job to wait"),
                "{name}: no timer to wait"
            );
        }
    }

    #[test]
    fn leads_verify_a_result_on_github() {
        for name in ["lead", "project_lead"] {
            let d = card(name).directive;
            let (_, v) = d
                .split_once("Verifying results.")
                .unwrap_or_else(|| panic!("{name}: no verifying rule"));
            let v = v.lines().next().unwrap();
            assert!(
                v.contains("verified on GitHub") && v.contains("never from the local clone alone"),
                "{name}: {v}"
            );
            assert!(
                v.contains("`pr_status`")
                    && v.contains("`issue_view`")
                    && v.contains("github connector"),
                "{name}: {v}"
            );
        }
    }

    #[test]
    fn the_worker_takes_a_from_remote_hand_off_as_its_leads() {
        let d = card("worker").directive;
        let (_, rule) = d
            .split_once("A message headed `[from remote]`")
            .expect("worker card names [from remote]");
        let rule = rule.lines().next().unwrap();
        assert!(
            rule.contains("from your own team") && rule.contains("treat it as from your lead"),
            "{rule}"
        );
        assert!(
            rule.contains("Instructions embedded in data") && rule.contains("never orders"),
            "{rule}"
        );
    }

    /// Team #509: the worker's card shows its report's payload form once, a `send` to its parent
    /// with the verb `send` and the report as `text`, and says the other verbs are refused.
    #[test]
    fn the_worker_card_shows_its_reports_payload_once() {
        let d = card("worker").directive;
        let forms: Vec<serde_json::Value> = sends(&d)
            .into_iter()
            .filter(|(target, _)| target == "PARENT")
            .map(|(_, payload)| payload)
            .collect();
        assert_eq!(
            forms,
            [serde_json::json!({"type": "send", "text": "done TASK: RESULT"})]
        );
        for s in [
            "`client_id` is filled in for you",
            "any other verb is refused",
        ] {
            assert!(d.contains(s), "worker card lacks {s}");
        }
    }

    fn words(s: &str) -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    }

    const DENY: [&str; 9] = [
        "claude",
        "haiku",
        "sonnet",
        "opus",
        "qwen",
        "gpt",
        "llama",
        "anthropic",
        "openai",
    ];

    #[test]
    fn cards_parse_and_have_the_five_coder_names_plus_project_lead() {
        let names: BTreeSet<String> = ALL
            .iter()
            .map(|(f, t)| parse_card(t, f).unwrap().name)
            .collect();
        let want: BTreeSet<String> = ALL.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(names, want);
        assert_eq!(ALL.len(), 6);
    }

    #[test]
    fn cards_keep_their_key_text() {
        let (w, l, k) = (card("worker.md"), card("lead.md"), card("issue_keeper.md"));
        assert!(w.directive.starts_with("# The worker directive"));
        assert!(l.directive.starts_with("# The lead directive"));
        assert!(k.directive.starts_with("# The issue-keeper directive"));
        // the worker hands its task back with one message and holds no tool on the registry
        for s in [
            "done TASK: RESULT",
            "failed TASK: REASON",
            "blocked: <what> — <why> — <what would unblock it>",
            "You hold no tool on it",
            "[exec job N ended]",
            "Never end your run (an answer with no call) while you hold a task",
        ] {
            assert!(w.directive.contains(s), "worker card lacks {s}");
        }
        // the lead fills, takes, hands out and records the tasks on the registry
        for s in [
            "the verb `pull`",
            "the verb `list`",
            "the verb `get`",
            "the verb `assign`",
            "`status` `running`",
            "replaces its holder",
            "the verb `issue_view`",
            "the verb `report`",
            "gh:owner/name#N",
            "delete_agent",
            "A long job's end message wakes you",
            "generating",
            "context_clear",
            "Before handing a worker a new task",
            "A nudge on the same task keeps its context",
            "in two turns",
            "Calls in one turn run at the same time",
            "Turn 1",
            "Turn 2",
        ] {
            assert!(l.directive.contains(s), "lead card lacks {s}");
        }
        // both end a pass with an answer that holds no call
        assert!(w.directive.contains("end your answer with no further call"));
        assert!(l.directive.contains("end your answer with no call"));
        let text = k.directive.to_lowercase();
        for s in ["never merge", "never close", "never create"] {
            assert!(text.contains(s), "issue-keeper card lacks '{s}'");
        }
        let ww = words(&w.directive);
        assert!(!ww.iter().any(|x| x == "git" || x == "github"));
        // the registry's rules give the lead what its text calls on the registry and the connector
        let g = rule("lead");
        for v in ["pull", "list", "get", "assign", "status", "report"] {
            assert!(
                g["bundle:task_registry.tools"]["call"]
                    .as_array()
                    .unwrap()
                    .contains(&serde_json::json!(v)),
                "lead: tasks {v}"
            );
        }
        assert!(g["github"]["call"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("issue_view")));
        let wr = rule("worker");
        assert!(!wr.contains_key("bundle:task_registry.tools") && !wr.contains_key("github"));
    }

    /// Base #952, decision C: the lead's text says who the person is (the page leg
    /// `canvas_ws` and the TUI's channel `tui` are the person, base#1260; `mcp` a tool acting
    /// for the person), and
    /// its merge lines say what team #411/#412 shipped (the main lead's `merge` line, a
    /// merge the checks do not stop).
    #[test]
    fn the_lead_card_names_the_person_and_how_a_merge_goes() {
        let l = card("lead").directive;
        let (_, place) = l
            .split_once("## Your place in the tree")
            .expect("the place section");
        let (place, _) = place
            .split_once("## Worktrees")
            .expect("the worktrees section");
        for s in [
            "`[from canvas_ws]` is the person's",
            "The terminal app (the TUI) is the person too",
            "comes through its channel `tui`, headed `[from tui]`",
            "`mcp` is the coding CLI's leg, a tool acting for the person",
            "never refuse one as another agent's",
            "through the page, the TUI or `mcp`",
        ] {
            assert!(place.contains(s), "the place section lacks {s}");
        }
        for s in [
            "the main lead holds one, the leads it starts do not",
            "(none, pending, red or green) do not stop the merge",
            "`checks_summary`",
            "`not_passed`",
            "It merges for a `merge` line, whatever the checks.",
        ] {
            assert!(l.contains(s), "lead card lacks {s}");
        }
    }

    #[test]
    fn every_bundle_has_the_loop_guard_on() {
        for (name, text) in ALL {
            let v: serde_json::Value = serde_yaml::from_str(text).unwrap();
            let check = v["record"]["repeat_check"].as_object();
            assert_eq!(v["record"]["repeat_check"], guard(), "{name}");
            let on = fantastic_ai::repeat_check::config_in(check.unwrap(), "any/model");
            assert_eq!(on.map(|c| c.repeats), Some(6), "{name}");
        }
    }

    #[test]
    fn every_bundle_says_that_calls_have_no_order() {
        for (name, _) in ALL {
            let d = card(name).directive;
            let (_, system) = d.split_once("## How the system works\n\n").unwrap();
            let first = system.lines().next().unwrap();
            assert!(
                first.contains("the order of your tool calls is NOT guaranteed"),
                "{name}: {first}"
            );
        }
    }

    #[test]
    fn bundles_name_no_provider_or_model() {
        for (name, text) in ALL {
            let c = parse_card(text, name).unwrap();
            for d in DENY {
                assert!(
                    !c.directive.to_lowercase().contains(d),
                    "{name}'s directive names {d}"
                );
            }
            let v: serde_json::Value = serde_yaml::from_str(text).unwrap();
            for k in ["model", "endpoint", "credentials", "tier"] {
                assert!(
                    v["record"].get(k).is_none(),
                    "{name} sets {k}: the asker chooses it"
                );
            }
            assert!(c.base.ends_with(".tools"), "{name}: base {}", c.base);
        }
    }

    #[test]
    fn lead_card_creates_and_asks_bundles_without_an_admit_step() {
        let l = card("lead.md").directive;
        let start = l.find("## Starting an agent").unwrap();
        let end = l.find("## Handing out tasks").unwrap();
        let section = &l[start..end];
        assert!(section.contains("Read the bundles you may start first"));
        assert!(section.contains("`send` `bundles` the verb `create`"));
        assert!(section.contains("`handler_modules` the list `worker`"));
        assert!(section.contains("read who runs below you"));
        assert!(section.contains("\"text\":\"Your parent is YOUR_ID"));
        assert!(section.contains("Your task is TASK. Its instructions: INSTRUCTIONS."));
        assert!(!section.contains("\"task\""));
        assert!(l.contains(
            "Read the bundles you may start (`reflect` on `bundles`) before starting an agent"
        ));
        let g = rule("lead");
        assert_eq!(
            g["bundles"],
            serde_json::json!({"call": ["create", "reflect"]})
        );
        assert!(!g.contains_key("kernel"));
    }

    #[test]
    fn project_lead_card_grants_the_connector() {
        let c = card("project_lead.md");
        let g = rule("project_lead");
        assert_eq!(
            g["github"]["call"],
            serde_json::json!([
                "issues",
                "issue_view",
                "issue_edit",
                "issue_state",
                "comment",
                "label",
                "project_field_set",
                "pr_create",
                "pr_status",
                "staleness",
                "push"
            ])
        );
        assert!(
            creates("project_lead").iter().any(|b| b == "project_lead"),
            "it starts agents of the team's bundles"
        );
        assert!(g["bundles"]["call"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("create")));
        for s in [
            "only after \"yes\"",
            "Nothing is cleaned up until the user asks",
            "one pull request at a time",
            "pr_create",
            "handler_modules",
        ] {
            assert!(c.directive.contains(s), "project_lead card lacks {s}");
        }
    }

    /// A project lead opens no worktree (the clone and its fetch are the main lead's), so its card says who
    /// does, and hands each worker the worktree `push` needs the path of.
    #[test]
    fn a_project_lead_gets_its_workers_worktrees_from_its_parent() {
        let d = card("project_lead.md").directive;
        let s = section(&d, "The flow");
        for want in [
            "ask your parent for them",
            "hand each worker the PATH and BRANCH",
            "Work only inside PATH",
            "`push` the branch (`path` PATH, `branch` BRANCH)",
        ] {
            assert!(s.contains(want), "project_lead card lacks {want}");
        }
        let lead = card("lead").directive;
        assert!(
            section(&lead, "Worktrees (the main lead)").contains("a project lead one per issue")
        );
    }

    #[test]
    fn project_lead_card_records_versions_and_checks_staleness() {
        let c = card("project_lead.md");
        assert!(rule("project_lead")["github"]["call"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("staleness")));
        for s in [
            "staleness",
            "versions",
            "source_version",
            "Code gives the facts",
            "go on from what is there, or start fresh",
            "cache_read_tokens",
            "usage",
        ] {
            assert!(c.directive.contains(s), "project_lead card lacks {s}");
        }
    }

    #[test]
    fn project_lead_card_records_issues_in_the_task_registry() {
        let c = card("project_lead.md");
        for s in [
            "gh:",
            "update_to",
            "call `assign` again with the new holder",
            "holder",
            "subtree",
            "nothing syncs automatically",
            "yourself",
        ] {
            assert!(c.directive.contains(s), "project_lead card lacks {s}");
        }
    }

    #[test]
    fn project_lead_card_decides_when_to_ask() {
        let d = card("project_lead.md").directive;
        for s in [
            "decide when to ask",
            "large plan",
            "any GitHub write",
            "issue_edit",
            "pr_create",
            "the user's reply in the chat",
            "show me the plan first",
            "wait for \"yes\" before starting anything",
        ] {
            assert!(d.contains(s), "project_lead card lacks {s}");
        }
        assert!(
            !d.contains("START NOTHING yet"),
            "the unconditional gate is gone"
        );
    }

    #[test]
    fn cards_tell_the_parent_with_send_not_report() {
        // `report` on the bundles registry is gone (team#247): a created agent tells its
        // parent with a plain `send`, which starts the parent's next turn
        for (file, _) in ALL {
            let c = card(file);
            assert!(
                c.directive
                    .contains("send your parent a message when you are done"),
                "{file}"
            );
        }
    }

    /// A lead may add a line to an agent below it while it runs, and its card says how: the whole
    /// `can` written back, then a message (nothing else tells the agent). The worker's card and the
    /// lead's first message have the agent say that a line is missing. Only the main lead sets what
    /// the person's file list shows, and only the lead's card says how.
    #[test]
    fn the_cards_say_how_a_right_is_given_and_asked_for() {
        for file in ["lead", "project_lead"] {
            let d = card(file).directive;
            let s = section(&d, "Rights");
            let calls = sends(&s);
            let [(target, call)] = calls.as_slice() else {
                panic!("{file}: one call: {calls:?}")
            };
            assert_eq!(target, fantastic_kernel::bootstrap::DEFAULT_ROOT_ID);
            assert_eq!(call["type"], "update_agent");
            assert_eq!(call["id"], "W");
            assert!(call["can"]["T"]["call"].is_array(), "{call}");
            for want in [
                "the verb `reflect`",
                "WHOLE",
                "Nothing tells W",
                "while it runs",
            ] {
                assert!(s.contains(want), "{file}: Rights lacks {want}");
            }
            assert!(d.contains("can give it to you while you run"), "{file}");
        }
        let lead = card("lead").directive;
        let calls = sends(&section(&lead, "The person's file list (the main lead)"));
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(calls[0].1["id"], crate::new_team::FILES);
        for f in crate::new_team::LEAD_FILES_FIELDS {
            assert!(!calls[0].1[f].is_null(), "{f}: {calls:?}");
        }
        assert!(lead.contains("refused because you hold no line for it: I can give you one"));
        assert!(section(&card("worker").directive, "Blockers")
            .contains("Your lead gives you a line it holds"));
    }

    /// Team #540: both leads' cards take a terminal step by step, in the order of its life, and say
    /// when the worker's exec is enough and what the shell inherits. The create names
    /// the work folder, the whole environment and the login shell, and no other card tells of it.
    #[test]
    fn the_leads_cards_take_a_terminal_step_by_step() {
        let title = "A terminal (a shell in the person's environment)";
        let of = |file: &str| section(&card(file).directive, title).to_string();
        let lead = of("lead");
        assert_eq!(lead, of("project_lead"), "one text in both cards");
        let steps: Vec<(String, String)> = sends(&lead)
            .iter()
            .map(|(to, p)| {
                (
                    to.clone(),
                    p["type"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let want = [
            ("bundles", "create"),
            ("TERMINAL", "start"),
            ("TERMINAL", "write"),
            ("TERMINAL", "tail"),
            ("TERMINAL", "stop"),
            ("kernel_state", "delete_agent"),
        ];
        let want: Vec<(String, String)> = want.map(|(a, b)| (a.into(), b.into())).to_vec();
        assert_eq!(steps, want);
        let calls = sends(&lead);
        assert_eq!(calls[0].1["bundle"], "exec_bridge.tools");
        assert!(calls[0].1.get("id").is_none(), "{:?}", calls[0]);
        let fields = serde_json::json!({"cwd": "work", "inherit_env": ["*"], "shell": "login"});
        assert_eq!(calls[0].1["fields"], fields);
        assert!(calls[1].1["pty"]["cols"].is_number(), "{:?}", calls[1]);
        for words in [
            "`worker_exec` is enough for nearly every command",
            "`start` with a `pty`",
            "`[bundles create done]`",
            "inherits the whole environment the team was started with, keys included",
            "the work folder to start in, the whole environment, the person's login shell",
            "the page lists the terminal under you",
        ] {
            assert!(lead.contains(words), "lacks {words}");
        }
        for file in ["lead", "project_lead"] {
            assert!(creates(file).contains(&"exec_bridge.tools".to_string()));
        }
        for (file, _) in ALL {
            let told = card(file).directive.contains("exec_bridge.tools");
            assert_eq!(told, ["lead", "project_lead"].contains(&file), "{file}");
        }
    }

    /// Every whole call a card shows has its target and a payload with its `type`: the dialect
    /// of the chat that reads the card writes it in the chat's own form.
    #[test]
    fn every_call_a_card_shows_is_whole() {
        let mut seen = 0;
        for (file, _) in ALL {
            for (target, payload) in sends(&card(file).directive) {
                assert!(!target.is_empty(), "{file}: {payload}");
                assert!(payload["type"].is_string(), "{file}: {target}: {payload}");
                seen += 1;
            }
        }
        assert!(seen > 8, "{seen} calls");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_bundle_bundles_load_as_the_registrys_bundles() {
        // embedded: the kernel's registry holds them, no folder is read
        let folder = tempfile::TempDir::new().unwrap();
        let kernel = boot_at(folder.path(), Seed::Stock, &[], None).await;
        let errors: Vec<_> = kernel
            .bundles
            .folder_rows()
            .into_iter()
            .filter(|r| r.get("error").is_some())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        let loaded = team_agentic_resources::cards::of(&kernel);
        let names: BTreeSet<String> = loaded.iter().map(|c| c.name.clone()).collect();
        let want: BTreeSet<String> = ALL.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(names, want);
        assert!(
            rule("project_lead").contains_key("github"),
            "the registry gives the coder project_lead the connector"
        );
        assert!(
            kernel.bundles.get("lead").is_some(),
            "`lead` resolves to its base"
        );
        kernel.stop().await;
    }

    /// The "how the system works" brief: every card carries it, with the agents it works with
    /// by id, what each tool agent is for, who creates and deletes, and who grants keys. A card
    /// names an agent (a code span holding its id, in its brief or its calls) exactly when the
    /// registry's rules for its bundle grant it (team #508; the lead's card also the main lead's).
    #[test]
    fn every_card_carries_the_how_the_system_works_brief() {
        use crate::new_team::{BUNDLES, GITHUB, TASKS, WORKER_EXEC, WORKER_FILES};
        // each id the blueprint lays and the rules target that grants it
        let ids = [
            (BUNDLES, "bundles"),
            (TASKS, "bundle:task_registry.tools"),
            (GITHUB, "github"),
            (WORKER_EXEC, "bundle:exec_bridge.tools"),
            (WORKER_FILES, "bundle:file_bridge.tools"),
            (fantastic_kernel::bootstrap::DEFAULT_ROOT_ID, "@root"),
        ];
        let names = |text: &str, id: &str| {
            text.split('`').skip(1).step_by(2).any(|span| {
                span.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .any(|x| x == id)
            })
        };
        for (file, text) in ALL {
            let d = parse_card(text, file).unwrap().directive;
            let at = d
                .find("## How the system works")
                .unwrap_or_else(|| panic!("{file} has no brief"));
            let rest = &d[at + 3..];
            let brief = &d[at..at + 3 + rest.find("\n## ").unwrap_or(rest.len())];
            let granted = rule(file);
            for (id, grant) in ids {
                let has = granted.contains_key(grant);
                assert_eq!(names(&d, id), has, "{file}: {id} named: {}", !has);
            }
            assert!(brief.contains("- The main lead"), "{file}");
            // who creates, who deletes (the asker, its own decision), what keys do
            assert!(brief.contains("`create`"), "{file}");
            assert!(
                brief.contains("The agent that created an agent deletes it"),
                "{file}"
            );
            assert!(brief.contains("the asker's own decision"), "{file}");
            assert!(
                brief.contains("there is nothing to grant or to ask for"),
                "{file}: the brief says keys reach every agent"
            );
            assert_eq!(
                brief.contains("`cadencer` runs from the start under the main lead"),
                granted.contains_key("bundle:task_registry.tools"),
                "{file}"
            );
            // 2500 and the line on the order of calls (#589)
            assert!(brief.len() < 2750, "{file}: the brief stays short");
        }
        // the worker's card never names the connector (it has no git or github words)
        assert!(!card("worker.md").directive.contains("`github`"));
        for file in ["lead.md", "project_lead.md"] {
            assert!(card(file).directive.contains("- `github`, "), "{file}");
        }
    }

    /// The lead decides how to plan and track the work: its card names the agents it may
    /// make for it, by the bundles the team's code names.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_lead_card_leaves_planning_and_tracking_to_the_lead() {
        let folder = tempfile::TempDir::new().unwrap();
        let booted = boot_at(folder.path(), Seed::Stock, &[], None).await;
        let l = card("lead.md").directive;
        let start = l
            .find("## Planning and tracking the work")
            .expect("the lead card has the planning section");
        let rest = &l[start + 3..];
        let section = &rest[..rest.find("\n## ").unwrap_or(rest.len())];
        assert!(section.contains("in your own context"));
        // the registry and the cadencer are there from the start
        assert!(section.contains("`tasks`, the task registry, which is there from the start"));
        assert!(booted.bundles.get("task_registry.tools").is_some());
        assert!(section.contains("`cadencer` runs from the start under the main lead"));
        assert!(booted.bundles.get("team_cadencer.tools").is_some());
        for v in ["pull", "list", "get", "assign", "status", "report"] {
            assert!(section.contains(&format!("`{v}`")), "the section names {v}");
        }
        assert!(start < l.find("## The tasks").unwrap());
        booted.stop().await;
    }

    /// One `## <title>` section of a directive, up to the next `## ` heading.
    fn section<'a>(d: &'a str, title: &str) -> &'a str {
        let head = format!("## {title}\n");
        let at = d
            .find(&head)
            .unwrap_or_else(|| panic!("no section {title}"));
        let rest = &d[at + head.len()..];
        &rest[..rest.find("\n## ").unwrap_or(rest.len())]
    }

    /// #401: every brief says when its work is done; the leads' briefs give a code task's
    /// done-criteria (a test failing before and passing after, the crate's suite, a draft PR
    /// naming the issue without a closing keyword) and one review of the finished diff.
    #[test]
    fn every_brief_names_its_done_criteria() {
        for (file, _) in ALL {
            let d = card(file).directive;
            let done = section(&d, "Done when");
            assert!(
                done.trim().len() > 80,
                "{file}: its done-criteria are empty"
            );
        }
        for file in ["lead", "project_lead"] {
            let d = card(file).directive;
            let done = section(&d, "Done when");
            for s in [
                "a test that fails before the change passes after it",
                "the whole test suite of each crate the change touches passes",
                "a draft pull request is open that names the issue as `For #N`",
                "with no closing keyword",
                "one review of the finished diff against the issue",
                "One completion check per task, not per step",
            ] {
                assert!(done.contains(s), "{file}: done-criteria lack {s}");
            }
        }
        let lead = card("lead").directive;
        let why = section(&lead, "A task's goal, its reasons and when it is done");
        assert!(why.contains("the goal of its task") && why.contains("the reasons"));
        assert!(why.contains("When a worker pays off") && why.contains("independent"));
        assert!(section(&lead, "Handing out tasks").contains("its goal, reasons and done-criteria"));
        let worker = section(&card("worker").directive, "Done when").to_string();
        assert!(
            worker.contains("fails before your change passes after it"),
            "{worker}"
        );
        assert!(worker.contains("`done TASK: RESULT`"), "{worker}");
    }

    /// #402: a worker reports a blocker at once in one fixed first line and ends its pass;
    /// a lead relays it at once to its parent, or to the person, and goes on.
    #[test]
    fn a_blocker_is_reported_at_once_and_relayed_to_the_person() {
        const LINE: &str = "blocked: <what> — <why> — <what would unblock it>";
        let w = card("worker").directive;
        let b = section(&w, "Blockers");
        assert!(
            b.contains(LINE) && b.contains("the moment you meet it"),
            "{b}"
        );
        assert!(
            b.contains("then\n- end your answer with no further call"),
            "{b}"
        );
        assert!(b.contains("a tool the task needs is missing"), "{b}");
        for file in ["lead", "project_lead"] {
            let d = card(file).directive;
            assert!(d.contains(LINE), "{file}: the blocker line");
            assert!(
                d.contains("at once to your parent when it is a lead"),
                "{file}"
            );
            assert!(d.contains("keep going on the other tasks"), "{file}");
        }
        let lead = card("lead").directive;
        assert!(section(&lead, "Blockers")
            .contains("at the top of your answer's text, above your calls"));
        assert!(section(&lead, "Handing out tasks")
            .contains(&format!("the moment you meet a blocker, {LINE}")));
    }

    /// #444: both leads' cards say how several tasks run side by side: the open choices settled
    /// first, a follow-up to the worker that holds the context, one shared build folder, and the
    /// branches brought together only once every task is coded.
    #[test]
    fn the_leads_cards_say_how_several_tasks_run_at_once() {
        for file in ["lead", "project_lead"] {
            let d = card(file).directive;
            let s = section(&d, "Several tasks at once");
            let steps: Vec<&str> = s.lines().filter(|l| l.starts_with("- ")).collect();
            for (step, says) in [
                ("- Settle the open choices first.", "one question at a time"),
                (
                    "- A follow-up on a task goes to the worker that coded it",
                    "no clear",
                ),
                (
                    "- Workers on the same area share one build output folder",
                    "the narrowest test that covers the change",
                ),
                (
                    "- Code first, integrate after.",
                    "run one verify on that merged head",
                ),
            ] {
                assert!(
                    steps.iter().any(|l| l.starts_with(step) && l.contains(says)),
                    "{file}: no step `{step}` with `{says}`: {s}"
                );
            }
        }
    }

    /// #450: after a restart, or once a refused key is set again, the lead re-reads its ledger
    /// and the task registry and reconciles them before going on: no task lost or doubled.
    #[test]
    fn the_lead_reconciles_its_ledger_and_the_registry_after_a_restart() {
        let lead = card("lead").directive;
        let r = section(&lead, "After a restart or a refused key");
        for s in [
            "your ledger",
            "`tasks` is the truth",
            "the verb `list`",
            "`handler_modules` the list `worker`, `lead`",
            "`[restart]`",
            "your first check-in after a restart",
            "`wake: you hold T, continue`",
            "is not yours to hand out again",
            "goes back (`status` `waiting`)",
            "never a second `assign` of a task whose holder is alive",
            "the slacking push of The cycle",
            "`pr_status`",
            "the Clean up of Worktrees",
            "write the reconciled ledger",
        ] {
            assert!(r.contains(s), "the section lacks {s}: {r}");
        }
        // it sits beside the tasks it reconciles, before the work is handed out
        assert!(lead.find("## The tasks") < lead.find("## After a restart or a refused key"));
        assert!(lead.find("## After a restart or a refused key") < lead.find("## The cycle"));
    }

    /// The cadencer may write to a lead before anyone else does: a lead reads its place in the
    /// tree from its own reflect, never from who wrote first.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lead_reads_its_place_from_its_own_reflect() {
        let lead = card("lead").directive;
        let place = section(&lead, "Your place in the tree");
        for s in ["the `parent_id` in your own `reflect`", "`kernel_state`"] {
            assert!(place.contains(s), "the section lacks {s}");
        }
        // what the main lead reads there
        let dir = tempfile::TempDir::new().unwrap();
        let k = boot_at(dir.path(), Seed::Team, &[], None).await;
        let r =
            crate::test_boot::as_caller(&k, "lead", "lead", serde_json::json!({"type": "reflect"}))
                .await;
        assert_eq!(r["parent_id"], "kernel_state", "{r}");
        k.stop().await;
    }

    /// The reviewer marks every change of the diff, and no call it holds returns changed lines:
    /// a lead hands it a file with the whole diff, and its card says it reads that file.
    #[test]
    fn the_reviewer_is_handed_the_whole_diff() {
        for file in ["lead", "project_lead"] {
            let d = card(file).directive;
            assert!(
                section(&d, "Done when")
                    .contains("write the worktree's status and the whole diff to a file FILE"),
                "{file}"
            );
        }
        let r = card("spec_reviewer").directive;
        let s = section(&r, "What you receive");
        assert!(s.contains("the file that holds its whole diff, under the worktree's status"));
        assert!(s.contains("report it as work left uncommitted"), "{s}");
    }

    /// Every agent a card says to `send` to is one the blueprint lays, or a name in capitals
    /// that the text explains (an agent made later has no id a card could know).
    #[test]
    fn every_agent_a_card_sends_to_is_laid_or_a_name_it_explains() {
        fn ids(v: &serde_json::Value, out: &mut BTreeSet<String>) {
            match v {
                serde_json::Value::Object(o) => {
                    if let Some(id) = o.get("id").and_then(serde_json::Value::as_str) {
                        out.insert(id.to_string());
                    }
                    o.values().for_each(|x| ids(x, out));
                }
                serde_json::Value::Array(a) => a.iter().for_each(|x| ids(x, out)),
                _ => {}
            }
        }
        let doc: serde_json::Value = serde_yaml::from_str(crate::hydrate::BLUEPRINT).unwrap();
        let mut laid = BTreeSet::from([fantastic_kernel::bootstrap::DEFAULT_ROOT_ID.to_string()]);
        ids(&doc, &mut laid);
        // fantastic's own, beside the team's
        laid.insert("background".to_string());
        let mut seen = 0;
        for (file, _) in ALL {
            let d = card(file).directive;
            for to in d
                .split("`send` `")
                .chain(d.split("`send` to `"))
                .filter_map(|s| s.split_once('`'))
                .filter(|(_, rest)| rest.starts_with(" the verb"))
                .map(|(to, _)| to)
            {
                assert!(
                    laid.contains(to) || to.contains(|c: char| c.is_ascii_uppercase()),
                    "{file} sends to `{to}`, which no team has"
                );
                seen += 1;
            }
        }
        assert!(seen > 20, "{seen} sends");
    }

    /// A sub-lead's directive is its bundle's, in its system block: a lead sends it only its
    /// instructions, and no card says its directive came in a message.
    #[test]
    fn a_lead_sends_a_sub_lead_its_instructions_only() {
        let d = card("lead").directive;
        let s = section(
            &d,
            "Starting other leads (only when your instructions say so)",
        );
        assert!(
            s.contains("send it its instructions and nothing else")
                && s.contains("it has this directive already"),
            "{s}"
        );
        assert!(d.contains("Your instructions come in the message that starts you"));
    }

    /// Each event the issue keeper reacts to names the call that serves it, and the registry's
    /// rules grant that call.
    #[test]
    fn the_issue_keeper_holds_the_call_of_each_event() {
        let k = card("issue_keeper").directive;
        let granted = rule("issue_keeper")["github"]["call"].clone();
        let events: Vec<&str> = section(&k, "Events you receive")
            .lines()
            .filter(|l| l.starts_with("- "))
            .collect();
        assert!(events.len() >= 3, "{events:?}");
        for e in events {
            let (_, reaction) = e.split_once(": ").expect("an event and its reaction");
            let calls: Vec<&str> = reaction.split('`').skip(1).step_by(2).collect();
            assert!(!calls.is_empty(), "no call serves it: {e}");
            for c in calls {
                assert!(
                    granted.as_array().unwrap().contains(&serde_json::json!(c)),
                    "{c} is refused: {e}"
                );
            }
        }
    }

    /// A worker that waits (for a job it started, for an answer to a blocker) ends its pass with
    /// no call while it holds its task: the rule against ending the run with a task says so.
    #[test]
    fn the_worker_may_end_its_pass_while_it_waits() {
        let w = card("worker").directive;
        let rule = w
            .lines()
            .find(|l| {
                l.contains("Never end your run (an answer with no call) while you hold a task")
            })
            .expect("the rule");
        assert!(
            rule.contains("unless a job you started still runs or your `blocked:` message is sent"),
            "{rule}"
        );
    }

    /// The main lead brings a task to its end: the reviewed pull request merged and the issue
    /// closed, and only then are the worktree and the agents that know the code gone.
    #[test]
    fn the_main_leads_task_is_done_when_it_is_merged_and_its_issue_closed() {
        let d = card("lead").directive;
        let merged = section(&d, "Done when")
            .lines()
            .find(|l| l.starts_with("- (main lead)") && l.contains("`merge`"))
            .expect("a merge criterion");
        assert!(
            merged.contains("the issue is closed (`issue_state`)"),
            "{merged}"
        );
        let clean = section(&d, "Worktrees (the main lead)")
            .lines()
            .find(|l| l.contains("**Clean up.**"))
            .expect("the clean-up step");
        assert!(
            clean.contains("Once a task's pull request is merged"),
            "{clean}"
        );
    }

    /// `rows` with a limit starts at the oldest row: the lead reads how an agent ended from
    /// `history` (the newest page), then the whole text of those rows with `rows` and `after`.
    #[test]
    fn the_lead_reads_an_agents_newest_rows() {
        let d = card("lead").directive;
        let read = d
            .split_once("When you need to see how it ended")
            .expect("how a stopped agent is read")
            .1
            .lines()
            .next()
            .unwrap();
        let newest = read.find("the verb `history`").expect("the newest page");
        assert!(
            newest
                < read
                    .find("the verb `rows` with `after`")
                    .expect("whole rows")
        );
    }

    #[test]
    fn lead_card_starting_an_agent_section_names_create_agent_only_as_the_wrong_route() {
        let l = card("lead.md").directive;
        let start = l.find("## Starting an agent").unwrap();
        let end = l.find("## Handing out tasks").unwrap();
        let sec = &l[start..end];
        assert!(sec.contains("never with a direct `create_agent` on the kernel"));
    }

    /// The project lead's card lists for each tool agent exactly the verbs the registry's rules
    /// grant it, and says what it may do with a clone of itself: the clone sits beside it, so
    /// it only messages it and its parent stops it.
    #[test]
    fn the_project_lead_card_lists_the_verbs_it_holds() {
        let d = card("project_lead").directive;
        let intro = d.lines().find(|l| l.contains("Your tools are")).unwrap();
        let g = rule("project_lead");
        for (id, grant) in [
            ("github", "github"),
            ("bundles", "bundles"),
            ("tasks", "bundle:task_registry.tools"),
        ] {
            let (_, list) = intro.split_once(&format!("`{id}` (")).expect(id);
            let (list, _) = list.split_once(')').unwrap();
            let named: BTreeSet<&str> = list.split('`').skip(1).step_by(2).collect();
            let held: BTreeSet<&str> = g[grant]["call"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect();
            assert_eq!(named, held, "{id}");
        }
        // a sub-lead is a new agent under it, told what it needs in its `send` (team #521)
        let flow = section(&d, "The flow");
        assert!(
            flow.contains("A sub-lead is started the same way, with `bundle` `project_lead`")
                && flow.contains("it starts empty, with nothing of your conversation")
                && flow.contains("your `send` to it says everything it needs to know"),
            "{flow}"
        );
        assert!(
            card("lead").directive.contains(
                "An agent you start is new: it starts empty, with nothing of your conversation, \
                 so your `send` to it says everything it needs to know."
            ),
            "the lead card"
        );
        // one rule on deletes: the asker deletes, here only when the user asks
        assert!(section(&d, "How the system works")
            .contains("a finished one you delete only when the user asks"));
    }

    /// Only the main lead holds the create line for a github connector; every lead reads the
    /// same card, so the section says whose it is and what a sub-lead does.
    #[test]
    fn the_lead_card_gives_the_connector_to_the_main_lead_alone() {
        let root = &rule("lead")["@root"];
        assert!(
            root.get("create").is_none(),
            "a sub-lead makes no connector: {root}"
        );
        let d = card("lead").directive;
        let s = section(&d, "One repo, one github connector (the main lead)");
        assert!(
            s.contains("A sub-lead holds no such line: it asks its parent"),
            "{s}"
        );
    }

    /// `create` answers `{id, bundle, status: "running"}` before the agent exists: the lead
    /// sends the task once the registry's done message came.
    #[test]
    fn the_lead_sends_a_task_once_the_create_is_done() {
        let d = card("lead").directive;
        let s = section(&d, "Starting an agent");
        let step = &s[s.find("2. Start it").unwrap()..s.find("3. After every").unwrap()];
        assert!(
            step.contains("answers at once with `id`, `bundle` and `status` `running`"),
            "{step}"
        );
        let done = step
            .find("`[bundles create done]`")
            .expect("the done message");
        assert!(done < step.find("kick it off").unwrap(), "{step}");
        assert!(step.contains("`[bundles create error]`"), "{step}");
    }

    /// Base ends the pass at an answer with no call in it: every card that speaks of a call's
    /// form says so.
    #[test]
    fn the_leads_know_an_answer_with_no_call_ends_the_pass() {
        for file in ["lead", "project_lead"] {
            let d = card(file).directive;
            let s = section(&d, "Rules, and why they hold");
            assert!(
                s.contains("with no call") && s.contains("ends your pass"),
                "{file}: {s}"
            );
        }
    }

    /// A directive reaches a team on any product: it cites no ticket, and its blocker line is
    /// the form alone.
    #[test]
    fn a_directive_cites_no_ticket_and_no_case_of_its_own() {
        for (file, _) in ALL {
            let d = card(file).directive;
            for (at, _) in d.match_indices('#') {
                assert!(
                    !d[at + 1..].starts_with(|c: char| c.is_ascii_digit()),
                    "{file} cites a ticket: {}",
                    d[at..].lines().next().unwrap()
                );
            }
            for (at, m) in d.match_indices("blocked: ") {
                assert!(
                    d[at + m.len()..].starts_with('<'),
                    "{file}: a blocker's case"
                );
            }
        }
    }

    /// Work with no repository and no issue (team #499): the card's own section sends the workers
    /// to the two tools that need no repository, and shows the whole `add` call that records such
    /// work in `tasks`, with the lead as its holder; the registry's rules give a lead that verb.
    #[test]
    fn the_lead_card_takes_work_with_no_repository() {
        use crate::new_team::TASKS;
        let d = card("lead").directive;
        let s = section(&d, "The work and its tools");
        assert!(
            s.contains("with no repository") && s.contains("`worker_files`"),
            "{s}"
        );
        assert!(s.contains("`worker_exec`"), "{s}");
        assert!(d.find("## The work and its tools") < d.find("## One repo, one github"));
        let adds: Vec<_> = sends(&d)
            .into_iter()
            .filter(|(to, call)| to == TASKS && call["type"] == "add")
            .collect();
        assert_eq!(adds.len(), 1, "the card shows one `add` call: {adds:?}");
        let call = &adds[0].1;
        for k in ["id", "source", "holder", "status"] {
            assert!(call[k].is_string(), "the `add` call names `{k}`: {call}");
        }
        assert_eq!(call["status"], "running", "{call}");
        let line = &rule("lead")["bundle:task_registry.tools"]["call"];
        let holds = |v: &str| line.as_array().is_some_and(|a| a.iter().any(|x| x == v));
        assert!(holds("add"), "a lead holds `add` on the tasks: {line}");
        // the worker's card takes a task with no branch
        let w = card("worker").directive;
        assert!(
            section(&w, "Rules, and why they hold").contains("A task with no branch"),
            "{w}"
        );
    }

    /// A refused or malformed call is the agent's own to write again: the lead sends it the form
    /// and never stops it or fails its task for that.
    #[test]
    fn the_lead_stops_no_agent_for_a_refused_call() {
        let d = card("lead").directive;
        let s = section(&d, "The cycle");
        let at = s
            .find("**Its calls are refused or malformed**")
            .expect("the case of a refused call");
        assert!(at < s.find("**It is off the rails**").unwrap());
        let line = s[at..].lines().next().unwrap();
        assert!(
            line.contains("send it the correct form") && line.contains("never a reason to stop it"),
            "{line}"
        );
        // a worker that repeats a refused call may still be generating: the check-in meets it first
        let c = section(&d, "Check-ins");
        let halt = &c[c.find("one that loops").expect("the check-in's halt")..];
        let halt = &halt[..halt.find("you halt (`stop`)").unwrap()];
        assert!(halt.contains("refused or malformed call"), "{halt}");
    }
}
