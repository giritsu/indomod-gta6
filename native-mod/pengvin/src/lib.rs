//! IndoMod for PengVIn (native Linux `.so`, ABI v1).
//!
//! Translates the title's text lookups with `indonesia.tsv` kept in the mod's own
//! data folder (`.pengvin/data/indomod/`). Nothing is written to the game folder:
//! hooks patch the loaded image in memory only (staged pre-boot by the host), and
//! the only files touched are `indonesia.tsv`, `dump_en.tsv` and the host-managed
//! config/log under the mods folder.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use indomod_core::{Dictionary, ModState};
use pengvin_mod::config::ConfigId;
use pengvin_mod::detours::{DetourDesc, DetoursApi, HOOK_OK};
use pengvin_mod::hooks::Regs;
use pengvin_mod::{Host, HostApi, LogLevel, NativeMod, declare_mod};

/// Xbox Series 1.0.2.1 `game_scarlett_master.exe` (same build PengVIn runs).
const TITLE_TIMESTAMP: u32 = 0x6AF7_83D4;
const TITLE_IMAGE_SIZE: u32 = 0x0B06_D000;

/// Function entry hooked by the menu: 2nd Win64 arg (`edx`) is the
/// 32-bit text hash, `rax` returns the English `const char*`.
const RVA_TEXT_LOOKUP: usize = 0x0375_D280;
const PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40];

/// `mov rdi, [rsp+0x40]` right before the text is used; hash in `[rsi+0x28]`,
/// text pointer in `[rsp+0x40]`.
const RVA_TEXT_USE: usize = 0x00C3_F49E;
const USE_INSN: [u8; 5] = [0x48, 0x8B, 0x7C, 0x24, 0x40];

const TSV_FILE: &str = "indonesia.tsv";
const DUMP_FILE: &str = "dump_en.tsv";
const STATS_EVERY_FRAMES: u32 = 600;
const FLUSH_EVERY_FRAMES: u32 = 30;
const WATCH_INTERVAL_MS: u64 = 250;

/// Read by the host's `stage_entry` thunk: `0` bypasses the callbacks completely.
static HOOK_GATE: AtomicU64 = AtomicU64::new(1);
/// Trampoline / next-in-chain pointer for the `CText::Get` detour.
static ORIGINAL_CTEXT_GET: AtomicUsize = AtomicUsize::new(0);
/// Handle returned by ABI v1.6 `detours.install` (`0` when using pre-1.6 hooks).
static CHAINED_DETOUR_HANDLE: AtomicU64 = AtomicU64::new(0);
static CORE: OnceLock<Arc<ModState>> = OnceLock::new();

thread_local! {
    /// Hash captured in `before` for each in-flight call to the hooked lookup function
    /// (`after` sees return registers only, where `rdx` is already clobbered).
    static HASH_STACK: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn text_lookup_before(_user: usize, regs: *mut Regs) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if regs.is_null() {
            return;
        }
        // SAFETY: the host hands this callback the thread's live saved frame.
        let hash = unsafe { (*regs).rdx } as u32;
        HASH_STACK.with(|stack| stack.borrow_mut().push(hash));
    }));
}

unsafe extern "C" fn text_lookup_after(_user: usize, regs: *mut Regs) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let hash = HASH_STACK.with(|stack| stack.borrow_mut().pop()).unwrap_or(0);
        let Some(core) = CORE.get() else {
            return;
        };
        core.stats.d280_hits.fetch_add(1, Ordering::Relaxed);
        if regs.is_null() {
            return;
        }
        // SAFETY: the host hands this callback the thread's live saved frame.
        let regs = unsafe { &mut *regs };
        let text = regs.rax as *const u8;
        if text.is_null() {
            return;
        }
        // SAFETY: `regs.rax` is the title's text pointer returned by the original lookup.
        regs.rax = unsafe { core.translate(hash, text) } as u64;
    }));
}

/// Called from the near stub patched over `RVA_TEXT_USE` (`extern "win64"` matches the
/// title's calling convention: `rcx` hash, `rdx` text pointer, result in `rax`).
unsafe extern "win64" fn translate_from_use_site(hash: u64, text: u64) -> u64 {
    match catch_unwind(AssertUnwindSafe(|| {
        let Some(core) = CORE.get() else {
            return text;
        };
        core.stats.c3f49e_hits.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `text` is the title's text pointer; null passes through.
        unsafe { core.translate(hash as u32, text as usize as *const u8) as usize as u64 }
    })) {
        Ok(value) => value,
        Err(_) => text,
    }
}

/// Chained on top of the PengVIn menu's own pre-boot hook on `CText::Get` (RVA
/// `0x0375D280`): calls the menu hook (and through it the underlying function) via the
/// detour trampoline, then translates the returned text.
unsafe extern "win64" fn ctext_get_detour(ctx: usize, hash: u32, flag: u32) -> *const u8 {
    let original = ORIGINAL_CTEXT_GET.load(Ordering::Acquire);
    if original == 0 {
        return std::ptr::null();
    }
    // SAFETY: `original` is the host's trampoline for the pre-existing `CText::Get` hook.
    let orig: unsafe extern "win64" fn(usize, u32, u32) -> *const u8 =
        unsafe { std::mem::transmute(original) };
    match catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: same arguments and Win64 ABI as `CText::Get`.
        let text = unsafe { orig(ctx, hash, flag) };
        let Some(core) = CORE.get() else {
            return text;
        };
        if !core.enabled() {
            return text;
        }
        core.stats.d280_hits.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `text` is the title's text pointer; null passes through.
        unsafe { core.translate(hash, text as *const u8) as *const u8 }
    })) {
        Ok(value) => value,
        Err(_) => std::ptr::null(),
    }
}

