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
    /// Record fields of the child, set over its bundle's record and what it takes from you. Never `can`: the registry gives the lines. A tool agent's `agents` makes more tool agents in the same call, each its child, all or none (a program's exec agent and file agent): `[{id, handler_module, ...fields}]`, where a `can` names only agents of this call.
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
/// `required` lists, so a call naming both `bundle` and `from`, or neither, is refused. Its texts
/// are `res/schema.txt`'s.
impl JsonSchema for Create {
    fn schema_name() -> String {
        "Create".to_string()
    }

    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        let from = serde_json::to_value(gen.subschema_for::<ForkFrom>()).expect("a from schema");
        serde_json::from_value(serde_json::json!({
            "type": "object",
            "properties": {
                "bundle": {"type": "string", "minLength": 1},
                "provider": {"type": "string", "minLength": 1},
                "model": {"type": "string", "minLength": 1},
                "name": {"type": "string", "minLength": 1},
                "id": {"type": "string", "minLength": 1},
                "parent_id": {"type": "string", "minLength": 1},
                "fields": {"type": "object"},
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
