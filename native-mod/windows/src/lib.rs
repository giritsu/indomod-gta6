//! IndoMod for Windows (x64 DLL for the Windows launcher).
//!
//! Two hooks and shared dictionary logic, sharing
//! `indomod-core` with the PengVIn `.so`. It only reads/writes its own files next to
//! the DLL (`indomod.ini`, `indonesia.tsv`, `dump_en.tsv`, `indomod.log`) and patches
//! the loaded game image in memory; game files on disk are never modified.

#![cfg(windows)]

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use indomod_core::{Dictionary, ModState};

type Hmodule = *mut c_void;
type Handle = *mut c_void;
type Bool = i32;

const DLL_PROCESS_ATTACH: u32 = 1;
const MEM_COMMIT_RESERVE: u32 = 0x3000;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READ: u32 = 0x20;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;

/// Xbox Series 1.0.2.1 `game_scarlett_master.exe`.
const TITLE_TIMESTAMP: u32 = 0x6AF7_83D4;
const TITLE_IMAGE_SIZE: u32 = 0x0B06_D000;

const RVA_TEXT_LOOKUP: usize = 0x0375_D280;
const PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40];
const RVA_TEXT_USE: usize = 0x00C3_F49E;
const USE_INSN: [u8; 5] = [0x48, 0x8B, 0x7C, 0x24, 0x40];

const PAGE_SIZE: usize = 0x1000;
const STUB1_OFF: usize = 0x00;
const TRAMP_OFF: usize = 0x40;
const STUB2_OFF: usize = 0x80;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> Hmodule;
    fn GetModuleFileNameW(h_module: Hmodule, lp_filename: *mut u16, n_size: u32) -> u32;
    fn VirtualAlloc(
        lp_address: *mut c_void,
        dw_size: usize,
        fl_allocation_type: u32,
        fl_protect: u32,
    ) -> *mut c_void;
    fn VirtualProtect(
        lp_address: *mut c_void,
        dw_size: usize,
        fl_new_protect: u32,
        lpfl_old_protect: *mut u32,
    ) -> Bool;
    fn FlushInstructionCache(
        h_process: Handle,
        lp_base_address: *const c_void,
        dw_size: usize,
    ) -> Bool;
    fn GetCurrentProcess() -> Handle;
    fn Sleep(dw_milliseconds: u32);
}

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static STATE: OnceLock<Arc<ModState>> = OnceLock::new();
static LOG_LOCK: Mutex<()> = Mutex::new(());

fn init_log(dir: &Path) {
    let _ = LOG_PATH.set(dir.join("indomod.log"));
}

fn log(msg: &str) {
    let Some(path) = LOG_PATH.get() else {
        return;
    };
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let line = format!("[IndoMod] {msg}\n");
        let _ = std::io::Write::write_all(&mut file, line.as_bytes());
    }
}

#[derive(Clone, Copy)]
struct Config {
    enabled: bool,
    dump_mode: bool,
    hot_reload: bool,
    test_prefix: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            dump_mode: false,
            hot_reload: true,
            test_prefix: false,
        }
    }
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes" | "aktif"
    )
}

fn load_config(path: &Path) -> Config {
    let mut cfg = Config::default();
    let Ok(text) = std::fs::read_to_string(path) else {
        return cfg;
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim().to_ascii_lowercase().as_str() {
            "enabled" => cfg.enabled = parse_bool(value),
            "dump_mode" => cfg.dump_mode = parse_bool(value),
            "hot_reload" => cfg.hot_reload = parse_bool(value),
            "test_prefix" => cfg.test_prefix = parse_bool(value),
            _ => {}
        }
    }
    cfg
}

fn apply_config(state: &ModState, cfg: Config) {
    state.set_enabled(cfg.enabled);
    state.set_dump_mode(cfg.dump_mode);
    state.set_hot_reload(cfg.hot_reload);
    state.set_test_prefix(cfg.test_prefix);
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

/// Tail-jumped from hook 1's stub after the original lookup returns: Win64 ABI
/// (`rcx` hash, `rdx` English pointer, result in `rax`).
unsafe extern "win64" fn translate_from_lookup(hash: u64, text: u64) -> u64 {
    match catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = STATE.get() else {
            return text;
        };
        state.stats.d280_hits.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `text` is the title's text pointer; null passes through.
        unsafe { state.translate(hash as u32, text as usize as *const u8) as usize as u64 }
    })) {
        Ok(value) => value,
        Err(_) => text,
    }
}

