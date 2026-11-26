use glam::Mat4;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Vertex {
    position: [f32; 3],
    barycentric: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectUniform {
    model: [[f32; 4]; 4],
    params: [f32; 4],
    material: [f32; 4],
    lens_a: [f32; 4],
    lens_b: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    view_projection: [[f32; 4]; 4],
    position: [f32; 4],
}

impl Vertex {
    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRIBUTES,
        }
    }
}

fn vertices_from_triangles(triangles: &[[[f32; 3]; 3]]) -> anyhow::Result<Vec<Vertex>> {
    anyhow::ensure!(!triangles.is_empty(), "A mesh needs at least one triangle");
    let count = triangles
        .len()
        .checked_mul(3)
        .filter(|count| *count <= u32::MAX as usize)
        .ok_or_else(|| anyhow::anyhow!("Too many mesh vertices"))?;
    let mut vertices = Vec::with_capacity(count);
    for triangle in triangles {
        for (corner, position) in triangle.iter().enumerate() {
            anyhow::ensure!(
                position.iter().all(|value| value.is_finite()),
                "Mesh positions must be finite"
            );
            let mut barycentric = [0.0; 3];
            barycentric[corner] = 1.0;
            vertices.push(Vertex {
                position: *position,
                barycentric,
            });
        }
    }
    Ok(vertices)
}

