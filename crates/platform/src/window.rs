//! Opens the window and runs the event loop, handing the app input, lifecycle and frame callbacks.

use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::input::{self, DeviceEvent, Gamepads};
use crate::lifecycle::{self, Lifecycle};

pub trait App {
    fn window_ready(&mut self, window: Arc<Window>);
    fn input(&mut self, ev: DeviceEvent);
    fn lifecycle(&mut self, ev: Lifecycle);
    fn resized(&mut self, width: u32, height: u32);
    fn frame(&mut self) -> bool;
    fn runs_hidden(&self) -> bool {
        false
    }
}

pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
}

#[cfg(target_os = "android")]
pub(crate) static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_android_app(app: winit::platform::android::activity::AndroidApp) {
    let _ = ANDROID_APP.set(app);
}

struct Runner<A: App> {
    app: A,
    active: bool,
    cfg: WindowConfig,
    window: Option<Arc<Window>>,
    pads: Gamepads,
    buf: Vec<DeviceEvent>,
}

impl<A: App> Runner<A> {
    fn poll(&mut self) {
        self.pads.poll(&mut self.buf);
        #[cfg(target_arch = "wasm32")]
        crate::soft_keyboard::drain(&mut self.buf);
    }

    fn drain(&mut self) {
        for ev in self.buf.drain(..) {
            self.app.input(ev);
        }
    }
}

impl<A: App> ApplicationHandler for Runner<A> {
    fn new_events(&mut self, _: &ActiveEventLoop, _: StartCause) {
        if !self.active {
            return;
        }
        self.poll();
        if !self.buf.is_empty() {
            self.drain();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes().with_title(self.cfg.title.clone());
            #[cfg(not(target_arch = "wasm32"))]
            let attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(self.cfg.width, self.cfg.height));
            #[cfg(not(any(target_arch = "wasm32", target_os = "ios", target_os = "android")))]
            let attrs = attrs.with_fullscreen(self.cfg.fullscreen.then_some(winit::window::Fullscreen::Borderless(None)));
            #[cfg(target_arch = "wasm32")]
            let attrs = {
                use wasm_bindgen::JsCast;
                use winit::platform::web::WindowAttributesExtWebSys;
                let canvas = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("view")).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok());
                let append = canvas.is_none();
                attrs.with_canvas(canvas).with_append(append)
            };
            match el.create_window(attrs) {
                Ok(w) => self.window = Some(Arc::new(w)),
                Err(_) => return el.exit(),
            }
        }
        self.active = true;
        if let Some(w) = &self.window {
            self.app.window_ready(w.clone());
            w.request_redraw();
        }
        self.app.lifecycle(Lifecycle::Resumed);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.active = false;
        self.app.lifecycle(Lifecycle::Paused);
    }

    #[cfg(target_arch = "wasm32")]
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.app.lifecycle(Lifecycle::Closing);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        if let Some(t) = input::typed_text(&ev) {
            self.app.input(t);
        }
        if let Some(d) = input::translate_window_event(&ev) {
            self.app.input(d);
        }
        if let Some(l) = lifecycle::translate_window_event(&ev).filter(|&l| !only_the_text_box_took_focus(l)) {
            self.app.lifecycle(l);
        }
        match ev {
            WindowEvent::Resized(s) => self.app.resized(s.width, s.height),
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested if self.active => {
                self.poll();
                self.drain();
                if !self.app.frame() {
                    el.exit();
                } else if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _: ()) {
        if self.active && self.app.runs_hidden() && !self.app.frame() {
            el.exit();
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, ev: winit::event::DeviceEvent) {
        if let winit::event::DeviceEvent::MouseMotion { delta } = ev {
            self.app.input(DeviceEvent::MouseDelta { dx: delta.0 as f32, dy: delta.1 as f32 });
        }
    }
}

fn only_the_text_box_took_focus(l: Lifecycle) -> bool {
    #[cfg(target_arch = "wasm32")]
    return matches!(l, Lifecycle::FocusLost | Lifecycle::FocusGained) && crate::soft_keyboard::is_up();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = l;
        false
    }
}

pub fn run<A: App + 'static>(app: A, cfg: WindowConfig) -> Result<(), String> {
    #[cfg(target_os = "android")]
    let el = {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        let app = ANDROID_APP.get().ok_or("set_android_app was not called")?.clone();
        EventLoop::builder().with_android_app(app).build().map_err(|e| e.to_string())?
    };
    #[cfg(not(target_os = "android"))]
    let el = EventLoop::new().map_err(|e| e.to_string())?;
    el.set_control_flow(if cfg!(target_arch = "wasm32") { ControlFlow::Wait } else { ControlFlow::Poll });
    let runner = Runner { app, cfg, window: None, active: false, pads: Gamepads::new(), buf: Vec::new() };
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        hidden_ticker(el.create_proxy());
        el.spawn_app(runner);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut runner = runner;
        el.run_app(&mut runner).map_err(|e| e.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
fn hidden_ticker(proxy: winit::event_loop::EventLoopProxy<()>) {
    use wasm_bindgen::closure::Closure;
    let tick = Closure::<dyn FnMut()>::new(move || {
        let _ = proxy.send_event(());
    });
    let setup = js_sys::Function::new_with_args(
        "tick",
        "const w = new Worker(URL.createObjectURL(new Blob(['setInterval(() => postMessage(0), 16)'])));\n\
         w.onmessage = () => { if (document.hidden) tick(); };",
    );
    let _ = setup.call1(&wasm_bindgen::JsValue::NULL, tick.as_ref());
    tick.forget();
}

pub fn can_fullscreen() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsValue;
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return false };
        let enabled = |k: &str| js_sys::Reflect::get(&doc, &JsValue::from_str(k)).ok().and_then(|v| v.as_bool()) == Some(true);
        enabled("fullscreenEnabled") || enabled("webkitFullscreenEnabled")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        !cfg!(any(target_os = "ios", target_os = "android"))
    }
}

