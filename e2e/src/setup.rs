//! A TEST'S CASE, SET UP BY CALLS: every test starts on exactly the shipped team (its first run's
//! own seed in an empty folder) and makes what it needs beyond it the way a person does, through
//! the coding CLI's leg (`mcp`) and its lines (the team blueprint's `mcp` entry): the shipped
//! provider's fields and its key store, key refs, a git agent, a cadencer, the lead's model and
//! lines, the connector's forge, the worker's sandbox; and what the lead makes itself (a tree),
//! by its scripted turns. `setup:` in a test's `test.yaml` names the steps, in
//! order; no record file is written.

use crate::cli::{self, CHECK_INS, EXEC, LEAD};
use crate::ctx::{split_knobs, TeamCtx};
use crate::ssh::{AUTHOR, GIT, GIT_ENV, GIT_REF, GIT_STORE};
use crate::team;
use crate::Result;
use serde_json::{json, Map, Value};

/// The CLI's key store (the stock tree's): the model's and the forge's refs.
pub const KEYS: &str = "cli_credentials";
/// The connector's own key store (the team's), under [`KEYS`].
pub const GITHUB_KEYS: &str = "github_credentials";
/// The ref of the connector's forge key on [`GITHUB_KEYS`].
pub const GITHUB_REF: &str = "github";

/// The create set a test lead holds on `user`: the test cards, a lead's scheduler and, as the
/// shipped lead, the git agent (whose `can` it writes by this line).
/// The test cards a lead may start, beside the shipped ones (the registry's `rules.create`).
const LEAD_KINDS: [&str; 3] = ["remote_worker", "sublead", "remote_sublead"];

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn var(t: &TeamCtx, k: &str) -> String {
    t.vars.get(k).cloned().unwrap_or_default()
}

/// The steps [`run`] knows (`provider_<shape>` is one step per plug shape).
const STEPS: [&str; 15] = [
    "cli_base",
    "cadencer",
    "git_credentials",
    "github_app",
    "github_git",
    "github_personal",
    "team_forge",
    "lead_single",
    "lead_create",
    "lead_create_ssh",
    "lead_create_gpu_ssh",
    "verify_lead",
    "merge_lead",
    "lead_one_two",
    "lead_tree",
];

/// Is `step` (a `{{mark}}` unfilled) one [`run`] knows?
#[must_use]
pub fn is_step(step: &str) -> bool {
    STEPS.contains(&step) || step == "team_bundles" || step.starts_with("provider_")
}

/// Run the steps the test's `key` names (`{{provider_shape}}` filled), in order.
///
/// # Errors
/// An unknown step, or a call the team refused.
pub async fn run(t: &mut TeamCtx, key: &str) -> Result<()> {
    let names = team::fill_text(&t.key(key), &t.vars)?;
    for step in names.split_whitespace() {
        match step {
            "cli_base" => cli_base(t).await?,
            "cadencer" => cadencer(t).await?,
            "git_credentials" => git_credentials(t).await?,
            "github_app" => github_app(t).await?,
            "github_git" => github_git(t).await?,
            "github_personal" => github_personal(t).await?,
            "team_forge" => team_forge(t).await?,
            "lead_single" | "lead_create_ssh" => lead(t, false).await?,
            "lead_create" | "lead_create_gpu_ssh" => lead(t, true).await?,
            "verify_lead" => verify_lead(t).await?,
            "merge_lead" => merge_lead(t).await?,
            "lead_one_two" => {
                lead(t, true).await?;
                by_lead(t, ONE_TWO_ASK, 3, &crate::scenarios::ONE_TWO[1..]).await?;
            }
            "lead_tree" => {
                lead(t, true).await?;
                // the registry gives the sub-lead its lines (its line on itself among them)
                by_lead(t, TREE_ASK, 4, &crate::scenarios::TREE[1..]).await?;
            }
            "team_bundles" => bundles_cadencer(t).await?,
            s if s.starts_with("provider_") => cli::add_provider(t).await?,
            other => return Err(format!("setup: no step `{other}`").into()),
        }
    }
    Ok(())
}