pub struct SceneObject {
    pub transform: Mat4,
    pub visible: bool,
    params: [f32; 4],
    opacity: f32,
    background_lenses: [[f32; 4]; 2],
    vertex_buffer: wgpu::Buffer,
    vertex_count: u32,
    model_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct Scene {
    pub objects: Vec<SceneObject>,
    pub(crate) object_layout: wgpu::BindGroupLayout,
}

impl Scene {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            objects: Vec::new(),
            object_layout: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Object layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<ObjectUniform>() as u64,
                        ),
                    },
                    count: None,
                }],
            }),
        }
    }

    pub fn add_mesh(
        &mut self,
        device: &wgpu::Device,
        triangles: &[[[f32; 3]; 3]],
        transform: Mat4,
    ) -> anyhow::Result<usize> {
        self.add_mesh_with_params(device, triangles, transform, [0.0; 4])
    }

    pub fn set_tint(&mut self, index: usize, color: [f32; 3]) -> anyhow::Result<()> {
        self.set_mesh_tint(index, color, -1.0)
    }

    pub fn set_emissive_tint(&mut self, index: usize, color: [f32; 3]) -> anyhow::Result<()> {
        self.set_mesh_tint(index, color, -2.0)
    }

    pub fn set_glow_tint(
        &mut self,
        index: usize,
        color: [f32; 3],
        opacity: f32,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            color
                .iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
                && opacity.is_finite()
                && (0.0..=1.0).contains(&opacity),
            "Glow tint and opacity must be finite and between zero and one"
        );
        let object = self
            .objects
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("Object index out of range"))?;
        object.params[0] = -3.0;
        object.params[1..4].copy_from_slice(&color);
        object.opacity = opacity;
        Ok(())
    }

    pub fn set_glow_opacity(&mut self, index: usize, opacity: f32) -> anyhow::Result<()> {
        anyhow::ensure!(
            opacity.is_finite() && (0.0..=1.0).contains(&opacity),
            "Glow opacity must be finite and between zero and one"
        );
        let object = self
            .objects
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("Object index out of range"))?;
        anyhow::ensure!(object.params[0] == -3.0, "Object is not a glow mesh");
        object.opacity = opacity;
        Ok(())
    }

    fn set_mesh_tint(&mut self, index: usize, color: [f32; 3], mode: f32) -> anyhow::Result<()> {
        anyhow::ensure!(
            color
                .iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value)),
            "Tint must be finite and between zero and one"
        );
        let object = self
            .objects
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("Object index out of range"))?;
        anyhow::ensure!(
            object.params[0] == 0.0 || object.params[0] == -1.0 || object.params[0] == -2.0,
            "Only ordinary meshes can be tinted"
        );
        object.params[0] = mode;
        object.params[1..4].copy_from_slice(&color);
        Ok(())
    }

    pub fn add_grid(&mut self, device: &wgpu::Device, half_extent: f32) -> anyhow::Result<usize> {
        anyhow::ensure!(
            half_extent.is_finite() && half_extent > 0.0,
            "Grid extent must be positive and finite"
        );
        let a = [-half_extent, 0.0, -half_extent];
        let b = [half_extent, 0.0, -half_extent];
        let c = [half_extent, 0.0, half_extent];
        let d = [-half_extent, 0.0, half_extent];
        self.add_mesh_with_params(
            device,
            &[[a, c, b], [a, d, c]],
            Mat4::IDENTITY,
            [1.0, 1.0, 10.0, 0.0],
        )
    }

    pub fn add_space_background(&mut self, device: &wgpu::Device) -> anyhow::Result<usize> {
        let a = [-240.0, -160.0, -180.0];
        let b = [240.0, -160.0, -180.0];
        let c = [240.0, 160.0, -180.0];
        let d = [-240.0, 160.0, -180.0];
        self.add_mesh_with_params(
            device,
            &[[a, b, c], [a, c, d]],
            Mat4::IDENTITY,
            [2.0, 0.0, 0.0, 0.0],
        )
    }

    pub fn set_space_background_lenses(
        &mut self,
        index: usize,
        lenses: Option<[[f32; 4]; 2]>,
    ) -> anyhow::Result<()> {
        let object = self
            .objects
            .get_mut(index)
            .ok_or_else(|| anyhow::anyhow!("Object index out of range"))?;
        anyhow::ensure!(
            object.params[0] == 2.0,
            "Lens distortion can only be applied to the space background"
        );
        let lenses = lenses.unwrap_or([[0.0; 4]; 2]);
        anyhow::ensure!(
            lenses.iter().flatten().all(|value| value.is_finite())
                && lenses.iter().all(|lens| lens[2] >= 0.0 && lens[3] >= 0.0),
            "Lens parameters must be finite and nonnegative"
        );
        object.background_lenses = lenses;
        Ok(())
    }

    fn add_mesh_with_params(
        &mut self,
        device: &wgpu::Device,
        triangles: &[[[f32; 3]; 3]],
        transform: Mat4,
        params: [f32; 4],
    ) -> anyhow::Result<usize> {
        anyhow::ensure!(transform.is_finite(), "Object transform must be finite");
        let vertices = vertices_from_triangles(triangles)?;
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let model_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Object transform"),
            contents: bytemuck::bytes_of(&ObjectUniform {
                model: transform.to_cols_array_2d(),
                params,
                material: [1.0, 0.0, 0.0, 0.0],
                lens_a: [0.0; 4],
                lens_b: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Object bind group"),
            layout: &self.object_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: model_buffer.as_entire_binding(),
            }],
        });
        let index = self.objects.len();
        self.objects.push(SceneObject {
            transform,
            visible: true,
            params,
            opacity: 1.0,
            background_lenses: [[0.0; 4]; 2],
            vertex_buffer,
            vertex_count: vertices.len() as u32,
            model_buffer,
            bind_group,
        });
        Ok(index)
    }

    pub(crate) fn prepare(&self, queue: &wgpu::Queue) {
        for object in &self.objects {
            if !object.visible {
                continue;
            }
            queue.write_buffer(
                &object.model_buffer,
                0,
                bytemuck::bytes_of(&ObjectUniform {
                    model: object.transform.to_cols_array_2d(),
                    params: object.params,
                    material: [object.opacity, 0.0, 0.0, 0.0],
                    lens_a: object.background_lenses[0],
                    lens_b: object.background_lenses[1],
                }),
            );
        }
    }

    fn draw_objects<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>, glow: bool) {
        for object in &self.objects {
            if !object.visible || (object.params[0] == -3.0) != glow {
                continue;
            }
            pass.set_bind_group(1, &object.bind_group, &[]);
            pass.set_vertex_buffer(0, object.vertex_buffer.slice(..));
            pass.draw(0..object.vertex_count, 0..1);
        }
    }
}

pub struct SceneRenderer {
    pipeline: wgpu::RenderPipeline,
    glow_pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
}

