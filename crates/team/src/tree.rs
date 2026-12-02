//! The ids of the team's agents. There is no plan here and no config file: a team is
//! agent records, made the way fantastic makes any agent (a recipe, `send` with
//! `create_agent`, or a directory that already holds `.fantastic/agents/`). Nothing is
//! granted at run time (grant model v9): every line is in its holder's own record.

use fantastic_kernel::bootstrap::DEFAULT_ROOT_ID;
use serde_json::Value;

/// The root agent's id: the target of `create_agent` and the other kernel verbs.
pub const ROOT_ID: &str = DEFAULT_ROOT_ID;
/// The cadencer agent.
pub const CADENCER_ID: &str = "cadencer";
/// The bundles registry's conventional agent id.
pub const BUNDLES_ID: &str = "bundles";
/// The task registry's conventional agent id (`task_registry`, crates/task_registry).
pub const TASKS_ID: &str = "tasks";

/// The ids the bundles registry's `fleet` lists under `project_lead` and `lead`: the
/// agents that get a digest. Pure; an error reply or any other shape gives none.
pub fn digest_leads(fleet: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for bundle in ["project_lead", "lead"] {
        for e in fleet["bundles"][bundle].as_array().into_iter().flatten() {
            if let Some(id) = e.as_str().or_else(|| e["id"].as_str()) {
                if !out.iter().any(|o| o == id) {
                    out.push(id.to_string());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn digest_leads_lists_project_leads_and_leads_only() {
        let fleet = json!({"bundles": {
            "project_lead": [{"id": "pl"}], "lead": [{"id": "sub"}, "sub2"],
            "worker": [{"id": "w1"}]}});
        assert_eq!(digest_leads(&fleet), ["pl", "sub", "sub2"]);
        assert!(digest_leads(&json!({"error": "down"})).is_empty());
    }
}
