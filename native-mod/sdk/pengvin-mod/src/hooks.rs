//! Title hooks, guarded memory access, and native invocation services.

use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicU64, AtomicUsize};

use crate::Utf8;

/// Full Win64 register frame saved on the title stack (`0x190` bytes, 8-byte aligned),
/// followed immediately at `ret + 8` by the caller's 32-byte shadow space and stack arguments.
///
/// Field offsets:
/// - `0x000..0x100`: `xmm[0..16]` (`0x10` bytes per XMM register, two `u64` lanes)
/// - `0x100`: `rsp` (title `RSP` on hook entry; `[rsp]` is the return slot, `[rsp + 0x28]` is arg 5)
/// - `0x108..0x148`: `r15, r14, r13, r12, rbp, rdi, rsi, rbx`
/// - `0x148..0x190`: `r11, r10, r9, r8, rdx, rcx, rax, flags, ret`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Regs {
    pub xmm: [[u64; 2]; 16],
    pub rsp: u64,
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rbx: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rax: u64,
    pub flags: u64,
    pub ret: u64,
}

impl Regs {
    /// Reads the low 32-bit float lane of `xmm[index]`.
    pub fn xmm_f32(&self, index: usize) -> f32 {
        f32::from_bits(self.xmm[index][0] as u32)
    }

    /// Writes the low 32-bit float lane of `xmm[index]`, preserving the upper bits.
    pub fn set_xmm_f32(&mut self, index: usize, value: f32) {
        let hi = self.xmm[index][0] & !0xFFFF_FFFF_u64;
        self.xmm[index][0] = hi | u64::from(value.to_bits());
    }

    /// Reads the low 64-bit float lane of `xmm[index]`.
    pub fn xmm_f64(&self, index: usize) -> f64 {
        f64::from_bits(self.xmm[index][0])
    }

    /// Writes the low 64-bit float lane of `xmm[index]`.
    pub fn set_xmm_f64(&mut self, index: usize, value: f64) {
        self.xmm[index][0] = value.to_bits();
    }
}

/// Linux System V ABI callback invoked before or after a hooked title function or call site.
pub type HookCallback = unsafe extern "C" fn(user: usize, regs: *mut Regs);

/// Raw C-ABI table for pre-boot code patches/hooks and runtime detours.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HooksApi {
    pub ctx: usize,
    /// Stages a pre-boot byte patch at `addr` (valid during `pengvin_mod_entry` only).
    pub stage_patch: unsafe extern "C" fn(
        ctx: usize,
        addr: usize,
        expected: *const u8,
        new_bytes: *const u8,
        len: usize,
    ) -> bool,
    /// Stages a pre-boot entry hook at `addr` (valid during `pengvin_mod_entry` only).
    pub stage_entry: unsafe extern "C" fn(
        ctx: usize,
        addr: usize,
        expected: *const u8,
        expected_len: usize,
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        user: usize,
        gate: *const u64,
    ) -> bool,
    /// Stages a pre-boot direct-call hook at `site` targeting `target` (valid during init only).
    pub stage_call: unsafe extern "C" fn(
        ctx: usize,
        site: usize,
        target: usize,
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        user: usize,
        gate: *const u64,
        skippable: bool,
    ) -> bool,
    /// Installs a runtime detour at `target` jumping to `detour`. Passing `expected == null` or
    /// `expected_len == 0` skips byte verification. Writes the callable trampoline to
    /// `out_trampoline` before the jump goes live.
    pub install_detour: unsafe extern "C" fn(
        ctx: usize,
        target: usize,
        expected: *const u8,
        expected_len: usize,
        detour: usize,
        out_trampoline: *mut usize,
    ) -> bool,
    /// Removes a runtime detour owned by this mod at `target` and restores original bytes.
    pub remove_detour: unsafe extern "C" fn(ctx: usize, target: usize) -> bool,
    /// Returns the relocated original-function trampoline for a hooked address, or `0` if none.
    pub trampoline_for: extern "C" fn(addr: usize) -> usize,
    /// Allocates a read-execute stub within ±2 GiB of the title image containing `code`.
    pub alloc_near_stub: unsafe extern "C" fn(code: *const u8, len: usize) -> usize,
}

/// Safe/ergonomic Rust wrapper around [`HooksApi`].
#[derive(Clone, Copy)]
pub struct Hooks {
    api: HooksApi,
}