impl SceneRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, scene: &Scene) -> Self {
        Self::with_sample_count(device, format, scene, 1)
    }

    pub fn with_sample_count(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        scene: &Scene,
        sample_count: u32,
    ) -> Self {
        assert!(
            matches!(sample_count, 1 | 4),
            "Only 1x and 4x sampling are supported"
        );
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wireframe.wgsl"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../assets/shaders/wireframe.wgsl").into(),
            ),
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Camera layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<CameraUniform>() as u64
                    ),
                },
                count: None,
            }],
        });
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Camera matrix"),
            contents: bytemuck::bytes_of(&CameraUniform {
                view_projection: Mat4::IDENTITY.to_cols_array_2d(),
                position: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Camera bind group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Scene pipeline layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&scene.object_layout)],
            immediate_size: 0,
        });
        let create_pipeline = |label, blend, depth_write_enabled| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(Vertex::layout())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(depth_write_enabled),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = create_pipeline("Opaque scene pipeline", wgpu::BlendState::REPLACE, true);
        let glow_pipeline = create_pipeline(
            "Depth-tested glow pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
            false,
        );
        Self {
            pipeline,
            glow_pipeline,
            camera_buffer,
            camera_bind_group,
        }
    }

    pub fn prepare(
        &self,
        queue: &wgpu::Queue,
        view_projection: Mat4,
        camera_position: glam::Vec3,
        scene: &Scene,
    ) {
        queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::bytes_of(&CameraUniform {
                view_projection: view_projection.to_cols_array_2d(),
                position: [camera_position.x, camera_position.y, camera_position.z, 1.0],
            }),
        );
        scene.prepare(queue);
    }

    pub fn draw<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>, scene: &'pass Scene) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        scene.draw_objects(pass, false);
        pass.set_pipeline(&self.glow_pipeline);
        scene.draw_objects(pass, true);
    }
}

pub fn depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    depth_view_with_sample_count(device, width, height, 1)
}

