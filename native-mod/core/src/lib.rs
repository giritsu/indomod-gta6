//! Shared dictionary, translation, config and dump state for IndoMod.
//!
//! Used by both shells: `indomod-pengvin` (Linux `.so` for PengVIn) and
//! `indomod-windows` (Windows DLL for the Windows launcher). This crate never touches
//! the game directory: it only reads the paths its caller hands it and keeps returned
//! string pointers alive for the life of the process.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Maximum bytes read when measuring a title text pointer.
pub const MAX_TEXT_LEN: usize = 0x2000;

/// Prefix added to untranslated text when the test-prefix option is on.
pub const TEST_PREFIX: &str = "[ID] ";

/// Parses a Format 1 key (`0x` + 1..=8 hex digits) into a 32-bit hash.
///
/// Anything else is a Format 2 English key.
pub fn parse_hash_key(key: &str) -> Option<u32> {
    let rest = key
        .strip_prefix("0x")
        .or_else(|| key.strip_prefix("0X"))?;
    if rest.is_empty() || rest.len() > 8 || !rest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(rest, 16).ok()
}

fn c_string(value: &str) -> Option<Box<[u8]>> {
    if value.as_bytes().contains(&0) {
        return None;
    }
    let mut buf = Vec::with_capacity(value.len() + 1);
    buf.extend_from_slice(value.as_bytes());
    buf.push(0);
    Some(buf.into_boxed_slice())
}

/// One loaded `indonesia.tsv`.
pub struct Dictionary {
    hashes: HashMap<u32, Box<[u8]>>,
    texts: HashMap<String, Box<[u8]>>,
    prefixed: Mutex<HashMap<String, Box<[u8]>>>,
}

