#![allow(non_camel_case_types, dead_code)]

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::ptr;

use anyhow::{Result, bail};

pub const MPV_FORMAT_NONE: c_int = 0;
pub const MPV_FORMAT_STRING: c_int = 1;
pub const MPV_FORMAT_OSD_STRING: c_int = 2;
pub const MPV_FORMAT_FLAG: c_int = 3;
pub const MPV_FORMAT_INT64: c_int = 4;
pub const MPV_FORMAT_DOUBLE: c_int = 5;

pub const MPV_EVENT_NONE: c_int = 0;
pub const MPV_EVENT_SHUTDOWN: c_int = 1;
pub const MPV_EVENT_LOG_MESSAGE: c_int = 2;
pub const MPV_EVENT_START_FILE: c_int = 6;
pub const MPV_EVENT_END_FILE: c_int = 7;
pub const MPV_EVENT_FILE_LOADED: c_int = 8;
pub const MPV_EVENT_VIDEO_RECONFIG: c_int = 17;
pub const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

pub const MPV_END_FILE_REASON_EOF: c_int = 0;
pub const MPV_END_FILE_REASON_STOP: c_int = 2;
pub const MPV_END_FILE_REASON_QUIT: c_int = 3;
pub const MPV_END_FILE_REASON_ERROR: c_int = 4;

pub const MPV_RENDER_PARAM_INVALID: c_int = 0;
pub const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
pub const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
pub const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
pub const MPV_RENDER_PARAM_WL_DISPLAY: c_int = 9;
pub const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
pub const MPV_RENDER_PARAM_SKIP_RENDERING: c_int = 13;
pub const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
pub const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
pub const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
pub const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

#[repr(C)]
pub struct mpv_opengl_init_params {
    pub get_proc_address:
        Option<unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char) -> *mut c_void>,
    pub get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
pub struct mpv_opengl_fbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

pub const MPV_RENDER_UPDATE_FRAME: u64 = 1 << 0;

#[repr(C)]
pub struct mpv_handle {
    _private: [u8; 0],
}

#[repr(C)]
pub struct mpv_render_context {
    _private: [u8; 0],
}