/// Add `refs` to the key store `store` (`update_agent` replaces the whole map).
///
/// # Errors
/// The kernel refused it.
pub async fn add_refs(t: &TeamCtx, store: &str, refs: Map<String, Value>) -> Result<()> {
    let have = t.team().agents().await;
    let mut cur = have
        .get(store)
        .and_then(|a| a["refs"].as_object().cloned())
        .unwrap_or_default();
    cur.extend(refs);
    team::update(t.team(), store, obj(json!({"refs": cur}))).await?;
    Ok(())
}

/// The worker's sandbox in the run's repo (the model's key is on the provider's own store,
/// [`cli::add_provider`]).
async fn cli_base(t: &mut TeamCtx) -> Result<()> {
    let work = t.work.display().to_string();
    team::update(
        t.team(),
        EXEC,
        obj(
            json!({"cwd": format!("{work}/repo"), "inherit_env": ["PATH", "LANG", "TMPDIR"],
            "env": {"HOME": format!("{work}/sandbox"), "GIT_CONFIG_NOSYSTEM": "1",
                    "GIT_TERMINAL_PROMPT": "0", "PYTHONDONTWRITEBYTECODE": "1"}}),
        ),
    )
    .await?;
    Ok(())
}

/// A cadencer beside the lead, with its line on the lead's tree.
async fn cadencer(t: &mut TeamCtx) -> Result<()> {
    team::create(
        t.team(),
        json!({"id": "cadencer", "parent_id": "user", "handler_module": "team_cadencer.tools",
               "can": {LEAD: {"call": ["send", "status"]}}}),
    )
    .await?;
    Ok(())
}

/// The shipped git key store filled (its ref: the forge's host, the token by env), and the git
/// agent here in the lead's tree, its `credentials` naming the store, with no line on it: the
/// lead gives it that line (`update_agent`), from its own written one.
async fn git_credentials(t: &mut TeamCtx) -> Result<()> {
    add_refs(
        t,
        GIT_STORE,
        obj(json!({GIT_REF: {"host": var(t, "forge_host"), "env": {"api_key": GIT_ENV}}})),
    )
    .await?;
    let run = var(t, "run_dir");
    team::create(
        t.team(),
        json!({"id": GIT, "parent_id": LEAD, "handler_module": "team_git.tools",
               "repo_dir": format!("{run}/repo"), "workspace_root": format!("{run}/wt"),
               "remote": "origin", "default_branch": "main",
               "credentials": {"store": GIT_STORE, "ref": GIT_REF},
               "author_name": AUTHOR.0, "author_email": AUTHOR.1}),
    )
    .await?;
    Ok(())
}

/// The connector's App key, on its own store, for the fake forge.
async fn github_app(t: &mut TeamCtx) -> Result<()> {
    add_refs(
        t,
        GITHUB_KEYS,
        obj(json!({GITHUB_REF: {"host": var(t, "forge_host"), "env": {"app_id": "E2E_APP_ID", "private_key": "E2E_APP_PEM"}}})),
    )
    .await
}

/// The git agent on the fake forge's clone, in the lead's tree (the lead reaches it by
/// position; the connector's push reads its record).
async fn github_git(t: &mut TeamCtx) -> Result<()> {
    let work = t.work.display().to_string();
    team::create(
        t.team(),
        json!({"id": "git", "parent_id": LEAD, "handler_module": "team_git.tools",
               "repo_dir": format!("{}/clone", var(t, "run_dir")), "workspace_root": format!("{work}/work/wt"),
               "remote": format!("{}/acme/widgets.git", var(t, "forge_url")), "default_branch": "main",
               "author_name": "Team Bot", "author_email": "team-bot@example.invalid"}),
    )
    .await?;
    Ok(())
}

/// The connector on the fake forge (its repo, its git agent), its key a personal token.
async fn github_personal(t: &mut TeamCtx) -> Result<()> {
    add_refs(
        t,
        GITHUB_KEYS,
        obj(json!({GITHUB_REF: {"host": var(t, "forge_host"), "env": {"token": "E2E_GH_TOKEN"}}})),
    )
    .await?;
    forge_connector(t).await
}