impl Hooks {
    pub const fn new(api: HooksApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &HooksApi {
        &self.api
    }

    /// Stages a pre-boot byte patch at `addr`.
    ///
    /// # Safety
    /// The replacement bytes must form valid instructions or data at `addr` in the title image.
    pub unsafe fn stage_patch(&self, addr: usize, expected: &[u8], new_bytes: &[u8]) -> bool {
        if expected.is_empty() || expected.len() != new_bytes.len() {
            return false;
        }
        unsafe {
            (self.api.stage_patch)(
                self.api.ctx,
                addr,
                expected.as_ptr(),
                new_bytes.as_ptr(),
                expected.len(),
            )
        }
    }

    /// Stages a pre-boot entry hook at `addr`.
    ///
    /// # Safety
    /// `addr` must be a Win64 function entry starting with whole sequential instructions and no
    /// internal branch targets. Callbacks and `gate` must remain valid for the process.
    pub unsafe fn stage_entry(
        &self,
        addr: usize,
        expected: &[u8],
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        user: usize,
        gate: Option<&AtomicU64>,
    ) -> bool {
        unsafe {
            (self.api.stage_entry)(
                self.api.ctx,
                addr,
                expected.as_ptr(),
                expected.len(),
                before,
                after,
                user,
                gate.map_or(std::ptr::null(), |g| g.as_ptr().cast_const()),
            )
        }
    }

    /// Stages a pre-boot direct-call hook at `site` targeting `target`.
    ///
    /// # Safety
    /// `site` must be a direct Win64 call to `target`. Callbacks and `gate` must remain valid
    /// for the process. For `skippable`, `before` sets `rax` to 0 to proceed or nonzero to skip.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn stage_call(
        &self,
        site: usize,
        target: usize,
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        user: usize,
        gate: Option<&AtomicU64>,
        skippable: bool,
    ) -> bool {
        target != 0
            && unsafe {
                (self.api.stage_call)(
                    self.api.ctx,
                    site,
                    target,
                    before,
                    after,
                    user,
                    gate.map_or(std::ptr::null(), |g| g.as_ptr().cast_const()),
                    skippable,
                )
            }
    }

    /// Installs a runtime detour at `target` jumping to `detour`, returning the original trampoline.
    ///
    /// # Safety
    /// `target` must be a valid hookable function entry and `detour` must obey its calling convention.
    pub unsafe fn install_detour(
        &self,
        target: usize,
        expected: Option<&[u8]>,
        detour: usize,
    ) -> Option<usize> {
        let (exp_ptr, exp_len) = expected
            .filter(|s| !s.is_empty())
            .map_or((std::ptr::null(), 0), |s| (s.as_ptr(), s.len()));
        let mut trampoline = 0usize;
        let ok = unsafe {
            (self.api.install_detour)(
                self.api.ctx,
                target,
                exp_ptr,
                exp_len,
                detour,
                &raw mut trampoline,
            )
        };
        (ok && trampoline != 0).then_some(trampoline)
    }

    /// Installs a runtime detour like [`Self::install_detour`], with the trampoline in `original`
    /// before any thread can enter `detour`. On failure `original` is left without one.
    ///
    /// # Safety
    /// As for [`Self::install_detour`].
    pub unsafe fn install_detour_into(
        &self,
        target: usize,
        expected: Option<&[u8]>,
        detour: usize,
        original: &AtomicUsize,
    ) -> bool {
        let (exp_ptr, exp_len) = expected
            .filter(|s| !s.is_empty())
            .map_or((std::ptr::null(), 0), |s| (s.as_ptr(), s.len()));
        unsafe {
            (self.api.install_detour)(
                self.api.ctx,
                target,
                exp_ptr,
                exp_len,
                detour,
                original.as_ptr(),
            )
        }
    }

    /// Removes a runtime detour owned by this mod at `target`.
    ///
    /// # Safety
    /// No thread may be executing the detour stub after removal without synchronization.
    pub unsafe fn remove_detour(&self, target: usize) -> bool {
        unsafe { (self.api.remove_detour)(self.api.ctx, target) }
    }

    pub fn trampoline_for(&self, addr: usize) -> Option<usize> {
        let trampoline = (self.api.trampoline_for)(addr);
        (trampoline != 0).then_some(trampoline)
    }