#[repr(C)]
pub struct mpv_event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_property {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_end_file {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

#[repr(C)]
pub struct mpv_render_param {
    pub param_type: c_int,
    pub data: *mut c_void,
}

pub type mpv_render_update_fn = Option<unsafe extern "C" fn(cb_ctx: *mut c_void)>;

unsafe extern "C" {
    fn setlocale(category: c_int, locale: *const c_char) -> *const c_char;
}

#[link(name = "mpv")]
unsafe extern "C" {
    pub fn mpv_error_string(error: c_int) -> *const c_char;
    pub fn mpv_free(data: *mut c_void);
    pub fn mpv_create() -> *mut mpv_handle;
    pub fn mpv_initialize(ctx: *mut mpv_handle) -> c_int;
    pub fn mpv_terminate_destroy(ctx: *mut mpv_handle);
    pub fn mpv_set_option_string(
        ctx: *mut mpv_handle,
        name: *const c_char,
        data: *const c_char,
    ) -> c_int;
    pub fn mpv_command(ctx: *mut mpv_handle, args: *const *const c_char) -> c_int;
    pub fn mpv_set_property(
        ctx: *mut mpv_handle,
        name: *const c_char,
        format: c_int,
        data: *mut c_void,
    ) -> c_int;
    pub fn mpv_set_property_string(
        ctx: *mut mpv_handle,
        name: *const c_char,
        data: *const c_char,
    ) -> c_int;
    pub fn mpv_get_property(
        ctx: *mut mpv_handle,
        name: *const c_char,
        format: c_int,
        data: *mut c_void,
    ) -> c_int;
    pub fn mpv_observe_property(
        mpv: *mut mpv_handle,
        reply_userdata: u64,
        name: *const c_char,
        format: c_int,
    ) -> c_int;
    pub fn mpv_wait_event(ctx: *mut mpv_handle, timeout: c_double) -> *mut mpv_event;
    pub fn mpv_wakeup(ctx: *mut mpv_handle);

    pub fn mpv_render_context_create(
        res: *mut *mut mpv_render_context,
        mpv: *mut mpv_handle,
        params: *mut mpv_render_param,
    ) -> c_int;
    pub fn mpv_render_context_set_update_callback(
        ctx: *mut mpv_render_context,
        callback: mpv_render_update_fn,
        callback_ctx: *mut c_void,
    );
    pub fn mpv_render_context_update(ctx: *mut mpv_render_context) -> u64;
    pub fn mpv_render_context_render(
        ctx: *mut mpv_render_context,
        params: *mut mpv_render_param,
    ) -> c_int;
    pub fn mpv_render_context_free(ctx: *mut mpv_render_context);
}

/// Required by libmpv before `mpv_create()` on locales like `uk_UA.UTF-8` or `ru_RU.UTF-8`.
pub fn ensure_lc_numeric_c() {
    const LC_NUMERIC: c_int = 1;
    unsafe {
        setlocale(LC_NUMERIC, c"C".as_ptr());
    }
}

pub fn check_mpv_err(code: c_int, ctx: &str) -> Result<()> {
    if code >= 0 {
        return Ok(());
    }
    let msg = unsafe {
        let p = mpv_error_string(code);
        if p.is_null() {
            format!("error code {code}")
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    };
    bail!("{ctx}: {msg} ({code})")
}

/// Thread-safe handle wrapper (`mpv_handle` is thread-safe per mpv client.h).
pub struct MpvHandle {
    ptr: *mut mpv_handle,
}

unsafe impl Send for MpvHandle {}
unsafe impl Sync for MpvHandle {}

impl MpvHandle {
    pub fn create() -> Result<Self> {
        ensure_lc_numeric_c();
        let ptr = unsafe { mpv_create() };
        if ptr.is_null() {
            bail!("mpv_create() returned null");
        }
        Ok(Self { ptr })
    }

    pub fn as_raw(&self) -> *mut mpv_handle {
        self.ptr
    }

    pub fn set_option_str(&self, name: &str, val: &str) -> Result<()> {
        let cname = CString::new(name)?;
        let cval = CString::new(val)?;
        let rc = unsafe { mpv_set_option_string(self.ptr, cname.as_ptr(), cval.as_ptr()) };
        check_mpv_err(rc, name)
    }

    pub fn initialize(&self) -> Result<()> {
        let rc = unsafe { mpv_initialize(self.ptr) };
        check_mpv_err(rc, "mpv_initialize")
    }

    pub fn set_property_str(&self, name: &str, val: &str) -> Result<()> {
        let cname = CString::new(name)?;
        let cval = CString::new(val)?;
        let rc = unsafe { mpv_set_property_string(self.ptr, cname.as_ptr(), cval.as_ptr()) };
        check_mpv_err(rc, name)
    }

    pub fn set_property_double(&self, name: &str, val: f64) -> Result<()> {
        let cname = CString::new(name)?;
        let mut v = val as c_double;
        let rc = unsafe {
            mpv_set_property(
                self.ptr,
                cname.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut v as *mut c_double).cast(),
            )
        };
        check_mpv_err(rc, name)
    }

    pub fn set_property_flag(&self, name: &str, val: bool) -> Result<()> {
        let cname = CString::new(name)?;
        let mut v: c_int = if val { 1 } else { 0 };
        let rc = unsafe {
            mpv_set_property(
                self.ptr,
                cname.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut v as *mut c_int).cast(),
            )
        };
        check_mpv_err(rc, name)
    }

    pub fn get_property_double(&self, name: &str) -> Option<f64> {
        let cname = CString::new(name).ok()?;
        let mut v: c_double = 0.0;
        let rc = unsafe {
            mpv_get_property(
                self.ptr,
                cname.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut v as *mut c_double).cast(),
            )
        };
        if rc >= 0 { Some(v) } else { None }
    }

    pub fn observe_property(&self, userdata: u64, name: &str, format: c_int) -> Result<()> {
        let cname = CString::new(name)?;
        let rc = unsafe { mpv_observe_property(self.ptr, userdata, cname.as_ptr(), format) };
        check_mpv_err(rc, name)
    }

    pub fn command(&self, args: &[&str]) -> Result<()> {
        let cstrs: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = cstrs.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        let rc = unsafe { mpv_command(self.ptr, ptrs.as_ptr()) };
        check_mpv_err(rc, "mpv_command")
    }

    pub fn wakeup(&self) {
        unsafe { mpv_wakeup(self.ptr) };
    }

