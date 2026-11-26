use std::sync::Arc;

use web_time::Instant;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    window::Window,
};

use crate::asteroid_field::AsteroidField;
use crate::camera::{Camera, CameraController};
use crate::coordinates::{ground_point_from_screen, project_to_screen};
use crate::editor_ui::EditorUi;
use crate::scene::{Scene, SceneRenderer, depth_view_with_sample_count, multisampled_color_view};
use crate::selection_marker::SelectionMarker;

fn supports_4x_msaa(
    color: wgpu::TextureFormatFeatureFlags,
    depth: wgpu::TextureFormatFeatureFlags,
) -> bool {
    color.sample_count_supported(4)
        && color.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
        && depth.sample_count_supported(4)
}

#[cfg(test)]
mod msaa_tests {
    use super::*;

    #[test]
    fn four_sample_mode_requires_color_depth_and_resolve_support() {
        use wgpu::TextureFormatFeatureFlags as Flags;
        let color = Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE;
        assert!(supports_4x_msaa(color, Flags::MULTISAMPLE_X4));
        assert!(!supports_4x_msaa(
            Flags::MULTISAMPLE_X4,
            Flags::MULTISAMPLE_X4
        ));
        assert!(!supports_4x_msaa(color, Flags::empty()));
        assert!(!supports_4x_msaa(Flags::empty(), Flags::MULTISAMPLE_X4));
    }
}

// This will store the state of our game
pub struct State {
    pub window: Arc<Window>,
    pub camera: Camera,
    pub camera_controller: CameraController,
    pub scene: Scene,
    last_frame: Instant,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    scene_renderer: SceneRenderer,
    depth_view: wgpu::TextureView,
    msaa_color_view: Option<wgpu::TextureView>,
    msaa_supported: bool,
    msaa_enabled: bool,
    presented_frames: u64,
    ui: EditorUi,
    cursor_position: Option<[f64; 2]>,
    asteroid_field: AsteroidField,
    selection_marker: Option<SelectionMarker>,
}

