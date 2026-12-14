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

/// The bundles whose agents get a digest.
pub const DIGEST_BUNDLES: [&str; 2] = ["project_lead", "lead"];

/// The ids the root's `reflect {tree: "ids", handler_modules: DIGEST_BUNDLES}` lists: the
/// agents that get a digest. Pure; an error reply or any other shape gives none.
pub fn digest_leads(ids: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for e in ids["tree"].as_array().into_iter().flatten() {
        if let Some(id) = e.as_str() {
            if !out.iter().any(|o| o == id) {
                out.push(id.to_string());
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
    fn digest_leads_lists_the_ids_once_and_no_pruned_stub() {
        let ids = json!({"id": "kernel_state", "tree": ["pl", "sub", {"id": "cut", "pruned": 2}, "sub2", "pl"]});
        assert_eq!(digest_leads(&ids), ["pl", "sub", "sub2"]);
        assert!(digest_leads(&json!({"error": "down"})).is_empty());
    }
}
