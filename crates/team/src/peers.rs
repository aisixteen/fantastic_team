//! The agents a team bundle talks to, behind one trait: the kernel implements it in
//! production ([`KernelPeers`]); tests give an in-memory fake. Every call is the gated
//! kernel call as the calling agent, so the caller's `can` lines decide, never the code.
//!
//! EVERYTHING ASYNC (fantastic#795): a call answers its ack at once and its result later,
//! as a message. [`Peers::ask`] takes the step that runs with the reply ([`Then`]); nothing
//! waits for a settle.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;

/// A boxed step: what a continuation runs.
pub type Fut = Pin<Box<dyn Future<Output = ()> + Send>>;

/// What a step does with its answer: runs once, when the step ends.
pub type Then<T> = Box<dyn FnOnce(T) -> Fut + Send>;

/// A [`Then`] from an async closure.
pub fn then<T, F, R>(f: F) -> Then<T>
where
    F: FnOnce(T) -> R + Send + 'static,
    R: Future<Output = ()> + Send + 'static,
{
    Box::new(move |v| Box::pin(f(v)))
}

/// Send `payload` to agent `to`; `next` gets its reply (errors as a value).
pub trait Peers: Send + Sync {
    /// Call `to` with `payload`; `next` runs with the reply as it gave it.
    fn ask(&self, to: &str, payload: Value, next: Then<Value>) -> Fut;
}

/// [`Peers`] over a running kernel: each call as the code running here (the agent whose
/// dispatch or continuation makes it).
pub struct KernelPeers(pub Arc<fantastic_kernel::Kernel>);

impl Peers for KernelPeers {
    fn ask(&self, to: &str, payload: Value, next: Then<Value>) -> Fut {
        let k = Arc::clone(&self.0);
        let item = fantastic_kernel::Item::new(fantastic_kernel::AgentId::from(to), payload);
        Box::pin(async move {
            k.call_then(item, move |out| next(out.result)).await;
        })
    }
}

/// A handler's answer from a flow: the handler DEFERS its settle and starts `flow` with
/// the step that settles it; the handler then returns `Ok(None)`. Outside a dispatch there
/// is nothing to defer: the refusal is the answer, handed back as `Err`.
pub async fn reply_later<F, R>(kernel: &Arc<fantastic_kernel::Kernel>, flow: F) -> Result<(), Value>
where
    F: FnOnce(Then<Value>) -> R,
    R: Future<Output = ()>,
{
    let d = kernel.defer()?;
    let k = Arc::clone(kernel);
    flow(then(move |reply: Value| async move {
        k.settle_deferred(
            d.pid(),
            fantastic_kernel::Outcome::of_reply(Some(d.pid()), reply),
        );
    }))
    .await;
    Ok(())
}

/// TEST SUPPORT: run a flow and hand its one answer to the test (event-driven; the timeout
/// is only a hang guard, and it fails).
#[cfg(test)]
pub async fn run<T: Send + 'static>(flow: impl FnOnce(Then<T>) -> Fut) -> T {
    let (tx, rx) = tokio::sync::oneshot::channel();
    flow(then(move |v| async move {
        let _ = tx.send(v);
    }))
    .await;
    tokio::time::timeout(std::time::Duration::from_secs(60), rx)
        .await
        .expect("the flow never answered (hang guard)")
        .expect("the flow dropped its answer")
}
