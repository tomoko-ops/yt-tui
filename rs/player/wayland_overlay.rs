#![allow(non_camel_case_types, dead_code)]

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_uint, c_void};
use std::ptr;

use anyhow::{Context, Result, bail};
use wayland_client::protocol::{
    wl_compositor, wl_keyboard, wl_region, wl_registry, wl_seat, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_egl::WlEglSurface;
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

pub type EGLDisplay = *mut c_void;
pub type EGLConfig = *mut c_void;
pub type EGLContext = *mut c_void;
pub type EGLSurface = *mut c_void;
pub type EGLNativeDisplayType = *mut c_void;
pub type EGLNativeWindowType = *mut c_void;
pub type EGLBoolean = c_uint;
pub type EGLint = c_int;
pub type EGLenum = c_uint;

const EGL_FALSE: EGLBoolean = 0;
const EGL_TRUE: EGLBoolean = 1;
const EGL_NONE: EGLint = 0x3038;
const EGL_RED_SIZE: EGLint = 0x3024;
const EGL_GREEN_SIZE: EGLint = 0x3023;
const EGL_BLUE_SIZE: EGLint = 0x3022;
const EGL_ALPHA_SIZE: EGLint = 0x3021;
const EGL_SURFACE_TYPE: EGLint = 0x3033;
const EGL_PBUFFER_BIT: EGLint = 0x0001;
const EGL_WINDOW_BIT: EGLint = 0x0004;
const EGL_RENDERABLE_TYPE: EGLint = 0x3040;
const EGL_OPENGL_ES2_BIT: EGLint = 0x0004;
const EGL_OPENGL_ES_API: EGLenum = 0x30A0;
const EGL_CONTEXT_MAJOR_VERSION: EGLint = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: EGLint = 0x30FB;
const EGL_WIDTH: EGLint = 0x3057;
const EGL_HEIGHT: EGLint = 0x3056;
const EGL_PLATFORM_WAYLAND_KHR: EGLenum = 0x31D8;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetPlatformDisplay(
        platform: EGLenum,
        native_display: *mut c_void,
        attrib_list: *const isize,
    ) -> EGLDisplay;
    fn eglGetDisplay(display_id: EGLNativeDisplayType) -> EGLDisplay;
    fn eglInitialize(dpy: EGLDisplay, major: *mut EGLint, minor: *mut EGLint) -> EGLBoolean;
    fn eglBindAPI(api: EGLenum) -> EGLBoolean;
    fn eglChooseConfig(
        dpy: EGLDisplay,
        attrib_list: *const EGLint,
        configs: *mut EGLConfig,
        config_size: EGLint,
        num_config: *mut EGLint,
    ) -> EGLBoolean;
    fn eglCreateContext(
        dpy: EGLDisplay,
        config: EGLConfig,
        share_context: EGLContext,
        attrib_list: *const EGLint,
    ) -> EGLContext;
    fn eglCreatePbufferSurface(
        dpy: EGLDisplay,
        config: EGLConfig,
        attrib_list: *const EGLint,
    ) -> EGLSurface;
    fn eglCreateWindowSurface(
        dpy: EGLDisplay,
        config: EGLConfig,
        win: EGLNativeWindowType,
        attrib_list: *const EGLint,
    ) -> EGLSurface;
    fn eglMakeCurrent(
        dpy: EGLDisplay,
        draw: EGLSurface,
        read: EGLSurface,
        ctx: EGLContext,
    ) -> EGLBoolean;
    fn eglSwapInterval(dpy: EGLDisplay, interval: EGLint) -> EGLBoolean;
    fn eglSwapBuffers(dpy: EGLDisplay, surface: EGLSurface) -> EGLBoolean;
    fn eglDestroySurface(dpy: EGLDisplay, surface: EGLSurface) -> EGLBoolean;
    fn eglDestroyContext(dpy: EGLDisplay, ctx: EGLContext) -> EGLBoolean;
    fn eglTerminate(dpy: EGLDisplay) -> EGLBoolean;
    fn eglGetProcAddress(procname: *const c_char) -> *mut c_void;
}

pub unsafe extern "C" fn egl_get_proc_address(
    _ctx: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    unsafe { eglGetProcAddress(name) }
}

/// Presentation style of the native Wayland FullHD GPU window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowPresentation {
    #[default]
    Fullscreen,
    Floating,
}

