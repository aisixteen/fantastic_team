//! The verbs the bundles registry declares: one struct per verb, then `verbs!` — the list
//! the agent's own entry checks every call against and `reflect` and `docs` render.

use schemars::JsonSchema;
use serde::Deserialize;

/// A fork point of an existing agent.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForkFrom {
    /// The agent to branch off.
    #[schemars(length(min = 1))]
    pub agent: String,
    /// The fork point (a row of its conversation).
    pub at: i64,
}

const CREATE_DOC: &str = "THE ONE WAY TO START AN AGENT. Two shapes. {bundle, name?, id?, parent_id?, model?, provider?, fields?} starts an agent of `bundle` (a card, or one of the team's tools the registry may make: a scheduler, a cadencer, a git agent) as a CHILD OF THE CALLER, or of `parent_id` in the caller's tree (the caller controls it by position). The REGISTRY makes it and gives its lines: a card's own lines, `$parent: {call: [send]}` so it tells its parent with a message when it is done, and lines on its provider and its memory store; a tool gets `send` on its parent. An AI chat completes through `provider` on `model` and takes your call form, repeat check and request settings; `fields` are set over its bundle's record and what it takes from you, and never name `can`. Create sends nothing and takes no task: once its done message came, send each child its work yourself (`send` with `text`), telling it you are its parent (your id, the one it reports to with `send` when done) and who its siblings are. {from:{agent, at}} makes a CLONE of `agent` at a fork point (ai_core `subagent {fork, at}`, made for the caller, same memory store, so it starts with that conversation up to `at`) and takes no other field: the clone keeps every setting of the chat (its bundle is the source's own, and its directive, model, name and provider are the source's) except its lines, which are the rules' for its bundle as a fresh child's (the caller must be one the rules let start that bundle), and sits as a CHILD of its source; a call giving `from` with `bundle` is refused; a refusal from subagent (the caller may not fork `agent`, cuts_turn, cuts_fold, no_such_row, parent_mid_turn, ...) passes through unchanged and nothing is left behind. ANSWERS AT ONCE: {id, bundle, status: \"running\"} (a clone: {bundle, from, status}); the make runs after it. ITS END reaches you as ONE message `[bundles create done] {id, bundle, provider, model}` (a clone's also has from:{agent, at} and copied), or `[bundles create error] {error, ...}`: the agent exists only once that message says done. A refusal at the start (a bundle the rules do not let you start, a parent outside your tree) is the answer itself.";

/// A new agent from a bundle.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fresh {
    /// The bundle to create.
    pub bundle: String,
    /// The provider agent the child completes through; yours when omitted.
    pub provider: Option<String>,
    /// The model it runs there; yours when omitted, else the provider's default.
    pub model: Option<String>,
    /// The child's display name.
    pub name: Option<String>,
    /// The child's id (made up when absent).
    pub id: Option<String>,
    /// Where the child goes: you, or an agent in your tree (you when absent).
    pub parent_id: Option<String>,
    /// Record fields of the child, set over its bundle's record and what it takes from you. Never `can`: the registry gives the lines.
    pub fields: Option<serde_json::Map<String, serde_json::Value>>,
}

/// A clone of an existing agent at a fork point.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cloned {
    /// The agent to branch off, and the row of its conversation.
    pub from: ForkFrom,
}

/// The two shapes of `create`: a new agent from a bundle, or a clone from a fork point.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Create {
    /// `{bundle, name?, model?, provider?}`.
    Fresh(Fresh),
    /// `{from:{agent, at}}`.
    Cloned(Cloned),
}

/// `create`'s declaration: the fields of both shapes and the engine's `oneOf` of
/// `required` lists, so a call naming both `bundle` and `from`, or neither, is refused.
impl JsonSchema for Create {
    fn schema_name() -> String {
        "Create".to_string()
    }

    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        let from = serde_json::to_value(gen.subschema_for::<ForkFrom>()).expect("a from schema");
        serde_json::from_value(serde_json::json!({
            "type": "object",
            "description": CREATE_DOC,
            "properties": {
                "bundle": {"type": "string", "minLength": 1, "description": "The bundle to create."},
                "provider": {"type": "string", "minLength": 1, "description": "The provider agent the child completes through; yours when omitted."},
                "model": {"type": "string", "minLength": 1, "description": "The model it runs there; yours when omitted, else the provider's default."},
                "name": {"type": "string", "minLength": 1, "description": "The child's display name."},
                "id": {"type": "string", "minLength": 1, "description": "The child's id (made up when absent)."},
                "parent_id": {"type": "string", "minLength": 1, "description": "Where the child goes: you, or an agent in your tree (you when absent)."},
                "fields": {"type": "object", "description": "Record fields of the child, set over its bundle's record and what it takes from you. Never `can`: the registry gives the lines."},
                "from": from,
            },
            "oneOf": [{"required": ["bundle"]}, {"required": ["from"]}],
            "additionalProperties": false,
        }))
        .expect("a create schema")
    }
}

/// The kernel starts the registry (it creates or loads it): from here on it follows the kernel's lifecycle stream and publishes `fleet_changed` on its own id for each agent made or deleted on a card. Idempotent. Returns {following: true}.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Boot {}


fantastic_kernel::verbs! {
    texts: crate::SCHEMA_TEXTS;
    "boot" => Boot,
    "create" => Create,
}
