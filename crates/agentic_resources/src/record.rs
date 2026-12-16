//! The fields a bundles registry's record carries, beside the ones every record has.

use schemars::JsonSchema;

/// A bundles registry's own record fields.
#[derive(Debug, JsonSchema)]
pub struct Record {
    /// The tiers a team may make a worker from, by name: each the fields of the worker's record.
    pub tiers:
        Option<std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>>,
    /// THE REGISTRY'S RULES: who may start what, and the lines each child gets.
    pub rules: Option<Rules>,
}

/// The registry's rules (its record's `rules`): the only place a child's lines come from.
#[derive(Debug, JsonSchema)]
pub struct Rules {
    /// By the asker's bundle: the bundles it may start. An asker whose bundle is not named starts nothing; the operator starts any.
    pub spawn: std::collections::BTreeMap<String, Vec<String>>,
    /// By the child's bundle: its `can`. A target `$provider` is the child's provider, `$store` its memory store, `$self` its own id (a line on its own tree), `@root` the kernel's root; `$parent` stays as written (the kernel resolves it). A bundle not named here is not started.
    pub lines: std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
}

fantastic_kernel::record!(texts: crate::SCHEMA_TEXTS; Record);