#[cfg(target_arch = "wasm32")]
pub fn can_lock_landscape() -> bool {
    let probe = js_sys::Function::new_no_args("return matchMedia('(pointer: coarse)').matches && typeof screen.orientation?.lock === 'function';");
    can_fullscreen() && probe.call0(&wasm_bindgen::JsValue::NULL).ok().and_then(|v| v.as_bool()) == Some(true)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn can_lock_landscape() -> bool {
    false
}

pub fn lock_landscape() {
    #[cfg(target_arch = "wasm32")]
    {
        let lock = js_sys::Function::new_no_args(
            "const canvas = document.getElementById('view');\
             const full = document.fullscreenElement ? Promise.resolve() : (canvas.requestFullscreen || canvas.webkitRequestFullscreen).call(canvas);\
             Promise.resolve(full).then(() => screen.orientation.lock('landscape')).catch(() => {});",
        );
        let _ = lock.call0(&wasm_bindgen::JsValue::NULL);
    }
}

pub fn safe_area(window: &Window) -> [i32; 4] {
    #[cfg(target_os = "android")]
    if let Some(app) = ANDROID_APP.get() {
        let r = app.content_rect();
        return [r.left, r.top, r.right - r.left, r.bottom - r.top];
    }
    #[cfg(target_os = "ios")]
    if let Some(a) = ios_safe_area(window) {
        return a;
    }
    let _ = window;
    [0; 4]
}

pub struct SafeAreas {
    pub hud: [i32; 4],
    pub menu: [i32; 4],
}

pub fn safe_areas(os: [i32; 4], web: Option<[i32; 4]>) -> SafeAreas {
    SafeAreas { hud: os, menu: web.unwrap_or(os) }
}

pub fn current_safe_areas(window: &Window) -> SafeAreas {
    #[cfg(target_arch = "wasm32")]
    let web = web_safe_insets_css().map(|insets| {
        let size = window.inner_size();
        safe_from_css_insets([size.width, size.height], window.scale_factor(), insets)
    });
    #[cfg(not(target_arch = "wasm32"))]
    let web = None;
    safe_areas(safe_area(window), web)
}

pub fn safe_from_css_insets(size_px: [u32; 2], scale: f64, top_right_bottom_left: [f64; 4]) -> [i32; 4] {
    let [t, r, b, l] = top_right_bottom_left.map(|v| (v * scale).round() as i32);
    [l, t, size_px[0] as i32 - l - r, size_px[1] as i32 - t - b]
}

#[cfg(target_arch = "wasm32")]
fn web_safe_insets_css() -> Option<[f64; 4]> {
    let read = js_sys::Function::new_no_args(
        "let e = document.getElementById('safe-probe');\
         if (!e) { e = document.createElement('div'); e.id = 'safe-probe';\
           e.style.cssText = 'position:fixed;visibility:hidden;pointer-events:none;padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)';\
           document.body.appendChild(e); }\
         const s = getComputedStyle(e);\
         return [s.paddingTop, s.paddingRight, s.paddingBottom, s.paddingLeft].map((v) => parseFloat(v) || 0);",
    );
    let v = js_sys::Array::from(&read.call0(&wasm_bindgen::JsValue::NULL).ok()?);
    Some(std::array::from_fn(|i| v.get(i as u32).as_f64().unwrap_or(0.0)))
}

#[cfg(target_os = "ios")]
fn ios_safe_area(window: &Window) -> Option<[i32; 4]> {
    use objc2::encode::{Encode, Encoding};
    use objc2::{msg_send, runtime::AnyObject};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[repr(C)]
    struct EdgeInsets {
        top: f64,
        left: f64,
        bottom: f64,
        right: f64,
    }
    unsafe impl Encode for EdgeInsets {
        const ENCODING: Encoding = Encoding::Struct("UIEdgeInsets", &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING]);
    }

    let RawWindowHandle::UiKit(h) = window.window_handle().ok()?.as_raw() else { return None };
    let view = h.ui_view.as_ptr() as *mut AnyObject;
    let i: EdgeInsets = unsafe { msg_send![view, safeAreaInsets] };
    let (s, size) = (window.scale_factor(), window.inner_size());
    let (l, t) = ((i.left * s).round() as i32, (i.top * s).round() as i32);
    Some([l, t, size.width as i32 - l - (i.right * s).round() as i32, size.height as i32 - t - (i.bottom * s).round() as i32])
}