/// The connector pointed at the fake forge: its API, its repo, the git agent it pushes with.
async fn forge_connector(t: &TeamCtx) -> Result<()> {
    team::update(
        t.team(),
        "github",
        obj(json!({"api_url": var(t, "forge_url"), "repos": ["acme/widgets"], "git": "git"})),
    )
    .await?;
    Ok(())
}

/// The fake forge with an App key, the git agent (in the lead's tree), the connector on them.
async fn team_forge(t: &mut TeamCtx) -> Result<()> {
    github_app(t).await?;
    github_git(t).await?;
    forge_connector(t).await?;
    lead_chat(t).await?;
    Ok(())
}

/// The lead on the run's provider and model (the shipped provider: the lead holds its line).
///
/// The CLI's leg writes the lead's `provider_id`, `model` and `max_tokens` only (its shipped
/// line). A gpu plug's other request knobs (`temperature`, `top_p`, ...) are not written here:
/// the shipped lead runs on the lead card's own knobs or the backend's defaults. Those are model
/// runs; nothing runs them now.
async fn lead_chat(t: &TeamCtx) -> Result<()> {
    let mut f = chat_fields(t, &var(t, "model_name"));
    f.retain(|k, _| LEAD_FIELDS.contains(&k.as_str()));
    team::update(t.team(), LEAD, f).await?;
    Ok(())
}

/// A lead that verifies on the forge: it reads pull requests and issues only, through a
/// connector told to read only (no git agent).
async fn verify_lead(t: &mut TeamCtx) -> Result<()> {
    team::update(
        t.team(),
        "github",
        obj(
            json!({"api_url": var(t, "forge_url"), "repos": ["acme/widgets"],
                   "directive": "Read pull requests and issues only."}),
        ),
    )
    .await?;
    lead_chat(t).await?;
    let mut l = Map::new();
    l.insert(
        "github".into(),
        team::call_line(&["pr_status", "issue_view"]),
    );
    team::merge_can(t.team(), LEAD, l).await?;
    Ok(())
}

/// The forge's connector with its git agent, and a lead holding the connector's `merge`.
async fn merge_lead(t: &mut TeamCtx) -> Result<()> {
    forge_connector(t).await?;
    lead_chat(t).await?;
    let mut l = Map::new();
    l.insert("github".into(), team::call_line(&["merge"]));
    team::merge_can(t.team(), LEAD, l).await?;
    Ok(())
}

/// The lead's chat fields the CLI's leg may write (its shipped `update` line on the lead).
const LEAD_FIELDS: [&str; 6] = [
    "provider_id",
    "model",
    "max_tokens",
    "call_form",
    "temperature",
    "top_p",
];

/// The chat fields of the run's plug: its provider, its model, its request knobs and the call
/// form the run names (`CALL_FORM`: a chat's field since fantastic#1149; the scripted plug renders
/// its turns in it).
fn chat_fields(t: &TeamCtx, model: &str) -> Map<String, Value> {
    let (_, knobs) = split_knobs(&t.plug.ai_record());
    let mut f = knobs;
    if let Some(form) = crate::env("CALL_FORM") {
        f.insert("call_form".into(), json!(form));
    }
    f.insert("provider_id".into(), json!(cli::PROVIDER));
    f.insert("model".into(), json!(model));
    f
}

