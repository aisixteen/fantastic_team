//! The fields a task registry's record carries, beside the ones every record has.

use schemars::JsonSchema;

/// A task registry's own record fields.
#[derive(Debug, JsonSchema)]
pub struct Record {
    /// The store agent that keeps the task tables; absent, the registry refuses every verb `disabled`.
    #[schemars(length(min = 1))]
    pub task_store_id: Option<String>,
    /// The tracker agent (the github connector): `pull` reads its ready issues through it, and its update and close verbs take the write-back; absent, `pull` is refused `disabled`.
    #[schemars(length(min = 1))]
    pub task_tracker_id: Option<String>,
}

fantastic_kernel::record!(texts: crate::SCHEMA_TEXTS; Record);