/// Called by hook 2's stub with `rcx` = hash from `[rsi+0x28]`, `rdx` = text from
/// `[rsp+0x40]`; result goes back to `[rsp+0x40]` and `rdi`.
unsafe extern "win64" fn translate_from_use(hash: u64, text: u64) -> u64 {
    match catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = STATE.get() else {
            return text;
        };
        state.stats.c3f49e_hits.fetch_add(1, Ordering::Relaxed);
        // SAFETY: `text` is the title's text pointer; null passes through.
        unsafe { state.translate(hash as u32, text as usize as *const u8) as usize as u64 }
    })) {
        Ok(value) => value,
        Err(_) => text,
    }
}

fn push_u64(code: &mut Vec<u8>, value: u64) {
    code.extend_from_slice(&value.to_le_bytes());
}

fn build_stub1(trampoline: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(41);
    code.push(0x56); // push rsi
    code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x20]); // sub rsp, 0x20
    code.extend_from_slice(&[0x48, 0xB8]); // movabs rax, trampoline
    push_u64(&mut code, trampoline as u64);
    code.extend_from_slice(&[0x89, 0xD6]); // mov esi, edx  (save hash)
    code.extend_from_slice(&[0xFF, 0xD0]); // call rax     (original function)
    code.extend_from_slice(&[0x89, 0xF1]); // mov ecx, esi (hash)
    code.extend_from_slice(&[0x48, 0x89, 0xC2]); // mov rdx, rax (text)
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x20]); // add rsp, 0x20
    code.push(0x5E); // pop rsi
    code.extend_from_slice(&[0x48, 0xB8]); // movabs rax, translate_from_lookup
    push_u64(&mut code, translate_from_lookup as *const () as usize as u64);
    code.extend_from_slice(&[0xFF, 0xE0]); // jmp rax
    code
}

fn build_trampoline(resume: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(21);
    code.extend_from_slice(&PROLOGUE);
    code.extend_from_slice(&[0xFF, 0x25, 0x00, 0x00, 0x00, 0x00]); // jmp qword ptr [rip+0]
    push_u64(&mut code, resume as u64);
    code
}

fn build_stub2() -> Vec<u8> {
    let mut code = Vec::with_capacity(37);
    code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]); // sub rsp, 0x28
    code.extend_from_slice(&[0x8B, 0x4E, 0x28]); // mov ecx, [rsi+0x28]
    code.extend_from_slice(&[0x48, 0x8B, 0x54, 0x24, 0x70]); // mov rdx, [rsp+0x70]
    code.extend_from_slice(&[0x48, 0xB8]); // movabs rax, translate_from_use
    push_u64(&mut code, translate_from_use as *const () as usize as u64);
    code.extend_from_slice(&[0xFF, 0xD0]); // call rax
    code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, 0x70]); // mov [rsp+0x70], rax
    code.extend_from_slice(&[0x48, 0x89, 0xC7]); // mov rdi, rax
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x28]); // add rsp, 0x28
    code.push(0xC3); // ret
    code
}

unsafe fn try_alloc_page(addr: usize) -> Option<usize> {
    // SAFETY: VirtualAlloc with an arbitrary 64K-aligned hint address.
    let page = unsafe {
        VirtualAlloc(
            addr as *mut c_void,
            PAGE_SIZE,
            MEM_COMMIT_RESERVE,
            PAGE_READWRITE,
        )
    };
    (!page.is_null()).then_some(page as usize)
}

fn alloc_near_page(base: usize, image_size: usize) -> Option<usize> {
    if base >= 0x10000 {
        let lo = base.saturating_sub(0x4000_0000);
        let mut addr = (base - 0x10000) & !0xFFFF;
        loop {
            if let Some(page) = unsafe { try_alloc_page(addr) } {
                return Some(page);
            }
            if addr <= lo || addr < 0x10000 {
                break;
            }
            addr -= 0x10000;
        }
    }
    let hi = base.saturating_add(0x4000_0000);
    let mut addr = base
        .saturating_add(image_size)
        .saturating_add(0xFFFF)
        & !0xFFFF;
    while addr != 0 && addr < hi {
        if let Some(page) = unsafe { try_alloc_page(addr) } {
            return Some(page);
        }
        match addr.checked_add(0x10000) {
            Some(next) if next > addr => addr = next,
            _ => break,
        }
    }
    None
}

unsafe fn write_code(addr: usize, bytes: &[u8]) -> Result<(), String> {
    let mut old = 0u32;
    // SAFETY: addr is inside the loaded game image; bytes are a valid patch.
    if unsafe { VirtualProtect(addr as *mut c_void, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old) }
        == 0
    {
        return Err(format!("VirtualProtect target 0x{addr:X} gagal"));
    }
    // SAFETY: the page is writable for `bytes.len()` bytes here.
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) };
    unsafe { FlushInstructionCache(GetCurrentProcess(), addr as *const c_void, bytes.len()) };
    let mut tmp = 0u32;
    let _ = unsafe { VirtualProtect(addr as *mut c_void, bytes.len(), old, &mut tmp) };
    Ok(())
}

