//! Work a mod does inside a native it hooks.
//!
//! The title's scripts call a hooked native, but so do the host and other mods, under a guard that
//! leaves a faulting call without unwinding. Work cut off there keeps its locks, and the next call
//! waits for them forever. [`Gate`] lets the work run for the title's own calls only, and never
//! again once one is cut off; [`native_hook!`](crate::native_hook) tells the hook who called.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::time::Instant;

/// Whether `addr` is in the title's code: its image, or its script modules on its heap. The host
/// and the mods are loaded above both.
pub fn is_title_code(addr: usize) -> bool {
    (0x1_0000..0x5000_0000_0000).contains(&addr)
}

/// Defines `$name`, the detour for a one-argument Win64 function such as a native's handler. It
/// passes that argument and the address the call returns to on to
/// `$body: extern "win64" fn(*mut T, usize)`.
#[macro_export]
macro_rules! native_hook {
    ($(#[$meta:meta])* $vis:vis fn $name:ident => $body:path) => {
        $(#[$meta])*
        #[unsafe(naked)]
        $vis extern "win64" fn $name(context: *mut ::core::ffi::c_void) {
            ::core::arch::naked_asm!("mov rdx, [rsp]", "jmp {}", sym $body)
        }
    };
}

/// How long work may take before it counts as stuck.
const STUCK_MS: u64 = 5000;

/// What [`Gate::run`] did with the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Done,
    /// The host or a mod called, not the title.
    NotTitle,
    /// Earlier work has not finished.
    Busy,
    /// Earlier work has not finished for seconds, most likely cut off in the step named here. Told
    /// once for each such work.
    Stuck(&'static str),
}

/// Runs a hook's work for the title's own calls, one at a time, without ever waiting.
#[derive(Default)]
pub struct Gate {
    /// When the work under way started, in milliseconds from 1; `0` when there is none.
    started: AtomicU64,
    /// The start of the stuck work already told.
    told: AtomicU64,
    step: AtomicPtr<&'static str>,
}

impl Gate {
    pub const fn new() -> Self {
        Self {
            started: AtomicU64::new(0),
            told: AtomicU64::new(0),
            step: AtomicPtr::new(std::ptr::null_mut()),
        }
    }

    /// Does `work` if `caller` is the title's code and no other work is under way.
    pub fn run(&self, caller: usize, work: impl FnOnce()) -> Pass {
        static EPOCH: OnceLock<Instant> = OnceLock::new();
        let now = EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
        self.run_at(now, caller, work)
    }

    /// Names the part of the work that starts here: `gate.step(&"doors")`.
    pub fn step(&self, name: &'static &'static str) {
        self.step
            .store(std::ptr::from_ref(name).cast_mut(), Ordering::Relaxed);
    }

    fn run_at(&self, now: u64, caller: usize, work: impl FnOnce()) -> Pass {
        struct Finish<'a>(&'a AtomicU64);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                self.0.store(0, Ordering::Release);
            }
        }
        if !is_title_code(caller) {
            return Pass::NotTitle;
        }
        if let Err(started) =
            self.started
                .compare_exchange(0, now, Ordering::Acquire, Ordering::Relaxed)
        {
            if now.saturating_sub(started) <= STUCK_MS
                || self.told.swap(started, Ordering::Relaxed) == started
            {
                return Pass::Busy;
            }
            // SAFETY: null, or the `&'static` reference that `step` stored.
            let step = unsafe { self.step.load(Ordering::Relaxed).as_ref() };
            return Pass::Stuck(step.copied().unwrap_or("its first step"));
        }
        let _finish = Finish(&self.started);
        work();
        Pass::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: usize = 0x1_4000_1000;

    #[test]
    fn only_the_titles_calls_do_the_work_one_at_a_time() {
        let gate = Gate::new();
        let host = only_the_titles_calls_do_the_work_one_at_a_time as *const () as usize;
        assert_eq!(
            gate.run(host, || panic!("not the title's call")),
            Pass::NotTitle
        );
        let outer = gate.run(TITLE, || {
            assert_eq!(gate.run(TITLE, || panic!("a second at once")), Pass::Busy);
        });
        assert_eq!(outer, Pass::Done);
        assert_eq!(gate.run(TITLE, || {}), Pass::Done);
    }

    #[test]
    fn work_that_never_returns_is_told_once_and_never_waited_for() {
        let gate = Gate::new();
        let never = || panic!("behind stuck work");
        // Slow work that does finish is not a later call's business.
        assert_eq!(gate.run_at(1, TITLE, || {}), Pass::Done);
        gate.step(&"doors");
        // The host's guard leaves the work without dropping anything.
        let cut_off = 10_000;
        gate.started.store(cut_off, Ordering::Relaxed);
        for (late, want) in [
            (0, Pass::Busy),
            (STUCK_MS, Pass::Busy),
            (STUCK_MS + 1, Pass::Stuck("doors")),
            (STUCK_MS + 2, Pass::Busy),
        ] {
            assert_eq!(
                gate.run_at(cut_off + late, TITLE, never),
                want,
                "{late} ms late"
            );
        }
    }

    #[test]
    fn a_native_hook_passes_on_its_argument_and_who_called() {
        extern "win64" fn body(caller_out: *mut usize, caller: usize) {
            // SAFETY: the test's own cell.
            unsafe { caller_out.write(caller) };
        }
        native_hook!(fn hook => body);

        let mut caller = 0usize;
        hook((&raw mut caller).cast());
        let test = a_native_hook_passes_on_its_argument_and_who_called as *const () as usize;
        assert!(
            (test..test + 0x1000).contains(&caller),
            "{caller:#x} is not near {test:#x}"
        );
    }
}
