//! Opt-in inclusive diagnostic stage timing. Set MESH_STAGE_TIMING=1 before
//! process startup. Output goes to stderr; modeling responses are unchanged.
#[cfg(not(target_arch = "wasm32"))]
use std::{cell::Cell, io::Write, sync::OnceLock, time::Instant};

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// A disabled timer performs no clock read, allocation, or thread-local access.
#[must_use]
pub struct Stage(
    #[cfg(not(target_arch = "wasm32"))] Option<(&'static str, Instant, usize)>,
    // The guard must restore the depth on the thread where it started.
    std::marker::PhantomData<std::rc::Rc<()>>,
);
impl Stage {
    pub fn root(name: &'static str) -> Self {
        Self::start(name, true)
    }
    pub fn new(name: &'static str) -> Self {
        Self::start(name, false)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn start(name: &'static str, root: bool) -> Self {
        static ENABLED: OnceLock<bool> = OnceLock::new();
        let enabled = *ENABLED.get_or_init(|| {
            std::env::var_os("MESH_STAGE_TIMING").is_some_and(|value| value == "1")
        });
        Self(
            if enabled && (root || DEPTH.with(|depth| depth.get() > 0)) {
                let depth = DEPTH.with(|depth| {
                    let value = depth.get();
                    depth.set(value + 1);
                    value
                });
                Some((name, Instant::now(), depth))
            } else {
                None
            },
            std::marker::PhantomData,
        )
    }
    #[cfg(target_arch = "wasm32")]
    fn start(_name: &'static str, _root: bool) -> Self {
        Self(std::marker::PhantomData)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((name, started, depth)) = self.0 {
            let elapsed = started.elapsed();
            DEPTH.with(|slot| slot.set(depth));
            // Diagnostics must never make a successful model operation fail.
            let _ = writeln!(
                std::io::stderr().lock(),
                "mesh_stage_timing stage={name} depth={depth} elapsed_ns={}",
                elapsed.as_nanos()
            );
        }
    }
}