pub fn depth_view_with_sample_count(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    sample_count: u32,
) -> wgpu::TextureView {
    assert!(
        matches!(sample_count, 1 | 4),
        "Only 1x and 4x sampling are supported"
    );
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("Scene depth"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

pub fn multisampled_color_view(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("Multisampled scene color"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 4,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Requires a graphics adapter"]
    fn multisampling_resolves_partial_triangle_coverage() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let color_features = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba8Unorm);
        let depth_features = adapter.get_texture_format_features(wgpu::TextureFormat::Depth32Float);
        if !color_features.flags.sample_count_supported(4)
            || !color_features
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
            || !depth_features.flags.sample_count_supported(4)
        {
            eprintln!("Adapter does not support 4x MSAA for the test formats");
            return;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
            ..Default::default()
        }))
        .unwrap();
        let mut scene = Scene::new(&device);
        scene
            .add_mesh(
                &device,
                &[[[-0.83, -0.78, 0.5], [0.87, -0.61, 0.5], [-0.08, 0.88, 0.5]]],
                Mat4::IDENTITY,
            )
            .unwrap();
        let size = wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("MSAA resolve test"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let resolved_view = texture.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("MSAA test pixels"),
            size: 64 * 64 * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let render = |sample_count| {
            let renderer = SceneRenderer::with_sample_count(
                &device,
                wgpu::TextureFormat::Rgba8Unorm,
                &scene,
                sample_count,
            );
            renderer.prepare(&queue, Mat4::IDENTITY, glam::Vec3::ZERO, &scene);
            let depth = depth_view_with_sample_count(&device, 64, 64, sample_count);
            let multisampled = (sample_count == 4)
                .then(|| multisampled_color_view(&device, wgpu::TextureFormat::Rgba8Unorm, 64, 64));
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: multisampled.as_ref().unwrap_or(&resolved_view),
                        depth_slice: None,
                        resolve_target: multisampled.as_ref().map(|_| &resolved_view),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.0,
                                g: 0.0,
                                b: 0.8,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                renderer.draw(&mut pass, &scene);
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(64),
                    },
                },
                size,
            );
            queue.submit([encoder.finish()]);
            let (sender, receiver) = std::sync::mpsc::channel();
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    sender.send(result).unwrap();
                });
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(std::time::Duration::from_secs(10)),
                })
                .unwrap();
            receiver.recv().unwrap().unwrap();
            let pixels = readback.slice(..).get_mapped_range().unwrap();
            let mixed = pixels
                .chunks_exact(4)
                .filter(|pixel| pixel[0] < 10 && pixel[2] > 15 && pixel[2] < 190)
                .count();
            let filtered = pixels
                .chunks_exact(4)
                .filter(|pixel| {
                    pixel[0] > 5 && pixel[0] < 190 && pixel[0] == pixel[1] && pixel[1] == pixel[2]
                })
                .count();
            drop(pixels);
            readback.unmap();
            (mixed, filtered)
        };
        let single = render(1);
        let multisampled = render(4);
        assert_eq!(
            single.0, 0,
            "single-sample background should not have partial coverage"
        );
        assert!(
            single.1 > 0,
            "wireframe edges should contain filtered transition pixels"
        );
        assert!(
            multisampled.0 > 0,
            "4x resolve should create partially covered edge pixels"
        );
        assert_eq!(render(1), single);
        assert_eq!(render(4), multisampled);

        let renderer =
            SceneRenderer::with_sample_count(&device, wgpu::TextureFormat::Rgba8Unorm, &scene, 4);
        renderer.prepare(&queue, Mat4::IDENTITY, glam::Vec3::ZERO, &scene);
        for (width, height) in [(96, 48), (32, 80)] {
            let resized = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("Resized MSAA resolve target"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let color =
                multisampled_color_view(&device, wgpu::TextureFormat::Rgba8Unorm, width, height);
            let depth = depth_view_with_sample_count(&device, width, height, 4);
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color,
                        depth_slice: None,
                        resolve_target: Some(&resized),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Discard,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                renderer.draw(&mut pass, &scene);
            }
            queue.submit([encoder.finish()]);
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(std::time::Duration::from_secs(10)),
                })
                .unwrap();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "Requires a graphics adapter"]
    fn shader_draws_objects_and_applies_camera_and_model_matrices() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
            ..Default::default()
        }))
        .unwrap();
        let mut scene = Scene::new(&device);
        let triangle = [[[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]]];
        scene.add_mesh(&device, &triangle, Mat4::IDENTITY).unwrap();
        let renderer = SceneRenderer::new(&device, wgpu::TextureFormat::Rgba8Unorm, &scene);
        let size = wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Shader test output"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let depth = depth_view(&device, 64, 64);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Shader test pixels"),
            size: 64 * 64 * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let render = |scene: &Scene, matrix: Mat4| {
            renderer.prepare(&queue, matrix, glam::Vec3::new(0.0, 0.0, 5.0), scene);
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                renderer.draw(&mut pass, scene);
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: Some(64),
                    },
                },
                size,
            );
            queue.submit([encoder.finish()]);
            let (sender, receiver) = std::sync::mpsc::channel();
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    sender.send(result).unwrap();
                });
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(std::time::Duration::from_secs(10)),
                })
                .unwrap();
            receiver.recv().unwrap().unwrap();
            let pixels = readback.slice(..).get_mapped_range().unwrap().to_vec();
            readback.unmap();
            let pixels = pixels.chunks_exact(4);
            let bright_geometry = pixels.clone().filter(|pixel| pixel[0] > 100).count();
            let brightest_red = pixels.clone().map(|pixel| pixel[0]).max().unwrap_or(0);
            let grid_lines = pixels
                .filter(|pixel| pixel[1] > 40 && u16::from(pixel[1]) > u16::from(pixel[0]) + 8)
                .count();
            (bright_geometry, grid_lines, brightest_red)
        };
        let mut camera = crate::camera::Camera::new(64, 64);
        camera.position = glam::Vec3::new(0.0, 0.0, 5.0);
        camera.rotate_local(0.0, 0.45, 0.0);
        let (single, _, _) = render(&scene, camera.view_projection());
        assert!(
            single > 50 && single < 64 * 64,
            "Expected visible shader geometry"
        );
        scene.objects[0].visible = false;
        assert_eq!(render(&scene, camera.view_projection()).0, 0);
        scene.objects[0].visible = true;
        assert_eq!(render(&scene, camera.view_projection()).0, single);
        scene.set_tint(0, [0.0, 0.0, 0.0]).unwrap();
        assert_eq!(
            render(&scene, camera.view_projection()).0,
            0,
            "Black tint must render black"
        );
        scene.set_tint(0, [1.0, 1.0, 1.0]).unwrap();
        assert!(
            render(&scene, camera.view_projection()).0 > 50,
            "White tint must remain visible"
        );
        scene.set_tint(0, [0.65, 0.3, 0.2]).unwrap();
        assert!(scene.set_emissive_tint(0, [f32::NAN, 0.0, 0.0]).is_err());
        let shaded = render(&scene, camera.view_projection()).2;
        scene.set_emissive_tint(0, [0.65, 0.3, 0.2]).unwrap();
        let emissive = render(&scene, camera.view_projection()).2;
        scene.objects[0].transform = Mat4::from_rotation_x(0.7);
        let rotated = render(&scene, camera.view_projection()).2;
        assert!(
            emissive > shaded + 5,
            "emissive tint must bypass directional shading"
        );
        assert!(
            (i16::from(emissive) - i16::from(rotated)).abs() <= 2,
            "emissive brightness must stay constant under rotation"
        );
        scene.objects[0].transform = Mat4::IDENTITY;
        scene.set_tint(0, [1.0, 1.0, 1.0]).unwrap();
        scene
            .add_mesh(
                &device,
                &triangle,
                Mat4::from_translation(glam::Vec3::new(2.3, 0.0, 0.0)),
            )
            .unwrap();
        assert!(
            render(&scene, camera.view_projection()).0 > single,
            "Added object must be drawn"
        );
        for object in &mut scene.objects {
            object.transform = Mat4::from_translation(glam::Vec3::new(20.0, 0.0, 0.0));
        }
        assert_eq!(
            render(&scene, camera.view_projection()).0,
            0,
            "Model matrices must affect drawing"
        );
        camera.position.x = 20.0;
        assert!(
            render(&scene, camera.view_projection()).0 > 50,
            "Camera movement must affect drawing"
        );

        scene.objects.clear();
        scene.add_grid(&device, 20.0).unwrap();
        assert!(scene.set_emissive_tint(0, [1.0, 1.0, 1.0]).is_err());
        camera.position = glam::Vec3::new(0.0, 6.0, 10.0);
        camera.rotate_local(0.0, -0.45, 0.0);
        let (_, visible_grid_lines, _) = render(&scene, camera.view_projection());
        assert!(
            visible_grid_lines > 20,
            "Expected visible background grid lines"
        );

        let mut asteroid_field = crate::asteroid_field::AsteroidField::new(&scene);
        asteroid_field.set_count(&mut scene, &device, 1).unwrap();
        let (asteroid_center, asteroid_radius) = asteroid_field.world_sphere(&scene, 0).unwrap();
        assert!(asteroid_radius > 0.0);
        let forward = camera.orientation() * glam::Vec3::NEG_Z;
        camera.position = asteroid_center - forward * 10.0;
        let screen_center =
            crate::coordinates::project_to_screen(&camera, asteroid_center, [64, 64]).unwrap();
        let picked = asteroid_field.pick_screen(
            &scene,
            &camera,
            [screen_center.x as f64, screen_center.y as f64],
            [64, 64],
        );
        assert_eq!(picked, Some(0));

        scene.objects.clear();
        let glow_quad = [
            [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0]],
            [[-1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
        ];
        let glow = scene.add_mesh(&device, &glow_quad, Mat4::IDENTITY).unwrap();
        assert!(
            scene
                .set_glow_tint(glow, [1.0, 0.7, 0.3], f32::NAN)
                .is_err()
        );
        scene.set_glow_tint(glow, [1.0, 0.7, 0.3], 0.8).unwrap();
        let mut glow_camera = crate::camera::Camera::new(64, 64);
        glow_camera.position = glam::Vec3::new(0.0, 0.0, 5.0);
        assert!(render(&scene, glow_camera.view_projection()).0 > 0);
        scene.set_glow_opacity(glow, 0.0).unwrap();
        assert_eq!(render(&scene, glow_camera.view_projection()).0, 0);
    }

    #[test]
    fn triangles_receive_independent_barycentric_coordinates() {
        let triangle = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
        let vertices = vertices_from_triangles(&[triangle, triangle]).unwrap();
        assert_eq!(vertices.len(), 6);
        for chunk in vertices.chunks_exact(3) {
            assert_eq!(chunk[0].barycentric, [1.0, 0.0, 0.0]);
            assert_eq!(chunk[1].barycentric, [0.0, 1.0, 0.0]);
            assert_eq!(chunk[2].barycentric, [0.0, 0.0, 1.0]);
            assert_eq!(chunk[0].position, triangle[0]);
        }
        assert_eq!(std::mem::size_of::<Vertex>(), 24);
    }

    #[test]
    fn empty_or_nonfinite_meshes_are_rejected() {
        assert!(vertices_from_triangles(&[]).is_err());
        assert!(vertices_from_triangles(&[[[f32::NAN; 3]; 3]]).is_err());
    }
}