impl State {
    pub async fn new(window: Arc<Window>) -> anyhow::Result<Self> {
        let size = window.inner_size();
        #[allow(unused_mut)]
        let mut instance_config = wgpu::InstanceDescriptor::new_without_display_handle();
        #[cfg(target_os = "windows")]
        {
            instance_config.backends = wgpu::Backends::DX12;
        }
        #[cfg(target_os = "linux")]
        {
            instance_config.backends = wgpu::Backends::VULKAN;
        }
        log::info!("Enabled GPU backends: {:?}", instance_config.backends);
        let instance = wgpu::Instance::new(instance_config);
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        let adapter_info = adapter.get_info();
        log::info!(
            "GPU adapter: {} ({:?})",
            adapter_info.name,
            adapter_info.backend
        );
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
                ..Default::default()
            })
            .await?;
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow::anyhow!("The GPU adapter cannot present to this window"))?;
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);
        let color = adapter.get_texture_format_features(config.format);
        let depth = adapter.get_texture_format_features(wgpu::TextureFormat::Depth32Float);
        let guaranteed_color = config.format.guaranteed_format_features(device.features());
        let guaranteed_depth =
            wgpu::TextureFormat::Depth32Float.guaranteed_format_features(device.features());
        let msaa_supported = supports_4x_msaa(
            color.flags & guaranteed_color.flags,
            depth.flags & guaranteed_depth.flags,
        ) && color
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            && depth
                .allowed_usages
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
        let mut scene = Scene::new(&device);
        scene.add_grid(&device, 200.0)?;
        let corners = [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ];
        let indices = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        let triangles = indices.map(|face| face.map(|index| corners[index]));
        scene.add_mesh(
            &device,
            &triangles,
            glam::Mat4::from_translation(glam::Vec3::Y)
                * glam::Mat4::from_rotation_y(0.5)
                * glam::Mat4::from_rotation_x(0.3),
        )?;
        let asteroid_field = AsteroidField::new(&scene);
        let scene_renderer = SceneRenderer::new(&device, config.format, &scene);
        let depth_view = depth_view_with_sample_count(&device, config.width, config.height, 1);
        let mut ui = EditorUi::new(
            &window,
            &device,
            config.format,
            device.limits().max_texture_dimension_2d,
        );
        ui.msaa_supported = msaa_supported;
        window.request_redraw();
        let mut state = Self {
            window,
            camera: Camera::new(size.width, size.height),
            camera_controller: CameraController::default(),
            scene,
            last_frame: Instant::now(),
            instance,
            surface,
            device,
            queue,
            config,
            scene_renderer,
            depth_view,
            msaa_color_view: None,
            msaa_supported,
            msaa_enabled: false,
            presented_frames: 0,
            ui,
            cursor_position: None,
            asteroid_field,
            selection_marker: None,
        };
        state.set_asteroid_count(24)?;
        #[cfg(not(target_arch = "wasm32"))]
        if std::env::var("TOY_RENDERER_MSAA").as_deref() == Ok("4") {
            if state.msaa_supported {
                state.set_msaa_enabled(true)?;
            } else {
                log::warn!("4x MSAA requested but unsupported; using 1x");
            }
        }
        Ok(state)
    }

    pub fn presented_frames(&self) -> u64 {
        self.presented_frames
    }

    pub fn set_msaa_enabled(&mut self, enabled: bool) -> anyhow::Result<()> {
        anyhow::ensure!(
            !enabled || self.msaa_supported,
            "4x MSAA is not supported by this adapter"
        );
        if self.msaa_enabled == enabled {
            return Ok(());
        }
        let sample_count = if enabled { 4 } else { 1 };
        self.scene_renderer = SceneRenderer::with_sample_count(
            &self.device,
            self.config.format,
            &self.scene,
            sample_count,
        );
        self.depth_view = depth_view_with_sample_count(
            &self.device,
            self.config.width,
            self.config.height,
            sample_count,
        );
        self.msaa_color_view = enabled.then(|| {
            multisampled_color_view(
                &self.device,
                self.config.format,
                self.config.width,
                self.config.height,
            )
        });
        self.msaa_enabled = enabled;
        self.ui.msaa_enabled = enabled;
        log::info!("{}x MSAA enabled", sample_count);
        Ok(())
    }

    pub fn msaa_supported(&self) -> bool {
        self.msaa_supported
    }

    pub fn add_mesh(
        &mut self,
        triangles: &[[[f32; 3]; 3]],
        transform: glam::Mat4,
    ) -> anyhow::Result<usize> {
        self.scene.add_mesh(&self.device, triangles, transform)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.camera.resize(width, height);
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth_view = depth_view_with_sample_count(
                &self.device,
                width,
                height,
                if self.msaa_enabled { 4 } else { 1 },
            );
            self.msaa_color_view = self
                .msaa_enabled
                .then(|| multisampled_color_view(&self.device, self.config.format, width, height));
        }
    }

    pub fn input(&mut self, event: &WindowEvent) {
        let ui_consumed = self.ui.on_window_event(&self.window, event);
        if let WindowEvent::CursorMoved { position, .. } = event {
            self.cursor_position = Some([position.x, position.y]);
        }
        if let WindowEvent::MouseInput {
            button: MouseButton::Left,
            state: ElementState::Pressed,
            ..
        } = event
        {
            if !ui_consumed {
                if let Some(cursor) = self.cursor_position {
                    let size = self.window.inner_size();
                    if let Some(asteroid_id) = self.asteroid_field.pick_screen(
                        &self.scene,
                        &self.camera,
                        cursor,
                        [size.width, size.height],
                    ) {
                        self.select_asteroid(asteroid_id);
                    } else if let Some(point) =
                        ground_point_from_screen(&self.camera, cursor, [size.width, size.height])
                    {
                        self.select_ground_point(point);
                    } else {
                        self.ui.selected_asteroid = None;
                        self.ui.selected_point = None;
                        self.ui.selection_rect = None;
                        if let Some(marker) = &self.selection_marker {
                            marker.hide(&mut self.scene);
                        }
                    }
                }
            }
        }
        let pointer_event = matches!(
            event,
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. }
        );
        if ui_consumed && pointer_event {
            self.camera_controller.forget_cursor_position();
        } else {
            self.camera_controller.handle_event(&mut self.camera, event);
        }
        if matches!(event, WindowEvent::Focused(_)) {
            self.last_frame = Instant::now();
        }
    }

    fn set_asteroid_count(&mut self, count: usize) -> anyhow::Result<()> {
        self.asteroid_field
            .set_count(&mut self.scene, &self.device, count)?;
        self.selection_marker = None;
        if self
            .ui
            .selected_asteroid
            .is_some_and(|id| id >= self.asteroid_field.len())
        {
            self.ui.selected_asteroid = None;
            self.ui.selected_point = None;
            self.ui.selection_rect = None;
        }
        if let Some(asteroid_id) = self.ui.selected_asteroid {
            self.ui.selected_point = self
                .asteroid_field
                .world_sphere(&self.scene, asteroid_id)
                .map(|(center, _)| center);
        } else if let Some(point) = self.ui.selected_point {
            self.selection_marker =
                Some(SelectionMarker::add(&mut self.scene, &self.device, point)?);
        }
        Ok(())
    }

    fn select_ground_point(&mut self, point: glam::Vec3) {
        self.ui.selected_asteroid = None;
        self.ui.selection_rect = None;
        self.ui.selected_point = Some(point);
        if let Some(marker) = &self.selection_marker {
            marker.set_position(&mut self.scene, point);
        } else {
            match SelectionMarker::add(&mut self.scene, &self.device, point) {
                Ok(marker) => self.selection_marker = Some(marker),
                Err(error) => log::error!("Unable to add coordinate marker: {error}"),
            }
        }
    }

    fn select_asteroid(&mut self, asteroid_id: usize) {
        self.ui.selected_asteroid = Some(asteroid_id);
        if let Some(marker) = &self.selection_marker {
            marker.hide(&mut self.scene);
        }
        self.ui.selected_point = self
            .asteroid_field
            .world_sphere(&self.scene, asteroid_id)
            .map(|(center, _)| center);
    }

    fn update_selection_rect(&mut self, viewport: [u32; 2]) {
        let Some(asteroid_id) = self.ui.selected_asteroid else {
            self.ui.selection_rect = None;
            return;
        };
        let Some((center, radius)) = self.asteroid_field.world_sphere(&self.scene, asteroid_id)
        else {
            self.ui.selected_asteroid = None;
            self.ui.selected_point = None;
            self.ui.selection_rect = None;
            return;
        };
        self.ui.selected_point = Some(center);
        let Some(center_px) = project_to_screen(&self.camera, center, viewport) else {
            self.ui.selection_rect = None;
            return;
        };
        let orientation = self.camera.orientation();
        let right = orientation * glam::Vec3::X;
        let up = orientation * glam::Vec3::Y;
        let projected_radius = [
            project_to_screen(&self.camera, center + right * radius, viewport),
            project_to_screen(&self.camera, center + up * radius, viewport),
        ]
        .into_iter()
        .flatten()
        .map(|point| point.distance(center_px))
        .fold(0.0_f32, f32::max);
        let pixels_per_point = self.window.scale_factor() as f32;
        let center_points = center_px / pixels_per_point;
        let side = (projected_radius * 2.0 / pixels_per_point).max(18.0);
        self.ui.selection_rect = Some(egui::Rect::from_center_size(
            egui::pos2(center_points.x, center_points.y),
            egui::vec2(side, side),
        ));
    }

    pub fn render(&mut self) -> anyhow::Result<()> {
        let now = Instant::now();
        let seconds = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.camera_controller.update(&mut self.camera, seconds);
        if let Some(cube) = self.scene.objects.get_mut(1) {
            cube.transform *= glam::Mat4::from_rotation_y(seconds);
        }
        self.asteroid_field.advance(&mut self.scene, seconds);
        let size = self.window.inner_size();
        self.update_selection_rect([size.width, size.height]);
        self.window.request_redraw();

        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let (frame, suboptimal) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.resize(size.width, size.height);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.surface = self.instance.create_surface(self.window.clone())?;
                self.resize(size.width, size.height);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                anyhow::bail!("Surface texture acquisition failed validation");
            }
        };
        let mut ui_frame = self.ui.run(&self.window, self.asteroid_field.len());
        if let Some(count) = ui_frame.apply_asteroids {
            self.set_asteroid_count(count)?;
        }
        if let Some(enabled) = ui_frame.set_msaa {
            self.set_msaa_enabled(enabled)?;
        }
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.scene_renderer.prepare(
            &self.queue,
            self.camera.view_projection(),
            self.camera.position,
            &self.scene,
        );
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Window frame"),
            });
        for (texture_id, image_deltas) in &ui_frame.output.textures_delta.set {
            for delta in image_deltas {
                self.ui
                    .renderer
                    .update_texture(&self.device, &self.queue, *texture_id, delta);
            }
        }
        let callback_buffers = self.ui.renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &ui_frame.paint_jobs,
            &ui_frame.screen,
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.msaa_color_view.as_ref().unwrap_or(&view),
                    depth_slice: None,
                    resolve_target: self.msaa_color_view.as_ref().map(|_| &view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.12,
                            b: 0.10,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.scene_renderer.draw(&mut pass, &self.scene);
        }
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Editor UI"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.ui.renderer.render(
                &mut pass.forget_lifetime(),
                &ui_frame.paint_jobs,
                &ui_frame.screen,
            );
        }
        let mut command_buffers = callback_buffers;
        command_buffers.push(encoder.finish());
        self.queue.submit(command_buffers);
        for texture_id in &ui_frame.output.textures_delta.free {
            self.ui.renderer.free_texture(texture_id);
        }
        ui_frame.output.textures_delta.clear();
        self.window.pre_present_notify();
        self.queue.present(frame);
        self.presented_frames += 1;
        if suboptimal {
            self.resize(size.width, size.height);
        }
        Ok(())
    }
}