    /// Allocates an RX stub within ±2 GiB of the title image containing `code`.
    ///
    /// # Safety
    /// `code` must contain valid x86-64 machine code if executed.
    pub unsafe fn alloc_near_stub(&self, code: &[u8]) -> Option<usize> {
        if code.is_empty() {
            return None;
        }
        let addr = unsafe { (self.api.alloc_near_stub)(code.as_ptr(), code.len()) };
        (addr != 0).then_some(addr)
    }
}

/// Raw C-ABI table for guarded title memory access, pattern scans, and Win64 calls.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryApi {
    /// Guarded read from title memory into `out`.
    pub read: unsafe extern "C" fn(addr: usize, out: *mut u8, len: usize) -> bool,
    /// Guarded write from `data` into title memory.
    pub write: unsafe extern "C" fn(addr: usize, data: *const u8, len: usize) -> bool,
    /// Returns whether `[addr, addr + len)` is mapped and readable.
    pub is_readable: extern "C" fn(addr: usize, len: usize) -> bool,
    /// IDA-style hex/`?` pattern scan over guarded reads. Returns `0` when not found.
    pub find_pattern: unsafe extern "C" fn(start: usize, len: usize, pattern: Utf8) -> usize,
    /// Fault-guarded Win64 call with up to 8 `u64` args. Writes `out_rax` on success or
    /// `out_signal` on fault.
    pub call_win64: unsafe extern "C" fn(
        func: usize,
        args: *const u64,
        arg_count: usize,
        out_rax: *mut u64,
        out_signal: *mut u32,
    ) -> bool,
    /// Returns the current thread's title TLS block address, or `0` if unavailable.
    pub title_tls_block: extern "C" fn() -> usize,
    /// Returns the current thread's Win32 thread ID.
    pub win32_tid: extern "C" fn() -> u32,
}

/// Ergonomic Rust wrapper around [`MemoryApi`].
#[derive(Clone, Copy)]
pub struct Memory {
    api: MemoryApi,
}

impl Memory {
    pub const fn new(api: MemoryApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &MemoryApi {
        &self.api
    }

    pub fn read(&self, addr: usize, out: &mut [u8]) -> bool {
        // SAFETY: the host checks readability and writes only within `out`.
        unsafe { (self.api.read)(addr, out.as_mut_ptr(), out.len()) }
    }

    /// Reads a plain `Copy` value from title memory via guarded read.
    ///
    /// # Safety
    /// Any bit pattern written by the title must be a valid inhabitant of `T`.
    pub unsafe fn read_val<T: Copy>(&self, addr: usize) -> Option<T> {
        let mut slot = MaybeUninit::<T>::uninit();
        let ok = unsafe {
            (self.api.read)(
                addr,
                slot.as_mut_ptr().cast::<u8>(),
                size_of::<T>(),
            )
        };
        ok.then(|| unsafe { slot.assume_init() })
    }

    /// Writes bytes to title memory via guarded write.
    ///
    /// # Safety
    /// Writing to title memory must preserve the title's invariants.
    pub unsafe fn write(&self, addr: usize, data: &[u8]) -> bool {
        unsafe { (self.api.write)(addr, data.as_ptr(), data.len()) }
    }

    pub fn is_readable(&self, addr: usize, len: usize) -> bool {
        (self.api.is_readable)(addr, len)
    }

    pub fn find_pattern(&self, start: usize, len: usize, pattern: &str) -> Option<usize> {
        // SAFETY: `pattern` is borrowed only for the synchronous scan call.
        let addr = unsafe { (self.api.find_pattern)(start, len, Utf8::new(pattern)) };
        (addr != 0).then_some(addr)
    }

    /// Invokes a Win64 title function under a fault guard, returning `Ok(rax)` or `Err(signal)`.
    ///
    /// # Safety
    /// `func` and `args` must match the target Win64 function's signature and thread requirements.
    pub unsafe fn call_win64(&self, func: usize, args: &[u64]) -> Result<u64, u32> {
        let mut rax = 0u64;
        let mut signal = 0u32;
        let ok = unsafe {
            (self.api.call_win64)(
                func,
                args.as_ptr(),
                args.len(),
                &raw mut rax,
                &raw mut signal,
            )
        };
        if ok { Ok(rax) } else { Err(signal) }
    }

    pub fn title_tls_block(&self) -> usize {
        (self.api.title_tls_block)()
    }

    pub fn win32_tid(&self) -> u32 {
        (self.api.win32_tid)()
    }
}

/// Fault code returned by [`MemoryExt::run_guarded`] when the Rust closure panics instead of
/// raising a hardware signal.
pub const GUARD_PANIC: u32 = 0xE000_0001;

/// Callback invoked on every eligible title script thread per frame when registered via
/// [`MemoryExtApi::register_script_observer`]. Returning `true` keeps the frame unlatched so
/// subsequent script threads on the same frame are also observed.
pub type ScriptObserverFn = unsafe extern "C" fn(user: usize, thread: usize, frame: u32) -> bool;

/// Function executed under a hardware fault guard via [`MemoryExtApi::run_guarded`].
pub type GuardedFn = unsafe extern "C" fn(arg: usize);

/// Raw C-ABI v1.1 extension table for fault-guarded execution, script thread observation,
/// live byte patching, and title output resolution queries.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryExtApi {
    pub ctx: usize,
    /// Executes `func(arg)` under a synchronous fault guard (`SIGSEGV`/`SIGBUS`/`SIGILL`/`SIGFPE`).
    /// Returns `true` on normal completion, or `false` on fault (writing signal/RIP if non-null).
    pub run_guarded: unsafe extern "C" fn(
        ctx: usize,
        func: GuardedFn,
        arg: usize,
        out_signal: *mut u32,
        out_addr: *mut usize,
    ) -> bool,
    /// Returns the active title script thread pointer when inside a script tick or observer, or `0`.
    pub current_script_thread: unsafe extern "C" fn(ctx: usize) -> usize,
    /// Registers a per-script-thread observer. Returns a non-zero handle or `0` on failure.
    pub register_script_observer:
        unsafe extern "C" fn(ctx: usize, cb: Option<ScriptObserverFn>, user: usize) -> u64,
    /// Unregisters a previously registered script observer handle owned by this mod.
    pub unregister_script_observer: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
    /// Patches `len` live bytes at `addr`, verifying `expected` first when non-null.
    pub patch_live: unsafe extern "C" fn(
        ctx: usize,
        addr: usize,
        expected: *const u8,
        new_bytes: *const u8,
        len: usize,
    ) -> bool,
    /// Writes the title's configured output frame `(width, height)` in pixels.
    pub output_size: unsafe extern "C" fn(ctx: usize, out_w: *mut u32, out_h: *mut u32),
}