    pub fn wait_event(&self, timeout_secs: f64) -> Option<MpvRawEvent> {
        let ev_ptr = unsafe { mpv_wait_event(self.ptr, timeout_secs) };
        if ev_ptr.is_null() {
            return None;
        }
        let ev = unsafe { &*ev_ptr };
        match ev.event_id {
            MPV_EVENT_NONE => None,
            MPV_EVENT_SHUTDOWN => Some(MpvRawEvent::Shutdown),
            MPV_EVENT_FILE_LOADED => Some(MpvRawEvent::FileLoaded),
            MPV_EVENT_VIDEO_RECONFIG => Some(MpvRawEvent::VideoReconfig),
            MPV_EVENT_END_FILE => {
                if ev.data.is_null() {
                    return None;
                }
                let ef = unsafe { &*(ev.data as *const mpv_event_end_file) };
                Some(MpvRawEvent::EndFile {
                    reason: ef.reason,
                    error: ef.error,
                })
            }
            MPV_EVENT_PROPERTY_CHANGE => {
                if ev.data.is_null() {
                    return None;
                }
                let prop = unsafe { &*(ev.data as *const mpv_event_property) };
                let name = if prop.name.is_null() {
                    String::new()
                } else {
                    unsafe { CStr::from_ptr(prop.name) }
                        .to_string_lossy()
                        .into_owned()
                };
                let value = if prop.data.is_null() {
                    MpvPropValue::None
                } else {
                    match prop.format {
                        MPV_FORMAT_DOUBLE => {
                            MpvPropValue::Double(unsafe { *(prop.data as *const c_double) })
                        }
                        MPV_FORMAT_INT64 => {
                            MpvPropValue::Int64(unsafe { *(prop.data as *const i64) })
                        }
                        MPV_FORMAT_FLAG => {
                            MpvPropValue::Flag(unsafe { *(prop.data as *const c_int) } != 0)
                        }
                        MPV_FORMAT_STRING | MPV_FORMAT_OSD_STRING => {
                            let s_ptr = unsafe { *(prop.data as *const *const c_char) };
                            if s_ptr.is_null() {
                                MpvPropValue::None
                            } else {
                                MpvPropValue::String(
                                    unsafe { CStr::from_ptr(s_ptr) }
                                        .to_string_lossy()
                                        .into_owned(),
                                )
                            }
                        }
                        _ => MpvPropValue::None,
                    }
                };
                Some(MpvRawEvent::PropertyChange {
                    userdata: ev.reply_userdata,
                    name,
                    value,
                })
            }
            _ => None,
        }
    }
}

impl Drop for MpvHandle {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { mpv_terminate_destroy(self.ptr) };
            self.ptr = ptr::null_mut();
        }
    }
}

#[derive(Debug)]
pub enum MpvPropValue {
    None,
    Double(f64),
    Int64(i64),
    Flag(bool),
    String(String),
}

#[derive(Debug)]
pub enum MpvRawEvent {
    Shutdown,
    FileLoaded,
    VideoReconfig,
    EndFile { reason: c_int, error: c_int },
    PropertyChange {
        userdata: u64,
        name: String,
        value: MpvPropValue,
    },
}

/// Software render context (`MPV_RENDER_API_TYPE_SW`).
/// Must be dropped STRICTLY before `MpvHandle`.
pub struct MpvSwRenderContext {
    ctx: *mut mpv_render_context,
}

unsafe impl Send for MpvSwRenderContext {}

impl MpvSwRenderContext {
    pub fn create(mpv: &MpvHandle) -> Result<Self> {
        let mut ctx: *mut mpv_render_context = ptr::null_mut();
        let api_sw = c"sw";
        let mut params = [
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: api_sw.as_ptr().cast_mut().cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let rc = unsafe { mpv_render_context_create(&mut ctx, mpv.as_raw(), params.as_mut_ptr()) };
        check_mpv_err(rc, "mpv_render_context_create(sw)")?;
        Ok(Self { ctx })
    }

    pub unsafe fn set_update_callback(&self, cb: mpv_render_update_fn, cb_ctx: *mut c_void) {
        unsafe { mpv_render_context_set_update_callback(self.ctx, cb, cb_ctx) };
    }

    pub fn update(&self) -> u64 {
        unsafe { mpv_render_context_update(self.ctx) }
    }

    pub fn render_rgb0(&self, buf: &mut AlignedRgb0Buffer) -> Result<()> {
        let mut size: [c_int; 2] = [buf.width as c_int, buf.height as c_int];
        let fmt = c"rgb0";
        let mut stride: usize = buf.stride;
        let mut block_target: c_int = 0;

        let mut params = [
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_SW_FORMAT,
                data: fmt.as_ptr().cast_mut().cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride as *mut usize).cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_SW_POINTER,
                data: buf.ptr.cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block_target as *mut c_int).cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let rc = unsafe { mpv_render_context_render(self.ctx, params.as_mut_ptr()) };
        check_mpv_err(rc, "mpv_render_context_render")
    }
}

