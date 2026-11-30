//! Opens the window and runs the event loop, handing the app input, lifecycle and frame callbacks.

use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::input::{self, DeviceEvent, Gamepads};
use crate::lifecycle::{self, Lifecycle};

pub trait App {
    /// The window exists (again, on Android/iOS after a resume); build or rebuild the surface from it.
    fn window_ready(&mut self, window: Arc<Window>);
    fn input(&mut self, ev: DeviceEvent);
    fn lifecycle(&mut self, ev: Lifecycle);
    fn resized(&mut self, width: u32, height: u32);
    /// Called once per display frame; return false to quit.
    fn frame(&mut self) -> bool;
}

pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
}

struct Runner<A: App> {
    app: A,
    cfg: WindowConfig,
    window: Option<Arc<Window>>,
    pads: Gamepads,
    buf: Vec<DeviceEvent>,
}

impl<A: App> Runner<A> {
    fn drain(&mut self) {
        for ev in self.buf.drain(..) {
            self.app.input(ev);
        }
    }
}

impl<A: App> ApplicationHandler for Runner<A> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes().with_title(self.cfg.title.clone());
            #[cfg(not(target_arch = "wasm32"))]
            let attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(self.cfg.width, self.cfg.height));
            // On web the page's `<canvas id="view">` is the window and its CSS sets the size.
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
        if let Some(w) = &self.window {
            self.app.window_ready(w.clone());
        }
        self.app.lifecycle(Lifecycle::Resumed);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.app.lifecycle(Lifecycle::Paused);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        if let Some(d) = input::translate_window_event(&ev) {
            self.app.input(d);
        }
        if let Some(l) = lifecycle::translate_window_event(&ev) {
            self.app.lifecycle(l);
        }
        match ev {
            WindowEvent::Resized(s) => self.app.resized(s.width, s.height),
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => {
                self.pads.poll(&mut self.buf);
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

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, ev: winit::event::DeviceEvent) {
        if let winit::event::DeviceEvent::MouseMotion { delta } = ev {
            self.app.input(DeviceEvent::MouseDelta { dx: delta.0 as f32, dy: delta.1 as f32 });
        }
    }
}

/// Blocks until the window closes (natively); on web it hands control to the browser and returns at once.
pub fn run<A: App + 'static>(app: A, cfg: WindowConfig) -> Result<(), String> {
    let el = EventLoop::new().map_err(|e| e.to_string())?;
    // Frames are driven by each redraw requesting the next; on web, Poll would also spin the main thread between frames.
    el.set_control_flow(if cfg!(target_arch = "wasm32") { ControlFlow::Wait } else { ControlFlow::Poll });
    let runner = Runner { app, cfg, window: None, pads: Gamepads::new(), buf: Vec::new() };
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        el.spawn_app(runner);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut runner = runner;
        el.run_app(&mut runner).map_err(|e| e.to_string())
    }
}
