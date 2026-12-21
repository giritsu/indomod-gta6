//! ABI v1.4 programs: starting programs, such as a decoder whose output a mod plays.
//!
//! Once the card is open, a program the title started itself would wait on the card as it closes
//! the card's file it inherited, so PengVIn starts programs from a helper that began before the
//! card opened. They run in the title's environment, hold only the descriptors they are given, and
//! are cut off from the network as the title is unless they ask for it with
//! [`ProgramRun::NETWORK`], which only a mod whose `mod.toml` says `network = true` may do.

use std::ffi::c_char;

/// Raw C-ABI v1.4 table for programs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProgramsApi {
    pub ctx: usize,
    /// Starts `run`'s program and fills `started`. 0, or an errno: `EINVAL` for a request it
    /// refuses, `ENOENT` for a program not found, `ENOSYS` with no helper, `EACCES` for the
    /// network asked for by a mod whose `mod.toml` does not say `network = true`, `ENETUNREACH`
    /// for the network when PengVIn has none to give. The descriptors in `started` are the caller's to
    /// close; a program writing to a closed one ends.
    pub run: unsafe extern "C" fn(
        ctx: usize,
        run: *const ProgramRun,
        started: *mut ProgramStarted,
    ) -> i32,
}

impl ProgramsApi {
    /// A table whose calls all refuse with `ENOSYS`; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn run(_: usize, _: *const ProgramRun, _: *mut ProgramStarted) -> i32 {
            ENOSYS
        }
        Self { ctx, run }
    }
}

/// `ENOSYS` on Linux, the one errno this crate answers itself.
const ENOSYS: i32 = 38;

/// A program to start, lent to `ProgramsApi::run` for the call only.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProgramRun {
    /// `size_of::<ProgramRun>()`.
    pub size: u32,
    /// The number of `argv`'s strings: the program, found on `PATH`, then its arguments.
    pub argc: u32,
    pub argv: *const *const c_char,
    /// The program's input, lent for the call, or -1 for none.
    pub input: i32,
    /// Outputs past its errors, at most `ProgramRun::MOST_EXTRA`: descriptors 3 on.
    pub extra: u32,
    /// `ProgramRun::NETWORK`, or 0.
    pub flags: u32,
}

impl ProgramRun {
    /// The `size` of a v1.4 request: the smallest a host accepts, whatever this struct grows to.
    pub const SIZE_V1_4: u32 = 32;
    pub const MOST_EXTRA: u32 = 8;
    /// The program has the network: for a mod whose `mod.toml` says `network = true`.
    pub const NETWORK: u32 = 1;
}

/// A program started: the read ends of its outputs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProgramStarted {
    /// `size_of::<ProgramStarted>()`, set by the caller.
    pub size: u32,
    pub pid: u32,
    pub output: i32,
    pub errors: i32,
    /// The first `ProgramRun::extra` are set.
    pub extra: [i32; 8],
}

impl ProgramStarted {
    /// The `size` of a v1.4 answer: the smallest a host fills, whatever this struct grows to.
    pub const SIZE_V1_4: u32 = 48;
}

/// A program started by [`Programs::start`]: the read ends of its output, errors and extras.
pub struct Started {
    pub pid: u32,
    pub output: std::fs::File,
    pub errors: std::fs::File,
    pub extra: Vec<std::fs::File>,
}

/// Safe handle over [`ProgramsApi`].
#[derive(Clone, Copy)]
pub struct Programs<'a> {
    pub(crate) api: &'a ProgramsApi,
}

impl Programs<'_> {
    /// Starts `argv[0]` with the rest as its arguments, `input` as its input or nothing, `extra`
    /// outputs past its errors, and the network if `network`.
    pub fn start(
        &self,
        argv: &[&str],
        input: Option<std::os::fd::BorrowedFd<'_>>,
        extra: usize,
        network: bool,
    ) -> std::io::Result<Started> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let invalid = std::io::ErrorKind::InvalidInput;
        let args = argv
            .iter()
            .map(|a| std::ffi::CString::new(*a))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| std::io::Error::new(invalid, e))?;
        let pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        let run = ProgramRun {
            size: size_of::<ProgramRun>() as u32,
            argc: pointers.len() as u32,
            argv: pointers.as_ptr(),
            input: input.map_or(-1, |fd| fd.as_raw_fd()),
            extra: u32::try_from(extra).map_err(|e| std::io::Error::new(invalid, e))?,
            flags: if network { ProgramRun::NETWORK } else { 0 },
        };
        let mut started = ProgramStarted {
            size: size_of::<ProgramStarted>() as u32,
            pid: 0,
            output: -1,
            errors: -1,
            extra: [-1; 8],
        };
        // SAFETY: `run` and the strings it points at are live; the host fills `started`.
        let errno = unsafe { (self.api.run)(self.api.ctx, &run, &mut started) };
        if errno != 0 {
            return Err(std::io::Error::from_raw_os_error(errno));
        }
        // SAFETY: on 0 the host hands over these descriptors, open and owned by no one else.
        let own = |fd: i32| std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        Ok(Started {
            pid: started.pid,
            output: own(started.output),
            errors: own(started.errors),
            extra: started.extra[..extra.min(8)]
                .iter()
                .map(|&fd| own(fd))
                .collect(),
        })
    }
}