impl Drop for MpvSwRenderContext {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { mpv_render_context_free(self.ctx) };
            self.ctx = ptr::null_mut();
        }
    }
}

/// Hardware-accelerated OpenGL/GLES render context (`MPV_RENDER_API_TYPE_OPENGL`).
/// Must be dropped STRICTLY before `EGLContext` / `WaylandOverlay` and before `MpvHandle`.
pub struct MpvGlRenderContext {
    ctx: *mut mpv_render_context,
}

unsafe impl Send for MpvGlRenderContext {}

impl MpvGlRenderContext {
    pub fn create(
        mpv: &MpvHandle,
        wl_display: *mut c_void,
        get_proc_address: unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char) -> *mut c_void,
    ) -> Result<Self> {
        let mut ctx: *mut mpv_render_context = ptr::null_mut();
        let api_gl = c"opengl";
        let mut init_params = mpv_opengl_init_params {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: ptr::null_mut(),
        };
        let mut params = [
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: api_gl.as_ptr().cast_mut().cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&mut init_params as *mut mpv_opengl_init_params).cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_WL_DISPLAY,
                data: wl_display,
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if wl_display.is_null() {
            params[2] = mpv_render_param {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            };
        }
        let rc = unsafe { mpv_render_context_create(&mut ctx, mpv.as_raw(), params.as_mut_ptr()) };
        check_mpv_err(rc, "mpv_render_context_create(opengl)")?;
        Ok(Self { ctx })
    }

    pub unsafe fn set_update_callback(&self, cb: mpv_render_update_fn, cb_ctx: *mut c_void) {
        unsafe { mpv_render_context_set_update_callback(self.ctx, cb, cb_ctx) };
    }

    pub fn update(&self) -> u64 {
        unsafe { mpv_render_context_update(self.ctx) }
    }

    pub fn render_fbo(&self, width: i32, height: i32) -> Result<()> {
        let mut fbo = mpv_opengl_fbo {
            fbo: 0,
            w: width.max(2),
            h: height.max(2),
            internal_format: 0,
        };
        let mut flip_y: c_int = 1;
        let mut block_target: c_int = 0;

        let mut params = [
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut fbo as *mut mpv_opengl_fbo).cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut c_int).cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block_target as *mut c_int).cast(),
            },
            mpv_render_param {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        let rc = unsafe { mpv_render_context_render(self.ctx, params.as_mut_ptr()) };
        check_mpv_err(rc, "mpv_render_context_render(opengl)")
    }
}

impl Drop for MpvGlRenderContext {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { mpv_render_context_free(self.ctx) };
            self.ctx = ptr::null_mut();
        }
    }
}

/// 64-byte-aligned pixel surface for fast SIMD scaling inside `libmpv`.
pub struct AlignedRgb0Buffer {
    ptr: *mut u8,
    layout: Layout,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

unsafe impl Send for AlignedRgb0Buffer {}

impl AlignedRgb0Buffer {
    pub fn new(width: usize, height: usize) -> Self {
        let w = width.max(2);
        let h = height.max(2);
        let stride = ((w * 4) + 63) & !63;
        let total = stride * h;
        let layout = Layout::from_size_align(total, 64).expect("valid 64-byte aligned layout");
        let ptr = unsafe { alloc_zeroed(layout) };
        assert!(!ptr.is_null(), "OOM allocating AlignedRgb0Buffer");
        Self {
            ptr,
            layout,
            width: w,
            height: h,
            stride,
        }
    }

    pub fn resize_if_needed(&mut self, width: usize, height: usize) {
        let w = width.max(2);
        let h = height.max(2);
        if self.width == w && self.height == h {
            return;
        }
        *self = Self::new(w, h);
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.stride * self.height) }
    }
}

impl Drop for AlignedRgb0Buffer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { dealloc(self.ptr, self.layout) };
            self.ptr = ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libmpv_creates_initializes_and_creates_sw_render_context_cleanly() {
        let mpv = MpvHandle::create().expect("mpv_create");
        mpv.set_option_str("vo", "libmpv").unwrap();
        mpv.set_option_str("ao", "null").unwrap();
        mpv.set_option_str("terminal", "no").unwrap();
        mpv.initialize().expect("mpv_initialize");

        let rctx = MpvSwRenderContext::create(&mpv).expect("sw render context");
        let mut buf = AlignedRgb0Buffer::new(32, 18);
        assert_eq!(buf.stride % 64, 0);
        // Safe render call even while idle (fills black/zero)
        let _ = rctx.render_rgb0(&mut buf);

        drop(rctx);
        drop(mpv);
    }
}