/// Builds the 37-byte near stub that replaces `mov rdi, [rsp+0x40]` at `RVA_TEXT_USE`.
///
/// Entered by `call` (so `rsp` is 8 bytes below the site's `rsp`):
/// `sub rsp,0x28` restores 16-byte alignment and makes `[rsp+0x70]` equal the site's
/// `[rsp+0x40]`; the callback follows the Win64 ABI so `rsi` and callee-saved registers
/// stay intact for the title's code after the site.
fn build_use_stub(translate_addr: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(37);
    code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]); // sub rsp, 0x28
    code.extend_from_slice(&[0x8B, 0x4E, 0x28]); // mov ecx, [rsi+0x28]
    code.extend_from_slice(&[0x48, 0x8B, 0x54, 0x24, 0x70]); // mov rdx, [rsp+0x70]
    code.extend_from_slice(&[0x48, 0xB8]);
    code.extend_from_slice(&(translate_addr as u64).to_le_bytes()); // movabs rax, addr
    code.extend_from_slice(&[0xFF, 0xD0]); // call rax
    code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x70]); // mov [rsp+0x70], rax
    code.extend_from_slice(&[0x48, 0x89, 0xC7]); // mov rdi, rax
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x28]); // add rsp, 0x28
    code.push(0xC3); // ret
    code
}

fn resolve_tsv(data_dir: &Path, mod_dir: &Path) -> Result<PathBuf, String> {
    let in_data = data_dir.join(TSV_FILE);
    if in_data.is_file() {
        return Ok(in_data);
    }
    let in_mod = mod_dir.join(TSV_FILE);
    if in_mod.is_file() {
        return Ok(in_mod);
    }
    Err(format!(
        "indonesia.tsv tidak ditemukan di {} atau {}",
        in_data.display(),
        in_mod.display()
    ))
}

fn file_stamp(path: &Path) -> Option<(u128, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((modified, meta.len()))
}

fn has_chained_detours(host: &Host) -> bool {
    (host.raw().size as usize)
        >= std::mem::offset_of!(HostApi, detours) + std::mem::size_of::<DetoursApi>()
}

fn set_chained_detour_enabled(host: &Host, enabled: bool) {
    let handle = CHAINED_DETOUR_HANDLE.load(Ordering::Acquire);
    if handle != 0 && has_chained_detours(host) {
        let api = host.raw().detours;
        // SAFETY: `handle` is our live chained detour link owned by this mod.
        let _ = unsafe { (api.set_enabled)(api.ctx, handle, enabled) };
    }
}

fn remove_lookup_hook(host: &Host, base: usize) {
    let handle = CHAINED_DETOUR_HANDLE.swap(0, Ordering::AcqRel);
    if handle != 0 && has_chained_detours(host) {
        let api = host.raw().detours;
        // SAFETY: `handle` is our live chained detour link owned by this mod.
        let _ = unsafe { (api.remove)(api.ctx, handle) };
    } else {
        // SAFETY: pre-boot rollback for legacy exclusive detour.
        let _ = unsafe { host.hooks().remove_detour(base + RVA_TEXT_LOOKUP) };
    }
}

/// Installs the first hook at `RVA_TEXT_LOOKUP`.
///
/// On PengVIn ABI v1.6+, PengVIn's built-in menu hooks `CText::Get` via the shared
/// detour chain (`PengVIn/built-in`), so we install a chained link via `detours.install`
/// (verifying the title's original 7-byte prologue) that runs before PengVIn's hook and
/// calls down the chain through `ORIGINAL_CTEXT_GET`.
///
/// On older PengVIn hosts (ABI v1.2–v1.5 without `detours`), fall back to staging a gated
/// entry hook when the original prologue is intact, or an exclusive detour when the menu
/// has already patched an `E9` jump at this RVA.
fn install_lookup_hook(host: &Host, base: usize) -> Result<(), String> {
    let target = base + RVA_TEXT_LOOKUP;
    if has_chained_detours(host) {
        let desc = DetourDesc {
            size: DetourDesc::SIZE_V1_6,
            flags: 0,
            target,
            expected: PROLOGUE.as_ptr(),
            expected_len: PROLOGUE.len(),
            detour: ctext_get_detour as *const () as usize,
            out_original: ORIGINAL_CTEXT_GET.as_ptr(),
        };
        let mut handle: u64 = 0;
        let api = host.raw().detours;
        // SAFETY: `desc` is valid for the synchronous call, `ORIGINAL_CTEXT_GET` is
        // 8-aligned static storage published before the link goes live.
        let status = unsafe { (api.install)(api.ctx, &desc, &mut handle) };
        if status == HOOK_OK && handle != 0 {
            CHAINED_DETOUR_HANDLE.store(handle, Ordering::Release);
            return Ok(());
        }
        return Err(format!(
            "IndoMod: gagal memasang chained detour di 0x0375D280 (status={status})"
        ));
    }

    let mut head = [0u8; 7];
    if !host.memory().read(target, &mut head) {
        return Err(format!(
            "IndoMod: gagal membaca 0x0375D280 di {target:#x}"
        ));
    }
    if head == PROLOGUE {
        // SAFETY: pre-boot; entry bytes are the original prologue, callbacks and the
        // gate live for the whole process.
        let staged = unsafe {
            host.hooks().stage_entry(
                target,
                &PROLOGUE,
                Some(text_lookup_before),
                Some(text_lookup_after),
                0,
                Some(&HOOK_GATE),
            )
        };
        if !staged {
            return Err("IndoMod: host menolak stage_entry di 0x0375D280".to_owned());
        }
        return Ok(());
    }
    if head[0] == 0xE9 {
        // SAFETY: `install_detour_into` publishes the trampoline before the jump goes live.
        let installed = unsafe {
            host.hooks().install_detour_into(
                target,
                None,
                ctext_get_detour as *const () as usize,
                &ORIGINAL_CTEXT_GET,
            )
        };
        if !installed {
            return Err(
                "IndoMod: gagal memasang detour di 0x0375D280 (entry sudah dipatch)".to_owned(),
            );
        }
        return Ok(());
    }
    Err(format!("IndoMod: prolog 0x0375D280 tidak dikenal: {head:02X?}"))
}

