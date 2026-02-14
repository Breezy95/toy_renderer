use wasm_bindgen::prelude::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use web_sys::{Element, HtmlCanvasElement};
use wgpu::DeviceDescriptor;

use winit::{
    event::{ElementState, Event, KeyEvent, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::Window,
};

pub mod state;

#[wasm_bindgen]
pub struct WebGPUManager{
    wgpu_instance: wgpu::Instance,
    render_contexts: Arc<Mutex<HashMap<String, RenderContext>>>,
    device: Option<Arc<wgpu::Device>>,
    queue: Option<Arc<wgpu::Queue>>,
}

pub struct RenderContext{
    pub canvas_id: String,
    pub state: state::State,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub last_frame_time: f64,
    pub is_active: bool
    

}
