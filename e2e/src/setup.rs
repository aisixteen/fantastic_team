//! A TEST'S CASE, SET UP BY CALLS: every test starts on exactly the shipped team (its first run's
//! own seed in an empty folder) and makes what it needs beyond it the way a person does, through
//! the coding CLI's leg (`mcp`) and its lines (the team blueprint's `mcp` entry): the provider
//! and its store, key refs, a git agent, a cadencer, the lead's provider and lines, the
//! connector's forge, the worker's sandbox. `setup:` in a test's `test.yaml` names the steps, in
//! order; no record file is written.

use crate::cli::{self, CHECK_INS, EXEC, LEAD};
use crate::ctx::{split_knobs, TeamCtx};
use crate::team;
use crate::Result;
use serde_json::{json, Map, Value};

/// The CLI's key store (the stock tree's): the model's and the forge's refs.
pub const KEYS: &str = "cli_credentials";
/// The connector's own key store (the team's), under [`KEYS`].
pub const GITHUB_KEYS: &str = "github_credentials";
/// The ref of the connector's forge key on [`GITHUB_KEYS`].
pub const GITHUB_REF: &str = "github";

/// The create set a test lead holds on `user`: the test cards and a lead's scheduler.
const LEAD_KINDS: [&str; 5] = ["worker", "remote_worker", "sublead", "remote_sublead", "scheduler.tools"];

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn var(t: &TeamCtx, k: &str) -> String {
    t.vars.get(k).cloned().unwrap_or_default()
}

/// The steps [`run`] knows (`provider_<shape>` is one step per plug shape).
const STEPS: [&str; 15] = [
    "cli_base", "cadencer", "git_credentials", "github_app", "github_git", "github_personal",
    "team_forge", "lead_single", "lead_spawn", "lead_spawn_ssh", "lead_spawn_gpu_ssh",
    "verify_lead", "merge_lead", "lead_one_two", "lead_tree",
];

/// Is `step` (a `{{mark}}` unfilled) one [`run`] knows?
#[must_use]
pub fn is_step(step: &str) -> bool {
    STEPS.contains(&step) || matches!(step, "team_bundles" | "team_dispatch") || step.starts_with("provider_")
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
            "lead_single" | "lead_spawn_ssh" => lead(t, false).await?,
            "lead_spawn" | "lead_spawn_gpu_ssh" => lead(t, true).await?,
            "verify_lead" => verify_lead(t).await?,
            "merge_lead" => merge_lead(t).await?,
            "lead_one_two" => {
                lead(t, true).await?;
                tree(t, &[("w1", LEAD, false), ("w2", LEAD, false)]).await?;
            }
            "lead_tree" => {
                lead(t, true).await?;
                tree(t, &[("s1", LEAD, true), ("w1", "s1", false), ("w2", "s1", false)]).await?;
            }
            "team_bundles" => dispatch(t, json!({}), json!({}), false).await?,
            "team_dispatch" => dispatch(t, json!({"g": ["w1"]}), json!({"g": {"enabled": false}}), true).await?,
            s if s.starts_with("provider_") => cli::add_provider(t, "user").await?,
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
    let mut cur = have.get(store).and_then(|a| a["refs"].as_object().cloned()).unwrap_or_default();
    cur.extend(refs);
    team::update(t.team(), store, obj(json!({"refs": cur}))).await?;
    Ok(())
}

/// The model's key ref on the CLI's store (an env ref: the run's model key by name).
fn model_ref(t: &TeamCtx) -> Map<String, Value> {
    let host = var(t, "model_host");
    obj(json!({format!("model/{host}"): {"host": host, "env": {"api_key": "E2E_MODEL_KEY"}}}))
}

