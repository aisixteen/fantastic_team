//! NAMED CHECKS: each printed as it is made, the failures kept for the verdict — base's
//! [`Checks`] with the detail line a failed check prints under it.

use fantastic_e2e::verdict::{Checks, Outcome};

/// A probe's tally.
pub struct V {
    name: String,
    checks: Checks,
    count: usize,
}

impl V {
    /// An empty tally for the test `name` (`group/id`).
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            checks: Checks::new(),
            count: 0,
        }
    }

    /// One check; `detail` is printed under a failed one.
    pub fn check(&mut self, label: impl Into<String>, ok: bool, detail: impl AsRef<str>) -> bool {
        self.count += 1;
        self.checks.need(ok, label);
        let d = detail.as_ref();
        if !ok && !d.is_empty() {
            println!("         {d}");
        }
        ok
    }

    /// A step that failed before its checks (kept for the verdict).
    pub fn fail(&mut self, what: impl Into<String>) {
        let w = what.into();
        println!("  BAD {w}");
        self.checks.fail(w);
    }

    /// No failure so far.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.checks.failures().is_empty()
    }

    /// The verdict.
    #[must_use]
    pub fn finish(&self) -> Outcome {
        let bad = self.checks.failures().len();
        println!(
            "{}: {}/{} checks passed",
            self.name,
            self.count.saturating_sub(bad),
            self.count
        );
        self.checks.outcome(&self.name)
    }
}