/// The lead on the run's provider and model; `check_ins` its check-ins paragraph (a model test
/// only); the registry's rules for the test cards (who starts them, their lines).
async fn lead(t: &mut TeamCtx, check_ins: bool) -> Result<()> {
    lead_chat(t).await?;
    if check_ins && cli::check_ins_on(t) {
        team::update(
            t.team(),
            LEAD,
            obj(json!({"post_system_prompt": CHECK_INS})),
        )
        .await?;
    }
    let chat = |more: Value| {
        let mut l = json!({"$parent": {"call": ["send"]}, "$provider": {"call": ["complete", "watch", "models"]},
                           "$store": {"call": ["append", "read", "search"]}, "worker_exec": {"call": ["run", "start", "status", "tail", "grep", "output", "write", "resize", "interrupt", "stop"]}});
        for (k, v) in more.as_object().cloned().unwrap_or_default() {
            l[k] = v;
        }
        l
    };
    // a sub-lead holds every line its workers get (the cap): the files and the prompt file too
    // and the kernel's reflect, to find `delete_agent` for the workers it made
    let sub = chat(
        json!({"bundles": {"call": ["create", "reflect"]}, "worker_files": {"call": ["read", "write"]},
                          team::ROOT: {"call": ["reflect"]},
                          "prompt_file": {"call": ["read", "watch"]}}),
    );
    team::merge_rules(
        t.team(),
        &[
            ("lead", &LEAD_KINDS),
            (
                "sublead",
                &["sublead", "worker", "remote_worker", "scheduler.tools"],
            ),
            (
                "remote_sublead",
                &["remote_sublead", "remote_worker", "scheduler.tools"],
            ),
        ],
        &[
            ("sublead", sub.clone()),
            ("remote_sublead", sub),
            ("remote_worker", chat(json!({}))),
        ],
    )
    .await?;
    Ok(())
}

/// The person's ask that has the lead make its two workers (`lead_one_two`).
const ONE_TWO_ASK: &str =
    "Start your two workers through `bundles`, under you: `w1` and `w2` (bundle `worker`), \
each on your own provider and model. Give them no task yet; end with `done`.";

/// The person's ask that has the lead make its sub-lead and that sub-lead's workers (`lead_tree`).
const TREE_ASK: &str = "Start your sub-lead `s1` through `bundles`, under you (bundle `lead`), and its two workers \
`w1` and `w2` under `s1` (bundle `worker`, `parent_id` `s1`), all on your own provider and model. Give them no task yet; \
end with `done`.";

/// How long a real lead may take to make the agents a setup asks for.
const BY_LEAD_S: f64 = 900.0;

/// The lead makes agents itself, as the product's lead does: it holds the lines they need
/// (its provider's among them) and hands them on. `what` is the person's message. A scripted
/// twin plays its script's first `turns` turns; on a real plug the real model decides every
/// call, and the setup waits until each `(id, parent)` of `made` is in the tree.
async fn by_lead(t: &TeamCtx, what: &str, turns: usize, made: &[(&str, &str)]) -> Result<()> {
    if let crate::ctx::Plug::Scripted(_) = &t.plug {
        let upto = t.model().served() + turns;
        return if cli::hand_over(t, what, 60.0, Some(LEAD), Some(upto)).await {
            Ok(())
        } else {
            Err(format!(
                "setup: the lead did not play \"{what}\": served {}",
                t.model().served()
            )
            .into())
        };
    }
    let sent = t
        .team()
        .send(
            LEAD,
            json!({"type": "send", "client_id": "cli", "text": what}),
        )
        .await;
    if sent["status"] != "completed" {
        return Err(format!("setup: the lead was not handed \"{what}\": {sent}").into());
    }
    // NO EVENT for "an agent was made" reaches the harness: the tree is read on a 5 s grain
    let end = crate::now() + BY_LEAD_S;
    loop {
        let tree = cli::tree(t.team()).await;
        if made
            .iter()
            .all(|(i, p)| tree.get(*i).is_some_and(|(_, at)| at == p))
        {
            return Ok(());
        }
        if crate::now() > end || t.real().capped() {
            return Err(format!(
                "setup: the lead did not make {made:?} from \"{what}\": the tree has {:?}",
                tree.keys().collect::<Vec<_>>()
            )
            .into());
        }
        crate::sleep(5.0).await;
    }
}

/// A cadencer beside the lead that reads the registry and the tasks for its digests.
async fn bundles_cadencer(t: &mut TeamCtx) -> Result<()> {
    team::create(
        t.team(),
        json!({"id": "cadencer", "parent_id": "user", "handler_module": "team_cadencer.tools",
               "group_settings": {}, "bundles": "bundles", "task_registry_id": "tasks",
               "can": {LEAD: {"call": ["send", "status"]},
                       "tasks": {"call": ["list"]}, team::ROOT: {"call": ["reflect"]}}}),
    )
    .await?;
    Ok(())
}