/// The model's key ref, and the worker's sandbox in the run's repo.
async fn cli_base(t: &mut TeamCtx) -> Result<()> {
    add_refs(t, KEYS, model_ref(t)).await?;
    let work = t.work.display().to_string();
    team::update(
        t.team(),
        EXEC,
        obj(json!({"cwd": format!("{work}/repo"), "inherit_env": ["PATH", "LANG", "TMPDIR"],
            "env": {"HOME": format!("{work}/sandbox"), "GIT_CONFIG_NOSYSTEM": "1",
                    "GIT_TERMINAL_PROMPT": "0", "PYTHONDONTWRITEBYTECODE": "1"}})),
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

/// A key store of its own for the git agent's forge token.
async fn git_credentials(t: &mut TeamCtx) -> Result<()> {
    team::create(
        t.team(),
        json!({"id": "git_credentials", "parent_id": "user", "handler_module": "credential_store.tools",
               "backend": "env",
               "refs": {"git/forge": {"host": var(t, "forge_host"), "env": {"api_key": "E2E_GIT_TOKEN"}}}}),
    )
    .await?;
    let mut l = Map::new();
    l.insert("git_credentials".into(), team::call_line(&["get"]));
    team::merge_can(t.team(), LEAD, l).await?;
    Ok(())
}

/// The connector's App key, on its own store, for the fake forge; the model's ref.
async fn github_app(t: &mut TeamCtx) -> Result<()> {
    add_refs(t, KEYS, model_ref(t)).await?;
    add_refs(
        t,
        GITHUB_KEYS,
        obj(json!({GITHUB_REF: {"host": var(t, "forge_host"), "env": {"app_id": "E2E_APP_ID", "private_key": "E2E_APP_PEM"}}})),
    )
    .await
}

/// The git agent on the fake forge's clone.
async fn github_git(t: &mut TeamCtx) -> Result<()> {
    let work = t.work.display().to_string();
    team::create(
        t.team(),
        json!({"id": "git", "parent_id": "user", "handler_module": "team_git.tools",
               "repo_dir": format!("{}/clone", var(t, "run_dir")), "workspace_root": format!("{work}/work/wt"),
               "remote": format!("{}/acme/widgets.git", var(t, "forge_url")), "default_branch": "main",
               "author_name": "Team Bot", "author_email": "team-bot@example.invalid",
               "directive": "Workers may make a worktree and commit. Never the default branch, never a force."}),
    )
    .await?;
    Ok(())
}

/// The connector on the fake forge (its repo, its git agent), its key a personal token.
async fn github_personal(t: &mut TeamCtx) -> Result<()> {
    add_refs(t, KEYS, model_ref(t)).await?;
    add_refs(t, GITHUB_KEYS, obj(json!({GITHUB_REF: {"host": var(t, "forge_host"), "env": {"token": "E2E_GH_TOKEN"}}})))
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

/// The fake forge with an App key, the git agent, the connector on them, and the lead's lines on
/// the git agent.
async fn team_forge(t: &mut TeamCtx) -> Result<()> {
    github_app(t).await?;
    github_git(t).await?;
    forge_connector(t).await?;
    lead_chat(t).await?;
    let mut l = Map::new();
    l.insert("git".into(), team::call_line(&["fetch", "worktree_add", "commit", "push"]));
    team::merge_can(t.team(), LEAD, l).await?;
    Ok(())
}

/// The lead on the run's provider and model, with its line on that provider.
///
/// The CLI's leg writes the lead's `provider_id`, `model` and `max_tokens` only (its shipped
/// line). A gpu plug's other request knobs (`temperature`, `top_p`, ...) are not written here:
/// the shipped lead runs on the lead card's own knobs or the backend's defaults. Those are model
/// runs; nothing runs them now.
async fn lead_chat(t: &TeamCtx) -> Result<()> {
    let mut f = chat_fields(t, &var(t, "model_name"));
    f.retain(|k, _| LEAD_FIELDS.contains(&k.as_str()));
    team::update(t.team(), LEAD, f).await?;
    let mut l = Map::new();
    l.insert(cli::PROVIDER.into(), team::call_line(&cli::PROVIDER_VERBS));
    team::merge_can(t.team(), LEAD, l).await?;
    Ok(())
}

/// A lead that verifies on the forge: it reads pull requests and issues only, through a
/// connector told to read only (no git agent).
async fn verify_lead(t: &mut TeamCtx) -> Result<()> {
    team::update(
        t.team(),
        "github",
        obj(json!({"api_url": var(t, "forge_url"), "repos": ["acme/widgets"],
                   "directive": "Read pull requests and issues only."})),
    )
    .await?;
    lead_chat(t).await?;
    let mut l = Map::new();
    l.insert("github".into(), team::call_line(&["pr_status", "issue_view"]));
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
const LEAD_FIELDS: [&str; 3] = ["provider_id", "model", "max_tokens"];

/// The chat fields of the run's plug: its provider, its model and its request knobs.
fn chat_fields(t: &TeamCtx, model: &str) -> Map<String, Value> {
    let (_, knobs) = split_knobs(&t.plug.ai_record());
    let mut f = knobs;
    f.insert("provider_id".into(), json!(cli::PROVIDER));
    f.insert("model".into(), json!(model));
    f
}

/// The lead on the run's provider and model; `check_ins` its check-ins paragraph (a model test
/// only); its create line on the test cards (it replaces the shipped one on `user`).
async fn lead(t: &mut TeamCtx, check_ins: bool) -> Result<()> {
    lead_chat(t).await?;
    if check_ins && cli::check_ins_on(t) {
        team::update(t.team(), LEAD, obj(json!({"post_system_prompt": CHECK_INS}))).await?;
    }
    let what: Map<String, Value> = LEAD_KINDS.iter().map(|k| ((*k).to_string(), json!({"*": "*"}))).collect();
    let mut l = Map::new();
    l.insert("user".into(), json!({"create": {"who": ["*"], "what": what}}));
    team::merge_can(t.team(), LEAD, l).await?;
    Ok(())
}

/// A tree laid out by calls: each `(id, parent, lead)` an AI chat on the run's provider, a
/// worker on the worker model, a sub-lead (`lead`) on the lead's and with its own create line.
async fn tree(t: &mut TeamCtx, nodes: &[(&str, &str, bool)]) -> Result<()> {
    for (id, parent, is_lead) in nodes {
        let model = if *is_lead { var(t, "model_name") } else { var(t, "worker_model") };
        let mut rec = chat_fields(t, &model);
        let mut can = obj(json!({
            "memory": {"call": ["append", "read", "search"]},
            cli::PROVIDER: {"call": ["complete", "watch", "models"]},
            EXEC: {"call": ["run", "start", "status"]},
            "$parent": {"call": ["send"]},
        }));
        if *is_lead {
            can.insert(
                (*id).to_string(),
                json!({"call": ["send"], "create": {"who": ["*"], "what": {"scheduler.tools": {"*": "*"}}}}),
            );
            if cli::check_ins_on(t) {
                rec.insert("post_system_prompt".into(), json!(CHECK_INS));
            }
        }
        rec.insert("id".into(), json!(id));
        rec.insert("parent_id".into(), json!(parent));
        rec.insert("handler_module".into(), json!(cli::CHAT));
        rec.insert("memory_store_id".into(), json!("memory"));
        rec.insert("can".into(), Value::Object(can));
        team::create(t.team(), Value::Object(rec)).await?;
    }
    Ok(())
}

/// A dispatcher and a cadencer beside the lead (`groups` the dispatcher's, `settings` the
/// cadencer's); with `tier`, the registry's `lead_t` tier on the run's provider, and the
/// dispatcher's line on that provider.
async fn dispatch(t: &mut TeamCtx, groups: Value, settings: Value, tier: bool) -> Result<()> {
    let mut can = obj(json!({
        "dispatcher": {"create": {"who": ["*"], "what": {cli::CHAT: {"*": "*"}}}},
        "memory": {"call": ["append", "read", "search"]},
        "bundles": {"call": ["fleet", "get_count", "reflect"]},
        "tasks": {"call": ["list"]},
        team::ROOT: {"call": ["reflect"]},
    }));
    if tier {
        let tiers = obj(json!({"lead_t": {"handler_module": cli::CHAT, "provider_id": cli::PROVIDER,
            "model": "scripted-model", "memory_store_id": "memory"}}));
        team::update(t.team(), "bundles", obj(json!({"tiers": tiers}))).await?;
        can.insert(cli::PROVIDER.into(), team::call_line(&["complete", "watch", "models"]));
    }
    team::create(
        t.team(),
        json!({"id": "dispatcher", "parent_id": "user", "handler_module": "team_dispatcher.tools",
               "groups": groups, "team": LEAD, "bundles": "bundles", "can": can}),
    )
    .await?;
    team::create(
        t.team(),
        json!({"id": "cadencer", "parent_id": "user", "handler_module": "team_cadencer.tools",
               "group_settings": settings, "bundles": "bundles",
               "can": {LEAD: {"call": ["send", "status"]}, "bundles": {"call": ["fleet", "get_count"]},
                       "tasks": {"call": ["list"]}, team::ROOT: {"call": ["reflect"]}}}),
    )
    .await?;
    Ok(())
}
