//! THE MAKES IN FLIGHT: who asked for the agent the registry is making.
//!
//! The registry makes every child as itself, so the kernel's `added` event of one is raised by a
//! call of the registry's, whoever asked. A reader of that event that must know the asker (the
//! team notice: a lead is not told of its own changes, team #539) finds it here: the entry is in
//! before the make is launched and out when it ends, and the event is published in between.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fantastic_kernel::{AgentId, Kernel};

/// Where a kernel keeps its makes ([`Kernel::extension`]).
const KEY: &str = "agentic_resources.makes";

/// One kernel's makes in flight: each child's id with the agent that asked for it.
#[derive(Default)]
pub struct Makes(Mutex<BTreeMap<String, AgentId>>);

impl Makes {
    /// The makes of `kernel`.
    #[must_use]
    pub fn of(kernel: &Kernel) -> Arc<Self> {
        kernel.extension(KEY)
    }

    /// The agent that asked for `child`, while it is made; none for the operator, and none for an
    /// agent the registry is not making now.
    #[must_use]
    pub fn asker(&self, child: &str) -> Option<AgentId> {
        self.0.lock().expect("makes poisoned").get(child).cloned()
    }

    /// The make of `child` starts, asked for by `asker`.
    pub(crate) fn open(&self, child: &str, asker: Option<AgentId>) {
        if let Some(a) = asker {
            self.0
                .lock()
                .expect("makes poisoned")
                .insert(child.to_string(), a);
        }
    }

    /// The make of `child` ended.
    pub(crate) fn close(&self, child: &str) {
        self.0.lock().expect("makes poisoned").remove(child);
    }
}