impl Dictionary {
    /// Parses the TSV bytes: UTF-8 (optional BOM), `#` comments, CRLF/LF, first TAB splits
    /// key and value; trailing `\r` is stripped. Values are stored NUL-terminated.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        let text =
            std::str::from_utf8(bytes).map_err(|e| format!("bukan UTF-8 valid: {e}"))?;
        let lines = text.as_bytes().iter().filter(|&&b| b == b'\n').count();
        let mut hashes = HashMap::with_capacity(lines);
        let mut texts = HashMap::with_capacity(128);
        for raw_line in text.split('\n') {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('\t') else {
                continue;
            };
            let Some(buf) = c_string(value) else {
                continue;
            };
            if let Some(hash) = parse_hash_key(key) {
                hashes.insert(hash, buf);
            } else {
                texts.insert(key.to_owned(), buf);
            }
        }
        Ok(Self {
            hashes,
            texts,
            prefixed: Mutex::new(HashMap::new()),
        })
    }

    pub fn from_path(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("gagal membaca {}: {e}", path.display()))?;
        Self::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// `(hash entries, Format 2 text entries)`.
    pub fn counts(&self) -> (usize, usize) {
        (self.hashes.len(), self.texts.len())
    }

    pub fn contains_hash(&self, hash: u32) -> bool {
        self.hashes.contains_key(&hash)
    }

    /// Returns a NUL-terminated C string pointer, or `None` when there is no translation.
    ///
    /// Format 1 (hash) wins over Format 2 (exact English text).
    pub fn lookup(&self, hash: u32, english: &str) -> Option<*const u8> {
        if let Some(value) = self.hashes.get(&hash) {
            return Some(value.as_ptr());
        }
        if let Some(value) = self.texts.get(english) {
            return Some(value.as_ptr());
        }
        None
    }

    /// Cached `"[ID] " + english` C string for the test-prefix mode; returns `None` when
    /// the text already starts with the prefix.
    pub fn prefixed(&self, english: &str) -> Option<*const u8> {
        if english.starts_with(TEST_PREFIX) {
            return None;
        }
        let mut prefixed = self.prefixed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(value) = prefixed.get(english) {
            return Some(value.as_ptr());
        }
        let mut buf = Vec::with_capacity(TEST_PREFIX.len() + english.len() + 1);
        buf.extend_from_slice(TEST_PREFIX.as_bytes());
        buf.extend_from_slice(english.as_bytes());
        buf.push(0);
        let boxed = buf.into_boxed_slice();
        let ptr = boxed.as_ptr();
        prefixed.insert(english.to_owned(), boxed);
        Some(ptr)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsSnapshot {
    pub d280_hits: u64,
    pub c3f49e_hits: u64,
    pub translated: u64,
    pub dumped_unique: u64,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub d280_hits: AtomicU64,
    pub c3f49e_hits: AtomicU64,
    pub translated: AtomicU64,
    pub dumped_unique: AtomicU64,
}

impl Stats {
    pub fn snapshot(&self) -> StatsSnapshot {
        StatsSnapshot {
            d280_hits: self.d280_hits.load(Ordering::Relaxed),
            c3f49e_hits: self.c3f49e_hits.load(Ordering::Relaxed),
            translated: self.translated.load(Ordering::Relaxed),
            dumped_unique: self.dumped_unique.load(Ordering::Relaxed),
        }
    }
}

#[derive(Default)]
struct Dump {
    seen: HashSet<(u32, String)>,
    pending: String,
    pending_lines: usize,
}

/// Shared runtime state: the current dictionary, retired dictionaries (so pointers
/// handed to the title stay valid across reloads), switches, stats and dump queue.
pub struct ModState {
    dict: RwLock<Arc<Dictionary>>,
    retired: Mutex<Vec<Arc<Dictionary>>>,
    enabled: AtomicBool,
    dump_mode: AtomicBool,
    test_prefix: AtomicBool,
    hot_reload: AtomicBool,
    pub stats: Stats,
    dump: Mutex<Dump>,
}

impl ModState {
    pub fn new(dict: Dictionary) -> Self {
        Self {
            dict: RwLock::new(Arc::new(dict)),
            retired: Mutex::new(Vec::new()),
            enabled: AtomicBool::new(true),
            dump_mode: AtomicBool::new(false),
            test_prefix: AtomicBool::new(false),
            hot_reload: AtomicBool::new(true),
            stats: Stats::default(),
            dump: Mutex::new(Dump::default()),
        }
    }

    pub fn set_enabled(&self, value: bool) {
        self.enabled.store(value, Ordering::Release);
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn set_dump_mode(&self, value: bool) {
        self.dump_mode.store(value, Ordering::Release);
    }

    pub fn set_test_prefix(&self, value: bool) {
        self.test_prefix.store(value, Ordering::Release);
    }

    pub fn set_hot_reload(&self, value: bool) {
        self.hot_reload.store(value, Ordering::Release);
    }

    pub fn hot_reload_enabled(&self) -> bool {
        self.hot_reload.load(Ordering::Acquire)
    }

    pub fn counts(&self) -> (usize, usize) {
        self.current().counts()
    }

    pub fn stats_snapshot(&self) -> StatsSnapshot {
        self.stats.snapshot()
    }

    fn current(&self) -> Arc<Dictionary> {
        self.dict
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Loads a new dictionary from `path` and swaps it in. The previous dictionary is
    /// retained (never dropped) so title pointers into its strings remain valid.
    pub fn reload_from_path(&self, path: &Path) -> Result<(usize, usize), String> {
        let dict = Dictionary::from_path(path)?;
        let counts = dict.counts();
        let new = Arc::new(dict);
        let old = {
            let mut guard = self.dict.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *guard, new)
        };
        self.retired
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(old);
        Ok(counts)
    }

    /// Translation routine: passthrough when off, null or
    /// empty text; validate a NUL-terminated UTF-8 title string up to 0x2000 bytes;
    /// dump unknown English when enabled; hash lookup, Format 2 lookup, optional prefix.
    ///
    /// # Safety
    /// `text` must be null or a readable NUL-terminated string (the title's text pointer).
    pub unsafe fn translate(&self, hash: u32, text: *const u8) -> *const u8 {
        if text.is_null() || !self.enabled.load(Ordering::Acquire) {
            return text;
        }
        // SAFETY: `text` is a title string pointer, read with the 0x2000 cap.
        // The returned reference is only used inside this call.
        let Some(english) = (unsafe { read_cstr(text) }) else {
            return text;
        };
        if english.is_empty() {
            return text;
        }
        // Hold the read lock for the lookup only; the dictionary itself is never freed
        // (replaced dictionaries are retained in `retired`), so returned pointers stay valid.
        let guard = self.dict.read().unwrap_or_else(|e| e.into_inner());
        let dict: &Dictionary = &guard;
        if self.dump_mode.load(Ordering::Relaxed) && hash != 0 && !dict.contains_hash(hash) {
            self.record_dump(hash, english);
        }
        if let Some(ptr) = dict.lookup(hash, english) {
            self.stats.translated.fetch_add(1, Ordering::Relaxed);
            return ptr;
        }
        if self.test_prefix.load(Ordering::Relaxed)
            && let Some(ptr) = dict.prefixed(english)
        {
            return ptr;
        }
        text
    }

    fn record_dump(&self, hash: u32, english: &str) {
        let mut dump = self.dump.lock().unwrap_or_else(|e| e.into_inner());
        if dump.seen.insert((hash, english.to_owned())) {
            self.stats.dumped_unique.fetch_add(1, Ordering::Relaxed);
            let _ = writeln!(dump.pending, "0x{hash:08X}\t{english}");
            dump.pending_lines += 1;
        }
    }

    pub fn has_pending_dump(&self) -> bool {
        !self
            .dump
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .is_empty()
    }

    /// Appends queued `0xHHHHHHHH\tEnglish` lines to `path` (the mod's own `dump_en.tsv`).
    pub fn flush_dump(&self, path: &Path) -> std::io::Result<usize> {
        let (bytes, lines) = {
            let mut dump = self.dump.lock().unwrap_or_else(|e| e.into_inner());
            if dump.pending.is_empty() {
                return Ok(0);
            }
            let lines = std::mem::take(&mut dump.pending_lines);
            (std::mem::take(&mut dump.pending), lines)
        };
        let result = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(bytes.as_bytes()));
        match result {
            Ok(()) => Ok(lines),
            Err(e) => {
                let mut dump = self.dump.lock().unwrap_or_else(|e| e.into_inner());
                let mut restored = bytes;
                restored.push_str(&dump.pending);
                dump.pending = restored;
                dump.pending_lines += lines;
                Err(e)
            }
        }
    }
}

/// Reads a NUL-terminated UTF-8 string, capped at [`MAX_TEXT_LEN`] bytes.
///
/// # Safety
/// `ptr` must be readable up to the first NUL or `MAX_TEXT_LEN` bytes.
unsafe fn read_cstr(ptr: *const u8) -> Option<&'static str> {
    let mut len = 0usize;
    while len < MAX_TEXT_LEN {
        // SAFETY: caller guarantees readability up to the NUL / cap.
        if unsafe { *ptr.add(len) } == 0 {
            // SAFETY: bytes 0..len are readable; only used for the duration of the call.
            let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
            return std::str::from_utf8(bytes).ok();
        }
        len += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    fn cstr_bytes(s: &str) -> Vec<u8> {
        let mut v = s.as_bytes().to_vec();
        v.push(0);
        v
    }

    fn read_c(ptr: *const u8) -> String {
        // SAFETY: test pointers always come from NUL-terminated buffers.
        unsafe { CStr::from_ptr(ptr.cast()) }
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn hash_keys_parse_format() {
        assert_eq!(parse_hash_key("0x1234abcd"), Some(0x1234_ABCD));
        assert_eq!(parse_hash_key("0X1"), Some(1));
        assert_eq!(parse_hash_key("0x"), None);
        assert_eq!(parse_hash_key("0x123456789"), None);
        assert_eq!(parse_hash_key("1234"), None);
        assert_eq!(parse_hash_key("0xZZ"), None);
    }

    #[test]
    fn tsv_parsing_and_lookup_modes() {
        let mut tsv = Vec::new();
        tsv.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        tsv.extend_from_slice(
            b"# komentar\r\n0x1234abcd\tLanjutkan\r\nResume\tLanjutkan2\r\nno-tab-line\r\n0xNOTHEX\tFallback\r\n",
        );
        let dict = Dictionary::parse(&tsv).unwrap();
        assert_eq!(dict.counts(), (1, 2));
        assert!(dict.contains_hash(0x1234_ABCD));

        let hash_ptr = dict.lookup(0x1234_ABCD, "Ignored").unwrap();
        assert_eq!(read_c(hash_ptr), "Lanjutkan");
        // Format 1 wins even when the English text is also mapped.
        let win = dict.lookup(0x1234_ABCD, "Resume").unwrap();
        assert_eq!(read_c(win), "Lanjutkan");

        let text_ptr = dict.lookup(0xDEAD_BEEF, "Resume").unwrap();
        assert_eq!(read_c(text_ptr), "Lanjutkan2");
        let literal_ptr = dict.lookup(0, "0xNOTHEX").unwrap();
        assert_eq!(read_c(literal_ptr), "Fallback");
        assert!(dict.lookup(0, "Unknown").is_none());
    }

    #[test]
    fn translate_handles_passthrough_prefix_dump_and_reload() {
        let dir = std::env::temp_dir().join(format!("indomod-core-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let tsv1 = dir.join("a.tsv");
        let tsv2 = dir.join("b.tsv");
        fs::write(&tsv1, "0x00000001\tSatu\nResume\tLanjutkan2\n").unwrap();
        fs::write(&tsv2, "0x00000001\tSatuBaru\n").unwrap();

        let state = ModState::new(Dictionary::from_path(&tsv1).unwrap());
        let text = cstr_bytes("Resume");
        let text_ptr = text.as_ptr();

        // Hash translation.
        let mut out = unsafe { state.translate(1, text_ptr) };
        assert_eq!(read_c(out), "Satu");
        // Format 2 translation.
        out = unsafe { state.translate(0xDEAD_BEEF, text_ptr) };
        assert_eq!(read_c(out), "Lanjutkan2");
        // Null and unknown passthrough.
        assert_eq!(unsafe { state.translate(1, std::ptr::null()) }, std::ptr::null());
        let unknown = cstr_bytes("Unknown");
        assert_eq!(
            unsafe { state.translate(0xDEAD_BEEF, unknown.as_ptr()) },
            unknown.as_ptr()
        );
        let empty = cstr_bytes("");
        assert_eq!(
            unsafe { state.translate(1, empty.as_ptr()) },
            empty.as_ptr()
        );

        // Disabled passthrough.
        state.set_enabled(false);
        assert_eq!(unsafe { state.translate(1, text_ptr) }, text_ptr);
        state.set_enabled(true);

        // test_prefix caches and does not double-prefix.
        state.set_test_prefix(true);
        let prefixed = unsafe { state.translate(0xDEAD_BEEF, unknown.as_ptr()) };
        assert_eq!(read_c(prefixed), "[ID] Unknown");
        assert_eq!(unsafe { state.translate(0xDEAD_BEEF, unknown.as_ptr()) }, prefixed);
        let already = cstr_bytes("[ID] Unknown");
        assert_eq!(
            unsafe { state.translate(0xDEAD_BEEF, already.as_ptr()) },
            already.as_ptr()
        );
        state.set_test_prefix(false);

        // dump_mode deduplicates and flushes to the caller-provided path.
        state.set_dump_mode(true);
        let unknown2 = cstr_bytes("Need Dump");
        let _ = unsafe { state.translate(0x1111_2222, unknown2.as_ptr()) };
        let _ = unsafe { state.translate(0x1111_2222, unknown2.as_ptr()) };
        assert_eq!(state.stats_snapshot().dumped_unique, 1);
        let dump = dir.join("dump_en.tsv");
        assert_eq!(state.flush_dump(&dump).unwrap(), 1);
        assert_eq!(
            fs::read_to_string(&dump).unwrap(),
            "0x11112222\tNeed Dump\n"
        );
        assert_eq!(state.flush_dump(&dump).unwrap(), 0);

        // Reload swaps the dictionary but keeps old pointers alive.
        let old_small = cstr_bytes("Satu");
        let old_ptr = unsafe { state.translate(1, old_small.as_ptr()) };
        assert_eq!(read_c(old_ptr), "Satu");
        assert_eq!(state.reload_from_path(&tsv2).unwrap(), (1, 0));
        assert_eq!(read_c(old_ptr), "Satu");
        let new_ptr = unsafe { state.translate(1, old_small.as_ptr()) };
        assert_eq!(read_c(new_ptr), "SatuBaru");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_tsv_loads_when_present() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../indonesia.tsv");
        if !path.is_file() {
            return;
        }
        let dict = Dictionary::from_path(&path).unwrap();
        let (hashes, texts) = dict.counts();
        assert!(hashes > 100_000, "hash entries: {hashes}");
        assert!(texts >= 1, "text entries: {texts}");
    }
}