fn rel32(from_after: usize, to: usize) -> Result<i32, String> {
    i32::try_from(to as i64 - from_after as i64)
        .map_err(|_| format!("offset rel32 di luar jangkauan: 0x{from_after:X} -> 0x{to:X}"))
}

unsafe fn install_hooks(base: usize) -> Result<(), String> {
    let target1 = base + RVA_TEXT_LOOKUP;
    let target2 = base + RVA_TEXT_USE;

    // SAFETY: verified readable game image bytes.
    let prologue = unsafe { std::slice::from_raw_parts(target1 as *const u8, PROLOGUE.len()) };
    if prologue != PROLOGUE {
        return Err(format!("prolog 0x0375D280 berbeda: {prologue:02X?}"));
    }
    // SAFETY: verified readable game image bytes.
    let insn = unsafe { std::slice::from_raw_parts(target2 as *const u8, USE_INSN.len()) };
    if insn != USE_INSN {
        return Err(format!("instruksi 0x00C3F49E berbeda: {insn:02X?}"));
    }

    let page = alloc_near_page(base, TITLE_IMAGE_SIZE as usize)
        .ok_or_else(|| "gagal alokasi halaman trampoline di dekat image game".to_owned())?;

    let mut image = vec![0xCCu8; PAGE_SIZE];
    for (offset, code) in [
        (STUB1_OFF, build_stub1(page + TRAMP_OFF)),
        (TRAMP_OFF, build_trampoline(target1 + PROLOGUE.len())),
        (STUB2_OFF, build_stub2()),
    ] {
        let end = offset + code.len();
        if end > image.len() {
            return Err("stub tidak muat di halaman trampoline".to_owned());
        }
        image[offset..end].copy_from_slice(&code);
    }
    // SAFETY: `page` is a fresh RW page of PAGE_SIZE bytes.
    unsafe { ptr::copy_nonoverlapping(image.as_ptr(), page as *mut u8, PAGE_SIZE) };
    let mut old = 0u32;
    // SAFETY: page is our allocated page.
    if unsafe { VirtualProtect(page as *mut c_void, PAGE_SIZE, PAGE_EXECUTE_READ, &mut old) } == 0 {
        return Err("VirtualProtect PAGE_EXECUTE_READ pada trampoline gagal".to_owned());
    }
    unsafe { FlushInstructionCache(GetCurrentProcess(), page as *const c_void, PAGE_SIZE) };

    // Patch 1: E9 rel32 90 90 over the 7-byte prologue.
    let jump_rel = rel32(target1 + 5, page)?;
    let mut patch1 = [0u8; 7];
    patch1[0] = 0xE9;
    patch1[1..5].copy_from_slice(&jump_rel.to_le_bytes());
    patch1[5] = 0x90;
    patch1[6] = 0x90;
    // SAFETY: target1 is the verified function entry.
    unsafe { write_code(target1, &patch1)? };

    // Patch 2: E8 rel32 over `mov rdi, [rsp+0x40]` targeting stub 2.
    let call_rel = rel32(target2 + 5, page + STUB2_OFF)?;
    let mut patch2 = [0u8; 5];
    patch2[0] = 0xE8;
    patch2[1..5].copy_from_slice(&call_rel.to_le_bytes());
    // SAFETY: target2 is the verified instruction inside the game image.
    unsafe { write_code(target2, &patch2)? };

    log(&format!(
        "HOOK SUKSES di image base 0x{base:X} (0x0375D280 + 0x00C3F49E)"
    ));
    Ok(())
}

