//! ABI v1.6 host network: a listener on the machine's own loopback and HTTPS GETs, outside the
//! title's network.

/// Raw C-ABI v1.6 table for the host network.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostNetApi {
    pub ctx: usize,
    /// A TCP socket listening on the machine's 127.0.0.1:`port`: the descriptor, or `-errno`
    /// (`EACCES` without `network = true` in `mod.toml`, `EADDRINUSE`, `EINVAL`, `ENOSYS`).
    pub listen_host_loopback:
        unsafe extern "C" fn(ctx: usize, port: u16, backlog: u32, out_port: *mut u16) -> i32,
}

/// `ENOSYS` on Linux.
const ENOSYS: i32 = 38;

impl HostNetApi {
    /// A table whose calls all refuse with `-ENOSYS`; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn listen_host_loopback(_: usize, _: u16, _: u32, _: *mut u16) -> i32 {
            -ENOSYS
        }
        Self { ctx, listen_host_loopback }
    }
}

/// [`HttpAnswer::flags`]: the body was longer than the request's cap and is cut there.
pub const HTTP_TRUNCATED: u32 = 1 << 0;
/// The most body bytes a request may keep.
pub const HTTP_MOST_BODY: u64 = 16 << 20;
/// The longest a request may take.
pub const HTTP_MOST_TIMEOUT_MS: u32 = 120_000;
/// The most requests one mod may have waiting.
pub const HTTP_MOST_WAITING: u32 = 16;

/// What a GET came to; laid out as `pengvin_http_answer_t`. Lent for the `done` call only.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HttpAnswer {
    /// 0, or `-errno`.
    pub error: i32,
    /// The last HTTP status received, redirects followed; 0 when `error` is not.
    pub status: u32,
    /// `HTTP_*` flags.
    pub flags: u32,
    pub reserved: u32,
    pub body: *const u8,
    pub len: u64,
}

pub type HttpDoneFn = unsafe extern "C" fn(user: usize, handle: i64, answer: *const HttpAnswer);

/// One GET; laid out as `pengvin_http_get_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HttpGet {
    /// `size_of::<HttpGet>()`.
    pub size: u32,
    pub timeout_ms: u32,
    /// 0: `timeout_ms`.
    pub connect_timeout_ms: u32,
    pub reserved: u32,
    pub url: crate::Utf8,
    pub headers: crate::Utf8,
    pub body_cap: u64,
    pub done: Option<HttpDoneFn>,
    pub user: usize,
}

/// Raw C-ABI v1.6 table: HTTPS GETs made outside the title's network.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HttpApi {
    pub ctx: usize,
    /// Starts a GET: its handle (above 0), or `-errno`. See the C header.
    pub get: unsafe extern "C" fn(ctx: usize, request: *const HttpGet) -> i64,
    /// Cancels a GET: its `done` is not called after this returns.
    pub cancel: unsafe extern "C" fn(ctx: usize, handle: i64),
}

impl HttpApi {
    /// A table whose calls all refuse with `-ENOSYS`; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn get(_: usize, _: *const HttpGet) -> i64 {
            -i64::from(ENOSYS)
        }
        unsafe extern "C" fn cancel(_: usize, _: i64) {}
        Self { ctx, get, cancel }
    }
}
