//! The fields the cadencer's record carries, beside the ones every record has: its
//! settings, kept by `set` and `configure` and restored at boot.

use schemars::JsonSchema;

/// The cadencer's own record fields.
#[derive(Debug, JsonSchema)]
pub struct Record {
    /// Whether the timer runs.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// Seconds between beats.
    #[serde(default = "cadence")]
    #[schemars(range(min = 1))]
    pub cadence: u64,
    /// Whether a quiet lead gets only changes and a heartbeat.
    #[serde(default = "quiet")]
    pub quiet: bool,
    /// The bundles registry agent (bundles mode): set, the digest tree is the created tree, read from the root's reflect.
    #[schemars(length(min = 1))]
    pub bundles: Option<String>,
    /// The task registry it reads the tasks from (its `list`): the tasks the digests show.
    #[schemars(length(min = 1))]
    pub task_registry_id: Option<String>,
}

fn enabled() -> bool {
    true
}

fn cadence() -> u64 {
    60
}

fn quiet() -> bool {
    true
}

fantastic_kernel::record!(texts: crate::cadencer::SCHEMA_TEXTS; Record);