struct IndoMod {
    host: Host,
    core: Arc<ModState>,
    tsv_path: PathBuf,
    dump_path: PathBuf,
    reload_request: Arc<AtomicBool>,
    watcher_stop: Arc<AtomicBool>,
    watcher: Mutex<Option<JoinHandle<()>>>,
}

impl NativeMod for IndoMod {
    fn init(host: Host) -> Result<Self, String> {
        if CORE.get().is_some() {
            return Err("IndoMod: sudah diinisialisasi".to_owned());
        }
        if host.title_timestamp() != TITLE_TIMESTAMP {
            return Err(format!(
                "IndoMod: build title tidak cocok (PE timestamp {:#010X}, butuh {:#010X})",
                host.title_timestamp(),
                TITLE_TIMESTAMP
            ));
        }
        if host.title_image_size() != TITLE_IMAGE_SIZE {
            return Err(format!(
                "IndoMod: ukuran image title tidak cocok ({:#X}, butuh {:#X})",
                host.title_image_size(),
                TITLE_IMAGE_SIZE
            ));
        }
        let base = host.title_base();
        let size = host.title_image_size() as usize;
        if base == 0
            || RVA_TEXT_LOOKUP + PROLOGUE.len() > size
            || RVA_TEXT_USE + USE_INSN.len() > size
        {
            return Err("IndoMod: alamat hook di luar image title".to_owned());
        }

        let mut insn = [0u8; 5];
        if !host.memory().read(base + RVA_TEXT_USE, &mut insn) || insn != USE_INSN {
            return Err(format!(
                "IndoMod: instruksi 0x00C3F49E berbeda di {:#x}",
                base + RVA_TEXT_USE
            ));
        }

        let data_dir = PathBuf::from(host.data_dir());
        let mod_dir = PathBuf::from(host.mod_dir());
        if data_dir.as_os_str().is_empty() {
            return Err("IndoMod: host tidak memberi data_dir".to_owned());
        }
        if let Err(e) = std::fs::create_dir_all(&data_dir) {
            return Err(format!(
                "IndoMod: gagal membuat data dir {}: {e}",
                data_dir.display()
            ));
        }
        let tsv_path = resolve_tsv(&data_dir, &mod_dir)?;
        let dict = Dictionary::from_path(&tsv_path).map_err(|e| format!("IndoMod: {e}"))?;
        let (hashes, texts) = dict.counts();
        let core = Arc::new(ModState::new(dict));

        // Hook 2 first: only staged bytes, so any later refusal rolls this back cleanly.
        // Near stub replaces the 5-byte `mov rdi, [rsp+0x40]` with a call to it.
        let stub_code = build_use_stub(translate_from_use_site as *const () as usize);
        // SAFETY: stub code is valid x86-64; the host allocates an RX page within rel32.
        let stub = unsafe { host.hooks().alloc_near_stub(&stub_code) }
            .ok_or_else(|| "IndoMod: alloc_near_stub gagal".to_owned())?;
        let site = base + RVA_TEXT_USE;
        let rel = i32::try_from(stub as i64 - (site + 5) as i64)
            .map_err(|_| "IndoMod: near stub di luar jangkauan rel32".to_owned())?;
        let mut patch = [0u8; 5];
        patch[0] = 0xE8;
        patch[1..].copy_from_slice(&rel.to_le_bytes());
        // SAFETY: site holds the verified `mov` instruction; the call targets our stub.
        if !unsafe { host.hooks().stage_patch(site, &USE_INSN, &patch) } {
            return Err("IndoMod: host menolak stage_patch di 0x00C3F49E".to_owned());
        }

        if CORE.set(core.clone()).is_err() {
            return Err("IndoMod: sudah diinisialisasi".to_owned());
        }
        host.log(
            LogLevel::Info,
            &format!(
                "IndoMod v{} aktif | data={} | kamus: {} hash + {} teks",
                env!("CARGO_PKG_VERSION"),
                data_dir.display(),
                hashes,
                texts
            ),
        );
        Ok(Self {
            host,
            core,
            tsv_path,
            dump_path: data_dir.join(DUMP_FILE),
            reload_request: Arc::new(AtomicBool::new(false)),
            watcher_stop: Arc::new(AtomicBool::new(false)),
            watcher: Mutex::new(None),
        })
    }

    fn register(&self, host: Host) -> Result<(), String> {
        let user = std::ptr::from_ref(self) as usize;
        let cfg = host.config();
        let enabled_id = cfg
            .register_bool(
                "enabled",
                "Aktifkan terjemahan Indonesia",
                "Menerjemahkan teks game ke Bahasa Indonesia. Nonaktif = teks Inggris asli.",
                true,
                Some(on_enabled_change),
                user,
            )
            .ok_or_else(|| "IndoMod: gagal mendaftarkan setting 'enabled'".to_owned())?;
        let dump_id = cfg
            .register_bool(
                "dump_mode",
                "Catat teks Inggris (dump_en.tsv)",
                "Menulis teks Inggris yang tidak ada di kamus ke dump_en.tsv di folder data mod.",
                false,
                Some(on_dump_change),
                user,
            )
            .ok_or_else(|| "IndoMod: gagal mendaftarkan setting 'dump_mode'".to_owned())?;
        let prefix_id = cfg
            .register_bool(
                "test_prefix",
                "Awalan [ID] untuk uji",
                "Menambahkan \"[ID] \" pada teks yang belum diterjemahkan untuk menguji hook.",
                false,
                Some(on_prefix_change),
                user,
            )
            .ok_or_else(|| "IndoMod: gagal mendaftarkan setting 'test_prefix'".to_owned())?;
        let hot_id = cfg
            .register_bool(
                "hot_reload",
                "Muat ulang indonesia.tsv otomatis",
                "Memantau perubahan indonesia.tsv dan memuat ulang kamus tanpa restart.",
                true,
                Some(on_hot_reload_change),
                user,
            )
            .ok_or_else(|| "IndoMod: gagal mendaftarkan setting 'hot_reload'".to_owned())?;
        cfg.register_button(
            "reload",
            "Muat ulang indonesia.tsv",
            "Memuat ulang kamus dari indonesia.tsv sekarang.",
            on_reload_press,
            user,
        )
        .ok_or_else(|| "IndoMod: gagal mendaftarkan tombol 'reload'".to_owned())?;

        // Apply persisted settings before the title's first frame.
        let state = self.core.as_ref();
        let enabled = cfg.get_bool(enabled_id);
        state.set_enabled(enabled);
        HOOK_GATE.store(u64::from(enabled), Ordering::Release);
        state.set_dump_mode(cfg.get_bool(dump_id));
        state.set_test_prefix(cfg.get_bool(prefix_id));
        state.set_hot_reload(cfg.get_bool(hot_id));

        // Hook 1 last, once config registration succeeded: in the menu-hooked path
        // this installs a live detour, so a later refusal must not leave it behind.
        let base = host.title_base();
        install_lookup_hook(&host, base)?;
        set_chained_detour_enabled(&host, enabled);
        if let Err(e) = self.start_watcher() {
            remove_lookup_hook(&host, base);
            return Err(e);
        }
        host.log(
            LogLevel::Info,
            &format!(
                "IndoMod setting: enabled={} dump_mode={} test_prefix={} hot_reload={}",
                cfg.get_bool(enabled_id),
                cfg.get_bool(dump_id),
                cfg.get_bool(prefix_id),
                cfg.get_bool(hot_id)
            ),
        );
        Ok(())
    }

