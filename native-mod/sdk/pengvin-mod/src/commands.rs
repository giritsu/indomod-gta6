//! ABI v1.5 console commands. The host supplies the mod namespace.

use crate::{Host, Utf8};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Send exactly one UTF-8 reply before the command returns. The host copies it immediately.
pub type ReplyFn = unsafe extern "C" fn(ctx: usize, ok: bool, text: Utf8);

/// The title thread lends the arguments and reply channel for this call only.
pub type CommandFn =
    unsafe extern "C" fn(user: usize, argv: *const Utf8, argc: usize, reply: ReplyFn, ctx: usize);

/// The host copies all strings during registration. On success it owns `user` and calls
/// `release` once on rollback or before shutdown, after any outstanding callback returns.
#[repr(C)]
pub struct CommandDesc {
    pub size: u32,
    pub name: Utf8,
    pub help: Utf8,
    pub arguments: Utf8,
    pub callback: Option<CommandFn>,
    pub user: usize,
    pub release: Option<unsafe extern "C" fn(user: usize)>,
}

impl Host {
    /// Stage `mod.<mod-id>.<name>` during entry. Both components take ASCII letters, digits,
    /// hyphens and underscores. Give a single line of help and a JSON array of argument
    /// descriptions, e.g. `[{"name":"mode","type":"choice","values":["on","off"]}]`.
    ///
    /// The handler runs on the title thread, outside the script tick. Return a string result
    /// or an error message. Commands count as mutations and invalidate benchmark results.
    /// Limits in UTF-8 bytes are 128 for the name, 1024 for help, 16 KiB for the argument
    /// descriptions and 64 KiB for a reply.
    /// Returns false on older hosts, invalid metadata, a duplicate or after entry.
    pub fn register_command<F>(&self, name: &str, help: &str, arguments: &str, handler: F) -> bool
    where
        F: Fn(&[&str]) -> Result<String, String> + Send + Sync + 'static,
    {
        unsafe extern "C" fn invoke<F>(
            user: usize,
            argv: *const Utf8,
            argc: usize,
            reply: ReplyFn,
            ctx: usize,
        ) where
            F: Fn(&[&str]) -> Result<String, String>,
        {
            let result = catch_unwind(AssertUnwindSafe(|| {
                // SAFETY: the host keeps the boxed handler and its argument views live for the call.
                let handler = unsafe { &*(user as *const F) };
                let args = if argc == 0 {
                    &[]
                } else {
                    unsafe { std::slice::from_raw_parts(argv, argc) }
                };
                let args: Vec<_> = args
                    .iter()
                    .map(|arg| unsafe { arg.text(usize::MAX) }.expect("host sent invalid UTF-8"))
                    .collect();
                handler(&args)
            }))
            .unwrap_or_else(|_| Err("Command panicked".into()));
            let ok = result.is_ok();
            let text = result.unwrap_or_else(|message| message);
            // SAFETY: the host copies the text synchronously.
            unsafe { reply(ctx, ok, Utf8::new(&text)) };
        }

        unsafe extern "C" fn release<F>(user: usize) {
            // SAFETY: exactly one side releases the original Box, after the last invocation.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                drop(unsafe { Box::from_raw(user as *mut F) })
            }));
        }

        let Some(register) = self.raw().register_command else {
            return false;
        };
        let desc = CommandDesc {
            size: size_of::<CommandDesc>() as u32,
            name: Utf8::new(name),
            help: Utf8::new(help),
            arguments: Utf8::new(arguments),
            callback: Some(invoke::<F>),
            user: Box::into_raw(Box::new(handler)) as usize,
            release: Some(release::<F>),
        };
        // SAFETY: descriptor views live until registration returns. A refusal keeps ownership here.
        let accepted = unsafe { register(self.raw().ctx, &desc) };
        if !accepted {
            unsafe { release::<F>(desc.user) };
        }
        accepted
    }
}
