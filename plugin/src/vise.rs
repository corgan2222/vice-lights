//! The part of VISE's plugin interface used here (sdk/include/vise.h, MIT). Only what ABI 1.1 has,
//! so the same file also runs on ViceHook's VISE host.
use std::ffi::c_void;

pub const OK: i32 = 0;
pub const ERR_INVALID_ARG: i32 = 1;
pub const ERR_ABI_MISMATCH: i32 = 2;
pub const ERR_INTERNAL: i32 = 8;
pub const INFO: i32 = 2;
pub const WARN: i32 = 3;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Str {
    pub data: *const u8,
    pub len: usize,
}

impl From<&str> for Str {
    fn from(s: &str) -> Self {
        Self { data: s.as_ptr(), len: s.len() }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Handle {
    pub id: u32,
    pub generation: u32,
}

#[repr(C)]
pub struct NativeCall {
    pub size: u32,
    pub arg_count: u32,
    pub return_count: u32,
    pub flags: u32,
    pub args: [u64; 32],
    pub returns: [u64; 4],
}

pub type Tick = extern "C" fn(*mut c_void, f64);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Host {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub ctx: *mut c_void,
    pub log: extern "C" fn(*mut c_void, i32, Str),
    pub register_tick: extern "C" fn(*mut c_void, Tick, *mut c_void, *mut Handle) -> i32,
    pub unregister_tick: extern "C" fn(*mut c_void, Handle) -> i32,
    pub query_capability: extern "C" fn(*mut c_void, Str, *mut i32) -> i32,
    pub register_ui: *const c_void,
    pub unregister_ui: *const c_void,
    pub invoke_native: extern "C" fn(*mut c_void, u64, *mut NativeCall) -> i32,
    pub invoke_interface: *const c_void,
    pub resolve_native_name: extern "C" fn(*mut c_void, Str, *mut u64) -> i32,
}

/// The table of a host with ABI 1.4 or newer. The functions between are not used here.
#[repr(C)]
pub struct Host4 {
    pub host: Host,
    unused: [*const c_void; 8],
    pub register_hud: extern "C" fn(*mut c_void, Hud, *mut c_void, *mut Handle) -> i32,
    pub unregister_hud: extern "C" fn(*mut c_void, Handle) -> i32,
}

pub type Hud = extern "C" fn(*mut c_void, *const Draw);

#[repr(C)]
pub struct Draw {
    pub size: u32,
    pub ctx: *mut c_void,
    pub width: f32,
    pub height: f32,
    /// x, y, width, height, red, green, blue, alpha, rounding
    pub rect: extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32),
    /// x, y, width, height, red, green, blue, alpha, rounding, thickness
    pub outline: extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32),
    /// from x, y, to x, y, red, green, blue, alpha, thickness
    pub line: extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32),
    /// x, y, text, size, red, green, blue, alpha, alignment
    pub text: extern "C" fn(*mut c_void, f32, f32, Str, f32, f32, f32, f32, f32, i32),
    /// text, size, width, height
    pub measure: extern "C" fn(*mut c_void, Str, f32, *mut f32, *mut f32),
    /// From ABI 1.8: x, y, text, size in pixels, weight, red, green, blue, alpha, alignment
    pub text_px: extern "C" fn(*mut c_void, f32, f32, Str, f32, i32, f32, f32, f32, f32, i32),
    pub measure_px: *const c_void,
    /// From ABI 1.10: x, y, width, height, the first colour, the second colour, 0 for left to right
    pub rect_gradient: extern "C" fn(*mut c_void, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, i32),
}

// The table and its context stay valid until the shutdown returns, and only the tick thread uses them.
unsafe impl Send for Host {}

#[repr(C)]
pub struct Info {
    pub size: u32,
    pub abi_major: u16,
    pub abi_minor: u16,
    pub name: Str,
    pub version: Str,
    pub author: Str,
}

impl Host {
    pub fn say(&self, level: i32, text: &str) {
        (self.log)(self.ctx, level, text.into());
    }

    pub fn has(&self, capability: &str) -> bool {
        let mut there = 0;
        (self.query_capability)(self.ctx, capability.into(), &mut there) == OK && there != 0
    }

    pub fn native(&self, name: &str) -> Option<u64> {
        let mut hash = 0;
        ((self.resolve_native_name)(self.ctx, name.into(), &mut hash) == OK && hash != 0).then_some(hash)
    }

    /// One game function. Only valid on the tick thread. An entity handle takes two cells, in and out.
    pub fn call(&self, hash: u64, args: &[u64]) -> Result<[u64; 4], i32> {
        let mut c = NativeCall {
            size: size_of::<NativeCall>() as u32,
            arg_count: args.len() as u32,
            return_count: 0,
            flags: 0,
            args: [0; 32],
            returns: [0; 4],
        };
        c.args[..args.len()].copy_from_slice(args);
        match (self.invoke_native)(self.ctx, hash, &mut c) {
            OK => Ok(c.returns),
            err => Err(err),
        }
    }
}