    fn tick(&self, frame: u32, _dt: f64, _player_ready: bool) {
        if frame % FLUSH_EVERY_FRAMES == 0 && self.core.has_pending_dump() {
            if let Err(e) = self.core.flush_dump(&self.dump_path) {
                self.host.log(
                    LogLevel::Warn,
                    &format!("IndoMod: gagal menulis dump_en.tsv: {e}"),
                );
            }
        }
        if frame % STATS_EVERY_FRAMES == 0 {
            let s = self.core.stats_snapshot();
            self.host.log(
                LogLevel::Info,
                &format!(
                    "Stats | d280_hits={} c3f49e_hits={} translated={} dumped_unique={}",
                    s.d280_hits, s.c3f49e_hits, s.translated, s.dumped_unique
                ),
            );
        }
    }

    fn shutdown(&self) {
        HOOK_GATE.store(0, Ordering::SeqCst);
        set_chained_detour_enabled(&self.host, false);
        self.core.set_enabled(false);
        self.watcher_stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self
            .watcher
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }
        if let Err(e) = self.core.flush_dump(&self.dump_path) {
            self.host.log(
                LogLevel::Warn,
                &format!("IndoMod: gagal menyimpan dump_en.tsv saat shutdown: {e}"),
            );
        }
        let s = self.core.stats_snapshot();
        self.host.log(
            LogLevel::Info,
            &format!(
                "IndoMod berhenti | d280_hits={} c3f49e_hits={} translated={} dumped_unique={}",
                s.d280_hits, s.c3f49e_hits, s.translated, s.dumped_unique
            ),
        );
    }
}

impl IndoMod {
    fn start_watcher(&self) -> Result<(), String> {
        let core = self.core.clone();
        let tsv = self.tsv_path.clone();
        let host = self.host;
        let stop = self.watcher_stop.clone();
        let request = self.reload_request.clone();
        let handle = std::thread::Builder::new()
            .name("indomod-watch".to_owned())
            .spawn(move || {
                let mut seen = file_stamp(&tsv);
                while !stop.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(WATCH_INTERVAL_MS));
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let forced = request.swap(false, Ordering::AcqRel);
                    let stamp = file_stamp(&tsv);
                    let changed = stamp != seen;
                    if !forced && !(core.hot_reload_enabled() && changed) {
                        continue;
                    }
                    seen = stamp;
                    match core.reload_from_path(&tsv) {
                        Ok((hashes, texts)) => host.log(
                            LogLevel::Info,
                            &format!("Hot-reload indonesia.tsv OK ({hashes} hash + {texts} teks)"),
                        ),
                        Err(e) => host.log(
                            LogLevel::Error,
                            &format!("Gagal memuat ulang indonesia.tsv: {e}"),
                        ),
                    }
                }
            })
            .map_err(|e| format!("IndoMod: gagal membuat thread pemantau: {e}"))?;
        *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
        Ok(())
    }
}

unsafe extern "C" fn on_enabled_change(user: usize, _id: ConfigId, value: bool) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if user == 0 {
            return;
        }
        // SAFETY: `user` is the live mod instance handed out by the host.
        let m = unsafe { &*(user as *const IndoMod) };
        m.core.set_enabled(value);
        HOOK_GATE.store(u64::from(value), Ordering::Release);
        set_chained_detour_enabled(&m.host, value);
        m.host.log(
            LogLevel::Info,
            &format!("IndoMod enabled={value}"),
        );
    }));
}

unsafe extern "C" fn on_dump_change(user: usize, _id: ConfigId, value: bool) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if user == 0 {
            return;
        }
        // SAFETY: `user` is the live mod instance handed out by the host.
        let m = unsafe { &*(user as *const IndoMod) };
        m.core.set_dump_mode(value);
    }));
}

unsafe extern "C" fn on_prefix_change(user: usize, _id: ConfigId, value: bool) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if user == 0 {
            return;
        }
        // SAFETY: `user` is the live mod instance handed out by the host.
        let m = unsafe { &*(user as *const IndoMod) };
        m.core.set_test_prefix(value);
    }));
}

unsafe extern "C" fn on_hot_reload_change(user: usize, _id: ConfigId, value: bool) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if user == 0 {
            return;
        }
        // SAFETY: `user` is the live mod instance handed out by the host.
        let m = unsafe { &*(user as *const IndoMod) };
        m.core.set_hot_reload(value);
    }));
}

unsafe extern "C" fn on_reload_press(user: usize, _id: ConfigId) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if user == 0 {
            return;
        }
        // SAFETY: `user` is the live mod instance handed out by the host.
        let m = unsafe { &*(user as *const IndoMod) };
        m.reload_request.store(true, Ordering::Release);
        m.host.log(LogLevel::Info, "IndoMod: reload indonesia.tsv diminta");
        m.host.toast("IndoMod: memuat ulang indonesia.tsv...", 1_500);
    }));
}