/// Ergonomic Rust wrapper around [`MemoryExtApi`].
#[derive(Clone, Copy)]
pub struct MemoryExt {
    api: MemoryExtApi,
}

impl MemoryExt {
    pub const fn new(api: MemoryExtApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &MemoryExtApi {
        &self.api
    }

    /// Runs `func(arg)` under the host's synchronous fault guard.
    ///
    /// # Safety
    /// `func` must not unwind across the C ABI boundary and must satisfy its contract for `arg`.
    pub unsafe fn run_guarded_raw(&self, func: GuardedFn, arg: usize) -> Result<(), (u32, usize)> {
        let mut sig = 0u32;
        let mut addr = 0usize;
        let ok = unsafe {
            (self.api.run_guarded)(self.api.ctx, func, arg, &raw mut sig, &raw mut addr)
        };
        if ok { Ok(()) } else { Err((sig, addr)) }
    }

    /// Runs a Rust closure under both the host's hardware fault guard and `catch_unwind`.
    /// Returns `Err((signal, fault_rip))` on a hardware fault, or `Err((GUARD_PANIC, 0))` on panic.
    pub fn run_guarded<F: FnOnce() -> R, R>(&self, f: F) -> Result<R, (u32, usize)> {
        struct Env<F, R> {
            f: Option<F>,
            out: Option<std::thread::Result<R>>,
        }
        unsafe extern "C" fn trampoline<F: FnOnce() -> R, R>(arg: usize) {
            let env = unsafe { &mut *(arg as *mut Env<F, R>) };
            if let Some(f) = env.f.take() {
                env.out = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)));
            }
        }
        let mut env = Env {
            f: Some(f),
            out: None,
        };
        unsafe {
            self.run_guarded_raw(trampoline::<F, R>, std::ptr::from_mut(&mut env) as usize)?;
        }
        match env.out {
            Some(Ok(v)) => Ok(v),
            Some(Err(_)) | None => Err((GUARD_PANIC, 0)),
        }
    }

    pub fn current_script_thread(&self) -> usize {
        unsafe { (self.api.current_script_thread)(self.api.ctx) }
    }

    /// Registers a per-script-thread observer callback.
    ///
    /// # Safety
    /// `cb` and `user` must remain valid until unregistered or mod shutdown.
    pub unsafe fn register_script_observer(
        &self,
        cb: ScriptObserverFn,
        user: usize,
    ) -> Option<u64> {
        let handle = unsafe { (self.api.register_script_observer)(self.api.ctx, Some(cb), user) };
        (handle != 0).then_some(handle)
    }

    pub fn unregister_script_observer(&self, handle: u64) -> bool {
        unsafe { (self.api.unregister_script_observer)(self.api.ctx, handle) }
    }

    /// Patches live code or read-only memory at `addr`, optionally verifying `expected` first.
    ///
    /// # Safety
    /// The written bytes must preserve program soundness for concurrent readers/executors.
    pub unsafe fn patch_live(
        &self,
        addr: usize,
        expected: Option<&[u8]>,
        new_bytes: &[u8],
    ) -> bool {
        if new_bytes.is_empty() {
            return false;
        }
        let exp_ptr = match expected {
            Some(exp) => {
                if exp.len() != new_bytes.len() {
                    return false;
                }
                exp.as_ptr()
            }
            None => std::ptr::null(),
        };
        unsafe {
            (self.api.patch_live)(
                self.api.ctx,
                addr,
                exp_ptr,
                new_bytes.as_ptr(),
                new_bytes.len(),
            )
        }
    }

    pub fn output_size(&self) -> (u32, u32) {
        let mut w = 0u32;
        let mut h = 0u32;
        unsafe { (self.api.output_size)(self.api.ctx, &raw mut w, &raw mut h) };
        (w, h)
    }
}

