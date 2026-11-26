use std::sync::Arc;

use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

pub mod asteroid_field;
pub mod billiards;
pub mod camera;
pub mod coordinates;
pub mod editor_ui;
pub mod scene;
pub mod selection_marker;
pub mod state;
pub use coordinates::CoordinateMode;
pub use state::State;

pub struct App {
    #[cfg(target_arch = "wasm32")]
    proxy: Option<winit::event_loop::EventLoopProxy<State>>,
    state: Option<State>,
    frame_limit: Option<u64>,
    failure: Option<anyhow::Error>,
}

impl App {
    pub fn new(#[cfg(target_arch = "wasm32")] event_loop: &EventLoop<State>) -> Self {
        #[cfg(target_arch = "wasm32")]
        let proxy = Some(event_loop.create_proxy());
        Self {
            state: None,
            frame_limit: None,
            failure: None,
            #[cfg(target_arch = "wasm32")]
            proxy,
        }
    }
}

impl ApplicationHandler<State> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[allow(unused_mut)]
        let mut window_attributes = Window::default_attributes();

        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;

            const CANVAS_ID: &str = "canvas";

            let window = wgpu::web_sys::window().unwrap_throw();
            let document = window.document().unwrap_throw();
            let canvas = document.get_element_by_id(CANVAS_ID).unwrap_throw();
            let html_canvas_element = canvas.unchecked_into();
            window_attributes = window_attributes.with_canvas(Some(html_canvas_element));
        }

        let window = match event_loop.create_window(window_attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.failure =
                    Some(anyhow::Error::new(error).context("Creating the native window"));
                event_loop.exit();
                return;
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        {
            // On native we can block on the future with pollster.
            match pollster::block_on(State::new(window)) {
                Ok(state) => self.state = Some(state),
                Err(error) => {
                    self.failure = Some(error.context("Initializing GPU state"));
                    event_loop.exit();
                }
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            // Run the future asynchronously and use the
            // proxy to send the result to the event loop.
            if let Some(proxy) = self.proxy.take() {
                wasm_bindgen_futures::spawn_local(async move {
                    assert!(
                        proxy
                            .send_event(State::new(window).await.expect("Unable to create canvas!"))
                            .is_ok()
                    )
                });
            }
        }
    }

    #[allow(unused_mut)]
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, mut event: State) {
        // This is where proxy.send_event() ends up (wasm only).
        #[cfg(target_arch = "wasm32")]
        {
            event.window.request_redraw();
            event.resize(
                event.window.inner_size().width,
                event.window.inner_size().height,
            );
        }
        self.state = Some(event);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // Skip events until the GPU state is ready.
        let Some(state) = &mut self.state else { return };

        state.input(&event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                if let Err(error) = state.render() {
                    self.failure = Some(error.context("Presenting window frame"));
                    event_loop.exit();
                } else if self
                    .frame_limit
                    .is_some_and(|limit| state.presented_frames() >= limit)
                {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}

/// Native entry point (used by src/main.rs).
pub fn run() -> anyhow::Result<()> {
    run_with_frame_limit(None)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run_smoke_test() -> anyhow::Result<()> {
    let frames = match std::env::var("TOY_RENDERER_SMOKE_FRAMES") {
        Ok(value) => value.parse::<u64>()?,
        Err(std::env::VarError::NotPresent) => 3,
        Err(error) => return Err(error.into()),
    };
    anyhow::ensure!(frames > 0, "TOY_RENDERER_SMOKE_FRAMES must be positive");
    run_with_frame_limit(Some(frames))?;
    println!("Native smoke test passed: presented {frames} frames");
    Ok(())
}

fn run_with_frame_limit(frame_limit: Option<u64>) -> anyhow::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        env_logger::init();
    }
    #[cfg(target_arch = "wasm32")]
    {
        console_log::init_with_level(log::Level::Info).unwrap_throw();
    }

    #[allow(unused_mut)]
    let mut event_loop_builder = EventLoop::with_user_event();
    #[cfg(target_os = "linux")]
    {
        use winit::platform::{wayland::EventLoopBuilderExtWayland, x11::EventLoopBuilderExtX11};

        match std::env::var("TOY_RENDERER_WINDOW_SYSTEM") {
            Ok(system) => match system.as_str() {
                "x11" => {
                    event_loop_builder.with_x11();
                }
                "wayland" => {
                    event_loop_builder.with_wayland();
                }
                "auto" => {}
                _ => anyhow::bail!("TOY_RENDERER_WINDOW_SYSTEM must be auto, x11, or wayland"),
            },
            Err(std::env::VarError::NotPresent) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let event_loop = event_loop_builder.build()?;
    let mut app = App::new(
        #[cfg(target_arch = "wasm32")]
        &event_loop,
    );
    app.frame_limit = frame_limit;
    // On the web this never returns (winit throws a JS exception
    // to hand control back to the browser); on native it runs
    // until the window is closed.
    event_loop.run_app(&mut app)?;

    if let Some(error) = app.failure {
        return Err(error);
    }
    if let Some(limit) = frame_limit {
        anyhow::ensure!(
            app.state
                .as_ref()
                .is_some_and(|state| state.presented_frames() >= limit),
            "Native smoke test exited before presenting {limit} frames"
        );
    }
    Ok(())
}

/// Browser entry point, invoked by wasm-bindgen on page load.
#[cfg(all(target_arch = "wasm32", feature = "demo-web"))]
#[wasm_bindgen(start)]
pub fn run_web() -> Result<(), wasm_bindgen::JsValue> {
    console_error_panic_hook::set_once();
    run().unwrap_throw();
    Ok(())
}