declare_mod!(IndoMod);

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::mem::size_of;

    use pengvin_mod::config::{ConfigApi, ConfigBoolFn, ConfigButtonFn};
    use pengvin_mod::hooks::{HookCallback, HooksApi, MemoryApi};
    use pengvin_mod::{ABI_VERSION, HostApi, ModCallbacks, Utf8};

    const FAKE_BASE: usize = 0x1_4000_0000;
    const FAKE_STUB: usize = 0x1_3FFF_0000;
    const PATCHED_HEAD: [u8; 7] = [0xE9, 0, 0, 0, 0, 0x90, 0x90];

    static CAPTURE: Mutex<Option<HooksCapture>> = Mutex::new(None);
    static FAKE_CTEXT_PATCHED: AtomicBool = AtomicBool::new(true);
    static FAKE_ORIG_RETURN: AtomicUsize = AtomicUsize::new(0);
    static FAKE_ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
    static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static FAKE_CONFIG: Mutex<FakeConfig> = Mutex::new(FakeConfig {
        next_id: 1,
        bools: Vec::new(),
        buttons: 0,
    });

    #[derive(Clone)]
    struct EntryCapture {
        addr: usize,
        expected: Vec<u8>,
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        gate: usize,
    }

    #[derive(Clone)]
    struct PatchCapture {
        addr: usize,
        expected: Vec<u8>,
        new: Vec<u8>,
    }

    #[derive(Clone)]
    struct DetourCapture {
        target: usize,
        expected: Option<Vec<u8>>,
        detour: usize,
        original: usize,
    }

    #[derive(Clone)]
    struct ChainedDetourCapture {
        target: usize,
        expected: Option<Vec<u8>>,
        detour: usize,
        original: usize,
        handle: u64,
        enabled: bool,
    }

    #[derive(Default, Clone)]
    struct HooksCapture {
        entry: Option<EntryCapture>,
        patch: Option<PatchCapture>,
        stub: Option<Vec<u8>>,
        detour: Option<DetourCapture>,
        chained: Option<ChainedDetourCapture>,
    }

    struct FakeBool {
        id: ConfigId,
        key: String,
        value: bool,
        on_change: Option<ConfigBoolFn>,
        user: usize,
    }

    struct FakeConfig {
        next_id: ConfigId,
        bools: Vec<FakeBool>,
        buttons: ConfigId,
    }

    fn utf8(u: Utf8) -> String {
        if u.len == 0 || u.data.is_null() {
            return String::new();
        }
        // SAFETY: the host passes a valid UTF-8 view for the synchronous call.
        let bytes = unsafe { std::slice::from_raw_parts(u.data, u.len) };
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// Test-only blank table: fills every byte with 1 so unused non-`Option` function
    /// pointers are non-null (never called); the fields the mod uses are overwritten.
    fn filled<T>() -> T {
        let layout = std::alloc::Layout::new::<T>();
        // SAFETY: layout has non-zero size; we initialize and read it back immediately.
        unsafe {
            let raw = std::alloc::alloc(layout);
            assert!(!raw.is_null());
            std::ptr::write_bytes(raw, 1, layout.size());
            let value = std::ptr::read(raw.cast::<T>());
            std::alloc::dealloc(raw, layout);
            value
        }
    }

    unsafe extern "C" fn fake_log(_ctx: usize, level: u8, msg: Utf8) {
        LOGS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("[{level}] {}", utf8(msg)));
    }

    unsafe extern "C" fn fake_toast(_ctx: usize, _msg: Utf8, _duration_ms: u32) {}

    unsafe extern "C" fn fake_read(addr: usize, out: *mut u8, len: usize) -> bool {
        let src: &[u8] = if addr == FAKE_BASE + RVA_TEXT_LOOKUP && len == PROLOGUE.len() {
            if FAKE_CTEXT_PATCHED.load(Ordering::Acquire) {
                &PATCHED_HEAD
            } else {
                &PROLOGUE
            }
        } else if addr == FAKE_BASE + RVA_TEXT_USE && len == USE_INSN.len() {
            &USE_INSN
        } else {
            return false;
        };
        // SAFETY: caller provides a buffer of at least `len` bytes.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), out, len) };
        true
    }

    unsafe extern "C" fn fake_stage_entry(
        _ctx: usize,
        addr: usize,
        expected: *const u8,
        expected_len: usize,
        before: Option<HookCallback>,
        after: Option<HookCallback>,
        _user: usize,
        gate: *const u64,
    ) -> bool {
        // SAFETY: host passes valid pointer/length pairs.
        let expected = unsafe { std::slice::from_raw_parts(expected, expected_len) }.to_vec();
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        let entry = cap.get_or_insert_with(HooksCapture::default);
        entry.entry = Some(EntryCapture {
            addr,
            expected,
            before,
            after,
            gate: gate as usize,
        });
        true
    }

    unsafe extern "C" fn fake_stage_patch(
        _ctx: usize,
        addr: usize,
        expected: *const u8,
        new_bytes: *const u8,
        len: usize,
    ) -> bool {
        // SAFETY: host passes valid pointer/length pairs.
        let expected = unsafe { std::slice::from_raw_parts(expected, len) }.to_vec();
        let new = unsafe { std::slice::from_raw_parts(new_bytes, len) }.to_vec();
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        let entry = cap.get_or_insert_with(HooksCapture::default);
        entry.patch = Some(PatchCapture {
            addr,
            expected,
            new,
        });
        true
    }

    unsafe extern "C" fn fake_alloc_stub(code: *const u8, len: usize) -> usize {
        // SAFETY: host passes valid code pointer/length.
        let bytes = unsafe { std::slice::from_raw_parts(code, len) }.to_vec();
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        cap.get_or_insert_with(HooksCapture::default).stub = Some(bytes);
        FAKE_STUB
    }

    unsafe extern "win64" fn fake_original_ctext(_ctx: usize, _hash: u32, _flag: u32) -> *const u8 {
        FAKE_ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
        FAKE_ORIG_RETURN.load(Ordering::Acquire) as *const u8
    }

    unsafe extern "C" fn fake_install_detour(
        _ctx: usize,
        target: usize,
        expected: *const u8,
        expected_len: usize,
        detour: usize,
        out_trampoline: *mut usize,
    ) -> bool {
        let expected = if expected.is_null() || expected_len == 0 {
            None
        } else {
            // SAFETY: host passes a valid expected slice when non-null.
            Some(unsafe { std::slice::from_raw_parts(expected, expected_len) }.to_vec())
        };
        let trampoline = fake_original_ctext as *const () as usize;
        // SAFETY: host passes a valid out pointer.
        unsafe { *out_trampoline = trampoline };
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        cap.get_or_insert_with(HooksCapture::default).detour = Some(DetourCapture {
            target,
            expected,
            detour,
            original: trampoline,
        });
        true
    }

    unsafe extern "C" fn fake_register_bool(
        _ctx: usize,
        key: Utf8,
        _label: Utf8,
        _description: Utf8,
        default_val: bool,
        on_change: Option<ConfigBoolFn>,
        user: usize,
    ) -> ConfigId {
        let mut cfg = FAKE_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        let id = cfg.next_id;
        cfg.next_id += 1;
        cfg.bools.push(FakeBool {
            id,
            key: utf8(key),
            value: default_val,
            on_change,
            user,
        });
        id
    }

    unsafe extern "C" fn fake_register_button(
        _ctx: usize,
        _key: Utf8,
        _label: Utf8,
        _description: Utf8,
        _on_press: Option<ConfigButtonFn>,
        _user: usize,
    ) -> ConfigId {
        let mut cfg = FAKE_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        cfg.buttons += 1;
        1000 + cfg.buttons
    }

    extern "C" fn fake_get_bool(_ctx: usize, id: ConfigId) -> bool {
        FAKE_CONFIG
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .bools
            .iter()
            .find(|b| b.id == id)
            .is_some_and(|b| b.value)
    }

    extern "C" fn fake_set_bool(_ctx: usize, id: ConfigId, value: bool) -> bool {
        let cb = {
            let mut cfg = FAKE_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = cfg.bools.iter_mut().find(|b| b.id == id) else {
                return false;
            };
            entry.value = value;
            entry.on_change.map(|f| (f, entry.user))
        };
        if let Some((f, user)) = cb {
            // SAFETY: the callback is the mod's own `extern "C"` config handler.
            unsafe { f(user, id, value) };
        }
        true
    }

    fn set_setting(key: &str, value: bool) {
        let id = {
            let cfg = FAKE_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
            cfg.bools
                .iter()
                .find(|b| b.key == key)
                .unwrap_or_else(|| panic!("no config setting {key}"))
                .id
        };
        assert!(fake_set_bool(0, id, value));
    }

    fn config_api() -> ConfigApi {
        let mut api: ConfigApi = filled();
        api.ctx = 1;
        api.register_bool = fake_register_bool;
        api.register_button = fake_register_button;
        api.get_bool = fake_get_bool;
        api.set_bool = fake_set_bool;
        // Remaining float/int/choice entries are never called by this mod.
        api
    }

    fn memory_api() -> MemoryApi {
        let mut api: MemoryApi = filled();
        api.read = fake_read;
        api
    }

    fn hooks_api() -> HooksApi {
        let mut api: HooksApi = filled();
        api.ctx = 1;
        api.stage_entry = fake_stage_entry;
        api.stage_patch = fake_stage_patch;
        api.alloc_near_stub = fake_alloc_stub;
        api.install_detour = fake_install_detour;
        api
    }

    unsafe extern "C" fn fake_detours_install(
        _ctx: usize,
        desc: *const DetourDesc,
        out_handle: *mut u64,
    ) -> u32 {
        let d = unsafe { *desc };
        assert_eq!(d.size, DetourDesc::SIZE_V1_6);
        assert_eq!(d.flags, 0);
        let expected = if d.expected.is_null() || d.expected_len == 0 {
            None
        } else {
            Some(unsafe { std::slice::from_raw_parts(d.expected, d.expected_len) }.to_vec())
        };
        let trampoline = fake_original_ctext as *const () as usize;
        if !d.out_original.is_null() {
            unsafe { *d.out_original = trampoline };
        }
        let handle = 42u64;
        unsafe { *out_handle = handle };
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        cap.get_or_insert_with(HooksCapture::default).chained = Some(ChainedDetourCapture {
            target: d.target,
            expected,
            detour: d.detour,
            original: trampoline,
            handle,
            enabled: true,
        });
        HOOK_OK
    }

    unsafe extern "C" fn fake_detours_remove(_ctx: usize, handle: u64) -> u32 {
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ch) = cap.as_mut().and_then(|c| c.chained.as_mut())
            && ch.handle == handle
        {
            cap.as_mut().unwrap().chained = None;
            return HOOK_OK;
        }
        pengvin_mod::detours::HOOK_NOT_FOUND
    }

    unsafe extern "C" fn fake_detours_set_enabled(
        _ctx: usize,
        handle: u64,
        enabled: bool,
    ) -> u32 {
        let mut cap = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ch) = cap.as_mut().and_then(|c| c.chained.as_mut())
            && ch.handle == handle
        {
            ch.enabled = enabled;
            return HOOK_OK;
        }
        pengvin_mod::detours::HOOK_NOT_FOUND
    }

    fn detours_api() -> DetoursApi {
        let mut api = DetoursApi::unsupported(1);
        api.install = fake_detours_install;
        api.remove = fake_detours_remove;
        api.set_enabled = fake_detours_set_enabled;
        api
    }

    fn build_host_api(data_dir: &str, mod_dir: &str, timestamp: u32) -> HostApi {
        let mut api: HostApi = filled();
        api.abi_version = ABI_VERSION;
        api.size = size_of::<HostApi>() as u32;
        api.title_base = FAKE_BASE;
        api.title_image_size = TITLE_IMAGE_SIZE;
        api.title_timestamp = timestamp;
        api.mod_id = Utf8::new("indomod");
        api.data_dir = Utf8::new(data_dir);
        api.mod_dir = Utf8::new(mod_dir);
        api.ctx = 1;
        api.log = fake_log;
        api.toast = fake_toast;
        api.config = config_api();
        api.memory = memory_api();
        api.hooks = hooks_api();
        api.detours = detours_api();
        api
    }

    fn c_str(ptr: *const u8) -> String {
        // SAFETY: test pointers are NUL-terminated strings returned by the mod.
        unsafe { CStr::from_ptr(ptr.cast()) }
            .to_string_lossy()
            .into_owned()
    }

    fn c_string(s: &str) -> Vec<u8> {
        let mut v = s.as_bytes().to_vec();
        v.push(0);
        v
    }

    #[test]
    fn entry_hooks_translate_settings_dump_and_shutdown() {
        let root = std::env::temp_dir().join(format!("indomod-pengvin-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data_dir = root.join("data");
        let mod_dir = root.join("mod");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&mod_dir).unwrap();
        let tsv = "0x1234abcd\tLanjutkan\nResume\tLanjutkan2\n";
        std::fs::write(data_dir.join(TSV_FILE), tsv).unwrap();
        let data_str = data_dir.to_string_lossy().into_owned();
        let mod_str = mod_dir.to_string_lossy().into_owned();

        // 1. Wrong title build is refused before any hook is staged.
        let bad_host = build_host_api(&data_str, &mod_str, 0x1111_2222);
        let mut callbacks = ModCallbacks::default();
        assert!(!unsafe { pengvin_mod_entry(&bad_host, &mut callbacks) });
        assert!(CAPTURE.lock().unwrap().as_ref().and_then(|c| c.entry.as_ref()).is_none());

        // 2. Missing dictionary is refused cleanly (and stages no hook).
        let empty_dir = root.join("empty");
        std::fs::create_dir_all(&empty_dir).unwrap();
        let empty_str = empty_dir.to_string_lossy().into_owned();
        let no_tsv_host = build_host_api(&empty_str, &mod_str, TITLE_TIMESTAMP);
        let mut callbacks = ModCallbacks::default();
        assert!(!unsafe { pengvin_mod_entry(&no_tsv_host, &mut callbacks) });
        assert!(CAPTURE.lock().unwrap().as_ref().is_none());

        // 2b. Legacy pre-1.6 host with menu off (original prologue intact): uses stage_entry.
        FAKE_CTEXT_PATCHED.store(false, Ordering::Release);
        *CAPTURE.lock().unwrap() = None;
        let mut legacy_host_api = build_host_api(&data_str, &mod_str, TITLE_TIMESTAMP);
        legacy_host_api.size = std::mem::offset_of!(HostApi, register_command) as u32;
        let legacy_handle = unsafe { Host::from_raw(&legacy_host_api) }.expect("valid legacy host");
        install_lookup_hook(&legacy_handle, FAKE_BASE).unwrap();
        let prologue_cap = CAPTURE.lock().unwrap().clone().unwrap();
        let staged = prologue_cap.entry.expect("stage_entry on legacy original prologue");
        assert_eq!(staged.addr, FAKE_BASE + RVA_TEXT_LOOKUP);
        assert_eq!(staged.expected, PROLOGUE);
        assert!(staged.before.is_some() && staged.after.is_some());
        assert_ne!(staged.gate, 0);
        assert_eq!(unsafe { *(staged.gate as *const u64) }, 1);
        assert!(prologue_cap.detour.is_none());
        assert!(prologue_cap.chained.is_none());

        // 2c. Legacy pre-1.6 host with menu hook present (E9): falls back to install_detour.
        FAKE_CTEXT_PATCHED.store(true, Ordering::Release);
        *CAPTURE.lock().unwrap() = None;
        install_lookup_hook(&legacy_handle, FAKE_BASE).unwrap();
        let legacy_detour_cap = CAPTURE.lock().unwrap().clone().unwrap();
        let legacy_detour = legacy_detour_cap.detour.expect("legacy install_detour");
        assert_eq!(legacy_detour.target, FAKE_BASE + RVA_TEXT_LOOKUP);
        assert!(legacy_detour.expected.is_none());
        assert_eq!(legacy_detour.detour, ctext_get_detour as *const () as usize);
        assert_eq!(
            legacy_detour.original,
            fake_original_ctext as *const () as usize
        );
        assert!(legacy_detour_cap.chained.is_none());

        // 3. Real init on ABI v1.6+ host (PengVIn chains CText::Get via PengVIn/built-in).
        FAKE_CTEXT_PATCHED.store(true, Ordering::Release);
        CHAINED_DETOUR_HANDLE.store(0, Ordering::Release);
        *CAPTURE.lock().unwrap() = None;
        LOGS.lock().unwrap().clear();
        FAKE_ORIG_CALLS.store(0, Ordering::Release);
        *FAKE_CONFIG.lock().unwrap() = FakeConfig {
            next_id: 1,
            bools: Vec::new(),
            buttons: 0,
        };
        let host = build_host_api(&data_str, &mod_str, TITLE_TIMESTAMP);
        let mut callbacks = ModCallbacks::default();
        assert!(unsafe { pengvin_mod_entry(&host, &mut callbacks) });
        let user = callbacks.user;
        assert_ne!(user, 0);

        let cap = CAPTURE.lock().unwrap().clone().unwrap();
        assert!(cap.entry.is_none());
        assert!(cap.detour.is_none());
        let chained = cap.chained.expect("ABI v1.6 detours.install called");
        assert_eq!(chained.target, FAKE_BASE + RVA_TEXT_LOOKUP);
        assert_eq!(chained.expected.as_deref(), Some(PROLOGUE.as_slice()));
        assert_eq!(chained.detour, ctext_get_detour as *const () as usize);
        assert_eq!(chained.original, fake_original_ctext as *const () as usize);
        assert!(chained.enabled);
        assert_eq!(CHAINED_DETOUR_HANDLE.load(Ordering::Acquire), 42);
        assert_eq!(
            ORIGINAL_CTEXT_GET.load(Ordering::Acquire),
            fake_original_ctext as *const () as usize
        );
        let detour_fn: unsafe extern "win64" fn(usize, u32, u32) -> *const u8 =
            unsafe { std::mem::transmute(chained.detour) };

        let patch = cap.patch.expect("stage_patch called");
        assert_eq!(patch.addr, FAKE_BASE + RVA_TEXT_USE);
        assert_eq!(patch.expected, USE_INSN);
        assert_eq!(patch.new[0], 0xE8);
        let rel = i32::from_le_bytes(patch.new[1..5].try_into().unwrap());
        assert_eq!(
            (patch.addr as i64 + 5 + i64::from(rel)) as usize,
            FAKE_STUB
        );

        let stub = cap.stub.expect("alloc_near_stub called");
        assert_eq!(stub.len(), 37);
        assert_eq!(
            &stub[14..22],
            &(translate_from_use_site as *const () as usize as u64).to_le_bytes()
        );

        // 4. Hook 1 chained over the menu hook: hash and Format 2 lookup.
        let resume = c_string("Resume");
        FAKE_ORIG_RETURN.store(resume.as_ptr() as usize, Ordering::Release);
        let out = unsafe { detour_fn(0, 0x1234_ABCD, 0) };
        assert_eq!(c_str(out), "Lanjutkan");
        let out = unsafe { detour_fn(0, 0xDEAD_BEEF, 0) };
        assert_eq!(c_str(out), "Lanjutkan2");

        let unknown = c_string("Unknown");
        FAKE_ORIG_RETURN.store(unknown.as_ptr() as usize, Ordering::Release);
        let out = unsafe { detour_fn(0, 0xDEAD_BEEF, 0) };
        assert_eq!(out, unknown.as_ptr());
        assert_eq!(FAKE_ORIG_CALLS.load(Ordering::Acquire), 3);

        // 5. Hook 2 callback directly.
        let f: unsafe extern "win64" fn(u64, u64) -> u64 = translate_from_use_site;
        let out = unsafe { f(0x1234_ABCD, resume.as_ptr() as u64) };
        assert_eq!(c_str(out as usize as *const u8), "Lanjutkan");
        let out = unsafe { f(0xDEAD_BEEF, resume.as_ptr() as u64) };
        assert_eq!(c_str(out as usize as *const u8), "Lanjutkan2");

        // 6. Live settings: test_prefix, dump_mode, enabled.
        set_setting("test_prefix", true);
        FAKE_ORIG_RETURN.store(unknown.as_ptr() as usize, Ordering::Release);
        let out = unsafe { detour_fn(0, 0xDEAD_BEEF, 0) };
        assert_eq!(c_str(out), "[ID] Unknown");
        set_setting("test_prefix", false);

        set_setting("dump_mode", true);
        let dump_text = c_string("Some English");
        FAKE_ORIG_RETURN.store(dump_text.as_ptr() as usize, Ordering::Release);
        for _ in 0..2 {
            let out = unsafe { detour_fn(0, 0x1111_2222, 0) };
            assert_eq!(out, dump_text.as_ptr());
        }
        let core = CORE.get().expect("core state");
        assert_eq!(core.stats_snapshot().dumped_unique, 1);
        assert_eq!(core.stats_snapshot().translated, 4);
        assert_eq!(core.stats_snapshot().d280_hits, 6);
        assert_eq!(core.stats_snapshot().c3f49e_hits, 2);

        // Flush dump via tick, then check it is inside the mod data dir.
        let tick = callbacks.tick.expect("tick callback");
        unsafe { tick(user, 30, 0.0, true) };
        let dumped = std::fs::read_to_string(data_dir.join(DUMP_FILE)).unwrap();
        assert_eq!(dumped, "0x11112222\tSome English\n");

        // Disabled: both paths pass the original pointer through, and the chain link disables.
        set_setting("enabled", false);
        assert!(!core.enabled());
        assert!(
            !CAPTURE.lock().unwrap().as_ref().unwrap().chained.as_ref().unwrap().enabled
        );
        let hits_before = core.stats_snapshot().d280_hits;
        FAKE_ORIG_RETURN.store(resume.as_ptr() as usize, Ordering::Release);
        let out = unsafe { detour_fn(0, 0x1234_ABCD, 0) };
        assert_eq!(out, resume.as_ptr());
        assert_eq!(core.stats_snapshot().d280_hits, hits_before);
        let out = unsafe { f(0x1234_ABCD, resume.as_ptr() as u64) };
        assert_eq!(out as *const u8, resume.as_ptr());

        // Enabled again: translation and chain link resume.
        set_setting("enabled", true);
        assert!(core.enabled());
        assert!(
            CAPTURE.lock().unwrap().as_ref().unwrap().chained.as_ref().unwrap().enabled
        );
        let out = unsafe { detour_fn(0, 0x1234_ABCD, 0) };
        assert_eq!(c_str(out), "Lanjutkan");

        // 7. Shutdown stops the watcher thread and leaves only mod-owned files.
        let shutdown = callbacks.shutdown.expect("shutdown callback");
        unsafe { shutdown(user) };
        assert!(
            !CAPTURE.lock().unwrap().as_ref().unwrap().chained.as_ref().unwrap().enabled
        );
        let mut names: Vec<String> = std::fs::read_dir(&data_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["dump_en.tsv".to_owned(), TSV_FILE.to_owned()]);
        assert_eq!(std::fs::read_dir(&mod_dir).unwrap().count(), 0);
        let logs = LOGS.lock().unwrap().clone();
        assert!(
            logs.iter()
                .any(|l| l.contains(&format!("IndoMod v{} aktif", env!("CARGO_PKG_VERSION"))))
        );
        assert!(logs.iter().any(|l| l.contains("d280_hits=")));

        let _ = std::fs::remove_dir_all(&root);
    }
}