/// Playback actions triggered from keyboard shortcuts inside the FullHD Wayland window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowAction {
    Close,
    TogglePause,
    ToggleFloating,
    Seek(f64),
    Volume(f64),
    Next,
    Prev,
}

/// Configuration synchronized from the TUI to the native FullHD Wayland GPU window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OverlayWindowConfig {
    pub visible: bool,
    pub title: String,
    pub initial_width: u32,
    pub initial_height: u32,
    pub presentation: WindowPresentation,
}

#[derive(Default)]
struct WlState {
    compositor: Option<wl_compositor::WlCompositor>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    configured: bool,
    pending_size: Option<(u32, u32)>,
    is_fullscreen: bool,
    closed: bool,
    toggle_fs_requested: bool,
    actions: VecDeque<WindowAction>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for WlState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind::<wl_compositor::WlCompositor, _, _>(
                        name,
                        version.min(6),
                        qh,
                        (),
                    ));
                }
                "xdg_wm_base" => {
                    state.wm_base = Some(registry.bind::<xdg_wm_base::XdgWmBase, _, _>(
                        name,
                        version.min(6),
                        qh,
                        (),
                    ));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind::<wl_seat::WlSeat, _, _>(
                        name,
                        version.min(7),
                        qh,
                        (),
                    ));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for WlState {
    fn event(
        _: &mut Self,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for WlState {
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_region::WlRegion, ()> for WlState {
    fn event(
        _: &mut Self,
        _: &wl_region::WlRegion,
        _: wl_region::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for WlState {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for WlState {
    fn event(
        state: &mut Self,
        surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            state.configured = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for WlState {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                if width > 0 && height > 0 {
                    state.pending_size = Some((width as u32, height as u32));
                }
                let fs_val = xdg_toplevel::State::Fullscreen as u32;
                state.is_fullscreen = states
                    .chunks_exact(4)
                    .any(|chunk| u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) == fs_val);
            }
            xdg_toplevel::Event::Close => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for WlState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Keyboard) && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for WlState {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
        {
            // Linux evdev scancodes (layout-independent so Russian/Ukrainian/English layouts all work)
            match key {
                57 => state.actions.push_back(WindowAction::TogglePause), // Space
                1 | 16 | 17 => state.actions.push_back(WindowAction::Close), // Esc / q / w
                33 => state.toggle_fs_requested = true,                      // f
                23 => state.actions.push_back(WindowAction::ToggleFloating), // i
                105 => state.actions.push_back(WindowAction::Seek(-5.0)),   // Left
                106 => state.actions.push_back(WindowAction::Seek(5.0)),    // Right
                103 => state.actions.push_back(WindowAction::Volume(5.0)),  // Up
                108 => state.actions.push_back(WindowAction::Volume(-5.0)), // Down
                49 => state.actions.push_back(WindowAction::Next),          // n
                25 => state.actions.push_back(WindowAction::Prev),          // p
                _ => {}
            }
        }
    }
}

struct MappedWindow {
    wl_surface: wl_surface::WlSurface,
    xdg_surface: xdg_surface::XdgSurface,
    xdg_toplevel: xdg_toplevel::XdgToplevel,
    wl_egl: WlEglSurface,
    win_surf: EGLSurface,
    width: u32,
    height: u32,
    title: String,
    presentation: WindowPresentation,
}

/// Native Wayland `xdg_toplevel` + EGL/GLESv2 GPU window powered by in-process `libmpv` OpenGL.
/// Lives in the compositor's normal window stack (never overlapping other apps), supports Niri
/// tiling/scrolling, rounded corners, transparent aspect padding, and zero-reload instant toggling.
pub struct WaylandOverlay {
    conn: Connection,
    queue: EventQueue<WlState>,
    qh: QueueHandle<WlState>,
    state: WlState,
    egl_dpy: EGLDisplay,
    egl_cfg: EGLConfig,
    egl_ctx: EGLContext,
    pbuffer: EGLSurface,
    mapped: Option<MappedWindow>,
}

impl WaylandOverlay {
    pub fn connect() -> Result<Self> {
        let conn = Connection::connect_to_env().context("Not in a Wayland session")?;
        let mut queue = conn.new_event_queue::<WlState>();
        let qh = queue.handle();
        let mut state = WlState::default();

        let display = conn.display();
        let _reg = display.get_registry(&qh, ());
        queue
            .roundtrip(&mut state)
            .context("Wayland registry roundtrip failed")?;
        // Second roundtrip completes wl_seat capabilities & keyboard binding
        let _ = queue.roundtrip(&mut state);

        if state.compositor.is_none() || state.wm_base.is_none() {
            bail!("Compositor lacks wl_compositor or xdg_wm_base");
        }

        let wl_dpy_ptr = conn.backend().display_ptr().cast::<c_void>();
        let egl_dpy = unsafe {
            let d = eglGetPlatformDisplay(EGL_PLATFORM_WAYLAND_KHR, wl_dpy_ptr, ptr::null());
            if d.is_null() {
                eglGetDisplay(wl_dpy_ptr)
            } else {
                d
            }
        };
        if egl_dpy.is_null() {
            bail!("eglGetPlatformDisplay(Wayland) returned null");
        }

        let mut maj: EGLint = 0;
        let mut min: EGLint = 0;
        if unsafe { eglInitialize(egl_dpy, &mut maj, &mut min) } == EGL_FALSE {
            bail!("eglInitialize failed");
        }
        if unsafe { eglBindAPI(EGL_OPENGL_ES_API) } == EGL_FALSE {
            unsafe { eglTerminate(egl_dpy) };
            bail!("eglBindAPI(GLES) failed");
        }

        let cfg_attribs = [
            EGL_SURFACE_TYPE,
            EGL_WINDOW_BIT | EGL_PBUFFER_BIT,
            EGL_RENDERABLE_TYPE,
            EGL_OPENGL_ES2_BIT,
            EGL_RED_SIZE,
            8,
            EGL_GREEN_SIZE,
            8,
            EGL_BLUE_SIZE,
            8,
            EGL_ALPHA_SIZE,
            0,
            EGL_NONE,
        ];
        let mut egl_cfg: EGLConfig = ptr::null_mut();
        let mut num_cfg: EGLint = 0;
        if unsafe { eglChooseConfig(egl_dpy, cfg_attribs.as_ptr(), &mut egl_cfg, 1, &mut num_cfg) }
            == EGL_FALSE
            || num_cfg == 0
            || egl_cfg.is_null()
        {
            unsafe { eglTerminate(egl_dpy) };
            bail!("eglChooseConfig failed");
        }

        let ctx_es3 = [
            EGL_CONTEXT_MAJOR_VERSION,
            3,
            EGL_CONTEXT_MINOR_VERSION,
            0,
            EGL_NONE,
        ];
        let ctx_es2 = [EGL_CONTEXT_MAJOR_VERSION, 2, EGL_NONE];
        let egl_ctx = unsafe {
            let c = eglCreateContext(egl_dpy, egl_cfg, ptr::null_mut(), ctx_es3.as_ptr());
            if c.is_null() {
                eglCreateContext(egl_dpy, egl_cfg, ptr::null_mut(), ctx_es2.as_ptr())
            } else {
                c
            }
        };
        if egl_ctx.is_null() {
            unsafe { eglTerminate(egl_dpy) };
            bail!("eglCreateContext(GLES) failed");
        }

        let pb_attribs = [EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE];
        let pbuffer = unsafe { eglCreatePbufferSurface(egl_dpy, egl_cfg, pb_attribs.as_ptr()) };
        if pbuffer.is_null() {
            unsafe {
                eglDestroyContext(egl_dpy, egl_ctx);
                eglTerminate(egl_dpy);
            }
            bail!("eglCreatePbufferSurface failed");
        }

        if unsafe { eglMakeCurrent(egl_dpy, pbuffer, pbuffer, egl_ctx) } == EGL_FALSE {
            unsafe {
                eglDestroySurface(egl_dpy, pbuffer);
                eglDestroyContext(egl_dpy, egl_ctx);
                eglTerminate(egl_dpy);
            }
            bail!("eglMakeCurrent(pbuffer) failed");
        }

        Ok(Self {
            conn,
            queue,
            qh,
            state,
            egl_dpy,
            egl_cfg,
            egl_ctx,
            pbuffer,
            mapped: None,
        })
    }

    pub fn wl_display_ptr(&self) -> *mut c_void {
        self.conn.backend().display_ptr().cast()
    }

    pub fn is_mapped(&self) -> bool {
        self.mapped.is_some()
    }

    pub fn current_size(&self) -> Option<(i32, i32)> {
        self.mapped
            .as_ref()
            .map(|m| (m.width as i32, m.height as i32))
    }

    pub fn make_current(&self) {
        let surf = self
            .mapped
            .as_ref()
            .map(|m| m.win_surf)
            .unwrap_or(self.pbuffer);
        unsafe {
            eglMakeCurrent(self.egl_dpy, surf, surf, self.egl_ctx);
        }
    }

    /// Map, update title/presentation, or hide the native `xdg_toplevel` GPU window.
    /// Returns `(mapped_or_resized, need_niri_float)`.
    pub fn show_or_update(&mut self, cfg: &OverlayWindowConfig) -> Result<(bool, bool)> {
        if !cfg.visible {
            self.hide();
            return Ok((false, false));
        }

        if self.state.closed {
            self.state.closed = false;
            self.hide();
        }

        if let Some(m) = &mut self.mapped {
            let mut changed = false;
            let mut need_float = false;
            if m.title != cfg.title {
                m.xdg_toplevel.set_title(cfg.title.clone());
                m.title = cfg.title.clone();
                let _ = self.conn.flush();
            }
            if m.presentation != cfg.presentation {
                m.presentation = cfg.presentation;
                match cfg.presentation {
                    WindowPresentation::Fullscreen => {
                        m.xdg_toplevel.set_fullscreen(None);
                    }
                    WindowPresentation::Floating => {
                        m.xdg_toplevel.unset_fullscreen();
                        need_float = true;
                    }
                }
                m.wl_surface.commit();
                let _ = self.conn.flush();
                changed = true;
            }
            return Ok((changed, need_float));
        }

        let compositor = self
            .state
            .compositor
            .as_ref()
            .context("missing wl_compositor")?
            .clone();
        let wm_base = self
            .state
            .wm_base
            .as_ref()
            .context("missing xdg_wm_base")?
            .clone();

        let wl_surface = compositor.create_surface(&self.qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&wl_surface, &self.qh, ());
        let xdg_toplevel = xdg_surface.get_toplevel(&self.qh, ());
        xdg_toplevel.set_app_id("yt-tui-video".to_string());
        let title = if cfg.title.is_empty() {
            "yt-tui".to_string()
        } else {
            cfg.title.clone()
        };
        xdg_toplevel.set_title(title.clone());
        if cfg.presentation == WindowPresentation::Fullscreen {
            xdg_toplevel.set_fullscreen(None);
        }

        self.state.configured = false;
        self.state.pending_size = None;
        self.state.is_fullscreen = false;
        self.state.closed = false;
        self.state.toggle_fs_requested = false;
        self.state.actions.clear();

        wl_surface.commit();
        for _ in 0..2 {
            self.queue
                .roundtrip(&mut self.state)
                .context("xdg_toplevel configure roundtrip failed")?;
            if self.state.configured {
                break;
            }
        }

        let fallback_w = cfg.initial_width.clamp(320, 3840);
        let fallback_h = cfg.initial_height.clamp(180, 2160);
        let (width, height) = if cfg.presentation == WindowPresentation::Floating {
            (fallback_w, fallback_h)
        } else {
            self.state
                .pending_size
                .take()
                .map(|(w, h)| (w.max(16), h.max(16)))
                .unwrap_or((fallback_w, fallback_h))
        };

        let wl_egl = WlEglSurface::new(wl_surface.id(), width as i32, height as i32)
            .context("WlEglSurface::new failed")?;
        let win_surf = unsafe {
            eglCreateWindowSurface(
                self.egl_dpy,
                self.egl_cfg,
                wl_egl.ptr().cast_mut().cast(),
                ptr::null(),
            )
        };
        if win_surf.is_null() {
            xdg_toplevel.destroy();
            xdg_surface.destroy();
            wl_surface.destroy();
            let _ = self.conn.flush();
            bail!("eglCreateWindowSurface failed");
        }

        if unsafe { eglMakeCurrent(self.egl_dpy, win_surf, win_surf, self.egl_ctx) } == EGL_FALSE {
            unsafe { eglDestroySurface(self.egl_dpy, win_surf) };
            xdg_toplevel.destroy();
            xdg_surface.destroy();
            wl_surface.destroy();
            let _ = self.conn.flush();
            bail!("eglMakeCurrent(win_surf) failed");
        }
        unsafe {
            eglSwapInterval(self.egl_dpy, 0);
        }

        apply_opaque_region(&compositor, &self.qh, &wl_surface, width, height);
        let _ = self.conn.flush();

        let need_float = cfg.presentation == WindowPresentation::Floating;
        self.mapped = Some(MappedWindow {
            wl_surface,
            xdg_surface,
            xdg_toplevel,
            wl_egl,
            win_surf,
            width,
            height,
            title,
            presentation: cfg.presentation,
        });
        Ok((true, need_float))
    }

    pub fn toggle_fullscreen(&mut self) {
        let Some(m) = &self.mapped else {
            return;
        };
        if self.state.is_fullscreen {
            m.xdg_toplevel.unset_fullscreen();
        } else {
            m.xdg_toplevel.set_fullscreen(None);
        }
        m.wl_surface.commit();
        let _ = self.conn.flush();
    }

    /// Process pending Wayland events (resize configure, close request, keyboard shortcuts).
    /// Returns `(resized, actions)`.
    pub fn poll_events(&mut self) -> (bool, Vec<WindowAction>) {
        self.dispatch_nonblocking();

        if self.state.toggle_fs_requested {
            self.state.toggle_fs_requested = false;
            self.toggle_fullscreen();
        }

        let mut actions: Vec<WindowAction> = self.state.actions.drain(..).collect();
        let mut resized = false;

        if self.state.closed {
            self.state.closed = false;
            self.hide();
            if !actions.contains(&WindowAction::Close) {
                actions.push(WindowAction::Close);
            }
        } else if let Some(m) = &mut self.mapped {
            if let Some((nw, nh)) = self.state.pending_size.take() {
                if nw >= 16 && nh >= 16 && (nw != m.width || nh != m.height) {
                    m.wl_egl.resize(nw as i32, nh as i32, 0, 0);
                    m.width = nw;
                    m.height = nh;
                    if let Some(comp) = &self.state.compositor {
                        apply_opaque_region(comp, &self.qh, &m.wl_surface, nw, nh);
                        let _ = self.conn.flush();
                    }
                    resized = true;
                }
            }
        }

        (resized, actions)
    }

    pub fn hide(&mut self) {
        let Some(m) = self.mapped.take() else {
            return;
        };
        unsafe {
            eglMakeCurrent(self.egl_dpy, self.pbuffer, self.pbuffer, self.egl_ctx);
            eglDestroySurface(self.egl_dpy, m.win_surf);
        }
        drop(m.wl_egl);
        m.xdg_toplevel.destroy();
        m.xdg_surface.destroy();
        m.wl_surface.destroy();
        let _ = self.conn.flush();
    }

    pub fn swap_buffers(&mut self) {
        if let Some(m) = &self.mapped {
            unsafe {
                eglSwapBuffers(self.egl_dpy, m.win_surf);
            }
            let _ = self.conn.flush();
        }
        self.dispatch_nonblocking();
    }

    pub fn dispatch_nonblocking(&mut self) {
        let _ = self.queue.dispatch_pending(&mut self.state);
        if let Some(guard) = self.conn.prepare_read() {
            let _ = guard.read();
        }
        let _ = self.queue.dispatch_pending(&mut self.state);
    }
}

impl Drop for WaylandOverlay {
    fn drop(&mut self) {
        self.hide();
        if let Some(kb) = self.state.keyboard.take() {
            kb.release();
        }
        unsafe {
            eglMakeCurrent(self.egl_dpy, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            if !self.pbuffer.is_null() {
                eglDestroySurface(self.egl_dpy, self.pbuffer);
            }
            if !self.egl_ctx.is_null() {
                eglDestroyContext(self.egl_dpy, self.egl_ctx);
            }
            if !self.egl_dpy.is_null() {
                eglTerminate(self.egl_dpy);
            }
        }
    }
}

fn apply_opaque_region(
    compositor: &wl_compositor::WlCompositor,
    qh: &QueueHandle<WlState>,
    surface: &wl_surface::WlSurface,
    width: u32,
    height: u32,
) {
    let region = compositor.create_region(qh, ());
    region.add(0, 0, width as i32, height as i32);
    surface.set_opaque_region(Some(&region));
    region.destroy();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_window_config_and_actions_work() {
        let a = OverlayWindowConfig {
            visible: true,
            title: "yt-tui — Test".to_string(),
            initial_width: 1280,
            initial_height: 720,
            presentation: WindowPresentation::Floating,
        };
        let b = a.clone();
        assert_eq!(a, b);
        assert_ne!(WindowAction::Close, WindowAction::ToggleFloating);
        assert_eq!(WindowAction::Seek(5.0), WindowAction::Seek(5.0));
    }
}
