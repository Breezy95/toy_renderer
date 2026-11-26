use std::sync::Arc;

use winit::{event::WindowEvent, window::Window};

use crate::{asteroid_field::MAX_ASTEROIDS, coordinates::CoordinateMode};

pub struct EditorUi {
    context: egui::Context,
    platform: egui_winit::State,
    pub renderer: egui_wgpu::Renderer,
    pub coordinate_mode: CoordinateMode,
    pub selected_point: Option<glam::Vec3>,
    pub selected_asteroid: Option<usize>,
    pub selection_rect: Option<egui::Rect>,
    requested_asteroids: usize,
    pub msaa_supported: bool,
    pub msaa_enabled: bool,
}

pub struct UiFrame {
    pub output: egui::FullOutput,
    pub paint_jobs: Vec<egui::ClippedPrimitive>,
    pub screen: egui_wgpu::ScreenDescriptor,
    pub apply_asteroids: Option<usize>,
    pub set_msaa: Option<bool>,
}

impl EditorUi {
    pub fn new(
        window: &Arc<Window>,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        max_texture_dimension_2d: u32,
    ) -> Self {
        let context = egui::Context::default();
        let platform = egui_winit::State::new(
            context.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(max_texture_dimension_2d as usize),
        );
        let renderer =
            egui_wgpu::Renderer::new(device, format, egui_wgpu::RendererOptions::default());
        Self {
            context,
            platform,
            renderer,
            coordinate_mode: CoordinateMode::default(),
            selected_point: None,
            selected_asteroid: None,
            selection_rect: None,
            requested_asteroids: 24,
            msaa_supported: false,
            msaa_enabled: false,
        }
    }

    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        self.platform.on_window_event(window, event).consumed
    }

    pub fn run(&mut self, window: &Window, asteroid_count: usize) -> UiFrame {
        let input = self.platform.take_egui_input(window);
        let context = self.context.clone();
        let mut requested = self.requested_asteroids;
        let mut mode = self.coordinate_mode;
        let mut apply_asteroids = None;
        let mut set_msaa = None;
        let mut msaa_enabled = self.msaa_enabled;
        let msaa_supported = self.msaa_supported;
        let selected_point = self.selected_point;
        let selected_asteroid = self.selected_asteroid;
        let selection_rect = self.selection_rect;
        let output = context.run_ui(input, |root| {
            if let Some(rect) = selection_rect {
                context
                    .layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::unique("asteroid-selection"),
                    ))
                    .rect_stroke(
                        rect,
                        0.0,
                        egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 194, 54)),
                        egui::StrokeKind::Middle,
                    );
            }
            egui::Panel::top("toolbar")
                .exact_size(38.0)
                .show(root, |ui| {
                    ui.horizontal(|ui| {
                        ui.menu_button("Scene", |ui| {
                            if ui
                                .add_enabled(
                                    msaa_supported,
                                    egui::Checkbox::new(&mut msaa_enabled, "4x MSAA"),
                                )
                                .on_disabled_hover_text("4x MSAA is not supported by this adapter")
                                .changed()
                            {
                                set_msaa = Some(msaa_enabled);
                            }
                            ui.label("Asteroid field");
                            ui.add(
                                egui::Slider::new(&mut requested, 0..=MAX_ASTEROIDS).text("Amount"),
                            );
                            if ui.button("Apply").clicked() {
                                apply_asteroids = Some(requested);
                            }
                        });
                        ui.label(format!("Asteroids: {asteroid_count}"));
                        ui.separator();
                        ui.label("Coordinates");
                        egui::ComboBox::from_id_salt("coordinate-system")
                            .selected_text(mode.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut mode,
                                    CoordinateMode::Cartesian,
                                    "Cartesian",
                                );
                                ui.selectable_value(&mut mode, CoordinateMode::Polar, "Polar");
                                ui.selectable_value(
                                    &mut mode,
                                    CoordinateMode::Spherical,
                                    "Spherical",
                                );
                            });
                    });
                });

            egui::Panel::right("coordinate-inspector")
                .default_size(250.0)
                .resizable(false)
                .show(root, |ui| {
                    ui.heading("Coordinate inspector");
                    ui.separator();
                    if let Some(point) = selected_point {
                        if let Some(asteroid_id) = selected_asteroid {
                            ui.label(format!("Asteroid {} world position", asteroid_id + 1));
                        } else {
                            ui.label("Ground-plane point");
                        }
                        ui.monospace(mode.format(point));
                    } else {
                        ui.label("Click the ground grid to inspect a point.");
                    }
                });
        });
        self.requested_asteroids = requested;
        self.coordinate_mode = mode;
        self.platform
            .handle_platform_output(window, output.platform_output.clone());
        let paint_jobs = context.tessellate(output.shapes.clone(), output.pixels_per_point);
        let size = window.inner_size();
        UiFrame {
            output,
            paint_jobs,
            screen: egui_wgpu::ScreenDescriptor {
                size_in_pixels: [size.width, size.height],
                pixels_per_point: window.scale_factor() as f32,
            },
            apply_asteroids,
            set_msaa,
        }
    }
}
