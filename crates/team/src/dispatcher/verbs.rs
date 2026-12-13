//! The verbs the dispatcher declares: one struct per verb, then `verbs!` — the list the
//! agent's own entry checks every call against and `reflect` and `docs` render.

use schemars::JsonSchema;
use serde::Deserialize;

/// What `control` does to a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    /// Start the node.
    Start,
    /// Pause the node.
    Pause,
    /// Stop the node (needs `confirm`).
    Stop,
    /// Send a worker `task <task>`.
    HandTask,
    /// Make a worker in a group.
    AddWorker,
    /// Delete a worker (needs `confirm`).
    RemoveWorker,
}

impl ControlAction {
    /// The action as a call spells it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ControlAction::Start => "start",
            ControlAction::Pause => "pause",
            ControlAction::Stop => "stop",
            ControlAction::HandTask => "hand_task",
            ControlAction::AddWorker => "add_worker",
            ControlAction::RemoveWorker => "remove_worker",
        }
    }
}

/// Act on a node. Returns {sent, error?} (or a question for stop and remove_worker without confirm); the node's refusal or no reply is sent: false with its error. hand_task {node: worker, task} sends the worker `task <task>`. add_worker {node: group, id, template} makes the worker under the dispatcher from the tier named `template` in the bundles registry's record (`tiers`), with a line on the store that tier names for its memory, and lists it in the group (the dispatcher steers its own child). remove_worker {node: worker, confirm} deletes the worker (its rows stay in the store) and drops it from its group.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Control {
    /// The worker, group or team acted on.
    #[schemars(length(min = 1))]
    pub node: String,
    /// What to do.
    pub action: ControlAction,
    /// `true` confirms a stop or a remove_worker.
    #[serde(default)]
    pub confirm: bool,
    /// With hand_task: the task.
    pub task: Option<String>,
    /// With add_worker: the new worker's id.
    pub id: Option<String>,
    /// With add_worker: the tier it is made from.
    pub template: Option<String>,
}

fantastic_kernel::verbs! {
    texts: crate::dispatcher::SCHEMA_TEXTS;
    "control" => Control,
}