/// Raw C-ABI table for resolving and invoking title script natives.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativesApi {
    /// Resolves a native name to its 64-bit hash, or returns `0` if unknown.
    pub resolve: unsafe extern "C" fn(name: Utf8) -> u64,
    /// Returns whether a native handler exists in the live title image for `hash`.
    pub exists: extern "C" fn(hash: u64) -> bool,
    /// Invokes a title native on the script thread (up to 32 args, up to 16 result cells).
    pub invoke: unsafe extern "C" fn(
        hash: u64,
        args: *const u64,
        arg_count: usize,
        results: *mut u64,
        result_cap: usize,
    ) -> bool,
    /// Returns whether the calling thread is the title's script tick thread.
    pub on_script_thread: extern "C" fn() -> bool,
    /// Returns the active title script thread pointer while inside a script tick, or `0`.
    pub script_thread: extern "C" fn() -> usize,
}

/// Ergonomic Rust wrapper around [`NativesApi`].
#[derive(Clone, Copy)]
pub struct Natives {
    api: NativesApi,
}

impl Natives {
    pub const fn new(api: NativesApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &NativesApi {
        &self.api
    }

    pub fn resolve(&self, name: &str) -> Option<u64> {
        // SAFETY: `name` is borrowed only for the synchronous lookup.
        let hash = unsafe { (self.api.resolve)(Utf8::new(name)) };
        (hash != 0).then_some(hash)
    }

    pub fn exists(&self, hash: u64) -> bool {
        (self.api.exists)(hash)
    }

    /// Invokes a native into a caller-supplied result slice.
    ///
    /// # Safety
    /// Must be called on the script thread; `args` and referenced pointers must satisfy the native.
    pub unsafe fn invoke(&self, hash: u64, args: &[u64], results: &mut [u64]) -> bool {
        unsafe {
            (self.api.invoke)(
                hash,
                args.as_ptr(),
                args.len(),
                results.as_mut_ptr(),
                results.len(),
            )
        }
    }

    /// Invokes a native returning `N` result cells (up to 16).
    ///
    /// # Safety
    /// Must be called on the script thread; `args` and referenced pointers must satisfy the native.
    pub unsafe fn call<const N: usize>(&self, hash: u64, args: &[u64]) -> Option<[u64; N]> {
        let mut results = [0u64; N];
        unsafe { self.invoke(hash, args, &mut results) }.then_some(results)
    }

    /// Invokes a native discarding any return value.
    ///
    /// # Safety
    /// Must be called on the script thread; `args` and referenced pointers must satisfy the native.
    pub unsafe fn call_void(&self, hash: u64, args: &[u64]) -> bool {
        unsafe { (self.api.invoke)(hash, args.as_ptr(), args.len(), std::ptr::null_mut(), 0) }
    }

    pub fn on_script_thread(&self) -> bool {
        (self.api.on_script_thread)()
    }

    pub fn script_thread(&self) -> usize {
        (self.api.script_thread)()
    }
}