fn worker(dir: PathBuf) {
    init_log(&dir);
    let ini_path = dir.join("indomod.ini");
    let tsv_path = dir.join("indonesia.tsv");
    let dump_path = dir.join("dump_en.tsv");

    let mut cfg = load_config(&ini_path);
    let dict = match Dictionary::from_path(&tsv_path) {
        Ok(dict) => dict,
        Err(e) => {
            log(&format!("gagal memuat indonesia.tsv: {e}"));
            return;
        }
    };
    let (hashes, texts) = dict.counts();
    let state = Arc::new(ModState::new(dict));
    apply_config(&state, cfg);
    if STATE.set(state.clone()).is_err() {
        log("IndoMod sudah diinisialisasi");
        return;
    }
    log(&format!(
        "IndoMod v{} aktif | dir={} | enabled={} dump_mode={} hot_reload={} test_prefix={} | kamus: {} hash + {} teks",
        env!("CARGO_PKG_VERSION"),
        dir.display(),
        cfg.enabled,
        cfg.dump_mode,
        cfg.hot_reload,
        cfg.test_prefix,
        hashes,
        texts
    ));

    let module_name: Vec<u16> = "game_scarlett_master.exe"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut waited = 0u32;
    let module = loop {
        // SAFETY: NUL-terminated UTF-16 module name.
        let handle = unsafe { GetModuleHandleW(module_name.as_ptr()) };
        if !handle.is_null() {
            break handle;
        }
        if waited >= 120_000 {
            log("Timeout: image game_scarlett_master.exe tidak ditemukan.");
            return;
        }
        // SAFETY: plain Sleep call.
        unsafe { Sleep(50) };
        waited += 50;
    };
    let base = module as usize;

    // SAFETY: `base` is the loaded game module; headers are readable.
    let check = unsafe {
        let mz = ptr::read_unaligned(base as *const u16);
        if mz != 0x5A4D {
            Err("PE header game tidak valid".to_owned())
        } else {
            let lfanew = ptr::read_unaligned((base + 0x3C) as *const u32) as usize;
            if lfanew == 0 || lfanew > 0x1000_0000 {
                Err("PE e_lfanew tidak valid".to_owned())
            } else {
                let nt = base + lfanew;
                let signature = ptr::read_unaligned(nt as *const u32);
                if signature != 0x0000_4550 {
                    Err("PE signature game tidak valid".to_owned())
                } else {
                    let timestamp = ptr::read_unaligned((nt + 8) as *const u32);
                    let size_of_image = ptr::read_unaligned((nt + 0x50) as *const u32);
                    if timestamp != TITLE_TIMESTAMP || size_of_image != TITLE_IMAGE_SIZE {
                        Err(format!(
                            "build game tidak cocok: PE timestamp 0x{timestamp:08X} (butuh 0x{TITLE_TIMESTAMP:08X}), image 0x{size_of_image:08X} (butuh 0x{TITLE_IMAGE_SIZE:08X})"
                        ))
                    } else {
                        Ok(())
                    }
                }
            }
        }
    };
    if let Err(why) = check {
        log(&why);
        return;
    }
    // SAFETY: build verified above.
    if let Err(why) = unsafe { install_hooks(base) } {
        log(&why);
        return;
    }

    let mut seen_ini = file_stamp(&ini_path);
    let mut seen_tsv = file_stamp(&tsv_path);
    let mut last_stats = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let ini_stamp = file_stamp(&ini_path);
        if ini_stamp != seen_ini {
            seen_ini = ini_stamp;
            cfg = load_config(&ini_path);
            apply_config(&state, cfg);
            log(&format!(
                "!Hot-reload indomod.ini | enabled={} dump_mode={} test_prefix={} hot_reload={}",
                cfg.enabled, cfg.dump_mode, cfg.test_prefix, cfg.hot_reload
            ));
        }
        let tsv_stamp = file_stamp(&tsv_path);
        if tsv_stamp != seen_tsv {
            seen_tsv = tsv_stamp;
            if cfg.hot_reload {
                match state.reload_from_path(&tsv_path) {
                    Ok((hashes, texts)) => log(&format!(
                        "Hot-reload indonesia.tsv OK ({hashes} hash + {texts} teks)"
                    )),
                    Err(e) => log(&format!("Gagal memuat ulang indonesia.tsv: {e}")),
                }
            }
        }
        if state.has_pending_dump() {
            if let Err(e) = state.flush_dump(&dump_path) {
                log(&format!("gagal menulis dump_en.tsv: {e}"));
            }
        }
        if last_stats.elapsed() >= Duration::from_secs(5) {
            last_stats = Instant::now();
            let s = state.stats_snapshot();
            log(&format!(
                "Stats | d280_hits={} c3f49e_hits={} translated={} dumped_unique={}",
                s.d280_hits, s.c3f49e_hits, s.translated, s.dumped_unique
            ));
        }
    }
}

fn dll_dir(module: Hmodule) -> PathBuf {
    let mut buf = vec![0u16; 32_768];
    // SAFETY: valid buffer and module handle from DllMain.
    let len = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    }
    buf.truncate(len);
    let path = PathBuf::from(OsString::from_wide(&buf));
    path.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Entry point called by the Windows loader (`dllcrt`/MSVC CRT).
///
/// # Safety
/// Called by the OS loader with its standard arguments.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: Hmodule, reason: u32, _reserved: *mut c_void) -> Bool {
    if reason == DLL_PROCESS_ATTACH {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let dir = dll_dir(module);
            let _ = std::thread::Builder::new()
                .name("indomod-worker".to_owned())
                .spawn(move || {
                    let _ = catch_unwind(AssertUnwindSafe(|| worker(dir)));
                });
        }));
    }
    1
}
