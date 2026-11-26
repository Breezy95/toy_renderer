use glam::{Mat4, Quat, Vec3};

use crate::{camera::Camera, coordinates::project_to_screen, scene::Scene};

pub const MAX_ASTEROIDS: usize = 256;

struct Asteroid {
    object_index: usize,
    orbit_radius: f32,
    orbit_height: f32,
    orbit_speed: f32,
    phase: f32,
    scale: f32,
    spin_axis: Vec3,
    spin_speed: f32,
}

pub struct AsteroidField {
    first_object: usize,
    asteroids: Vec<Asteroid>,
    elapsed_seconds: f32,
}

impl AsteroidField {
    pub fn new(scene: &Scene) -> Self {
        Self {
            first_object: scene.objects.len(),
            asteroids: Vec::new(),
            elapsed_seconds: 0.0,
        }
    }

    pub fn len(&self) -> usize {
        self.asteroids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.asteroids.is_empty()
    }

    pub fn pick_screen(
        &self,
        scene: &Scene,
        camera: &Camera,
        cursor_px: [f64; 2],
        viewport_px: [u32; 2],
    ) -> Option<usize> {
        let cursor = glam::Vec2::new(cursor_px[0] as f32, cursor_px[1] as f32);
        let camera_orientation = camera.orientation();
        let camera_right = camera_orientation * Vec3::X;
        let camera_up = camera_orientation * Vec3::Y;

        self.asteroids
            .iter()
            .enumerate()
            .filter_map(|(asteroid_id, asteroid)| {
                let object = scene.objects.get(asteroid.object_index)?;
                let center = object.transform.transform_point3(Vec3::ZERO);
                let (center_px, radius) = project_sphere(
                    camera,
                    center,
                    asteroid.scale * 1.4,
                    camera_right,
                    camera_up,
                    viewport_px,
                )?;
                let hit_radius = radius.max(7.0) + 6.0;
                (cursor.distance(center_px) <= hit_radius)
                    .then_some((asteroid_id, center.distance(camera.position)))
            })
            .min_by(|left, right| left.1.total_cmp(&right.1))
            .map(|(asteroid_id, _)| asteroid_id)
    }

    pub fn world_sphere(&self, scene: &Scene, asteroid_id: usize) -> Option<(Vec3, f32)> {
        let asteroid = self.asteroids.get(asteroid_id)?;
        let object = scene.objects.get(asteroid.object_index)?;
        Some((
            object.transform.transform_point3(Vec3::ZERO),
            asteroid.scale * 1.4,
        ))
    }

    pub fn set_count(
        &mut self,
        scene: &mut Scene,
        device: &wgpu::Device,
        count: usize,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            count <= MAX_ASTEROIDS,
            "Asteroid count exceeds {MAX_ASTEROIDS}"
        );
        scene.objects.truncate(self.first_object);
        self.asteroids.clear();
        self.asteroids.reserve(count);

        for index in 0..count {
            let seed = index as u32 + 1;
            let orbit_radius = 5.0 + random_unit(seed, 0) * 17.0;
            let orbit_height = 0.35 + random_unit(seed, 1) * 4.5;
            let orbit_speed = 0.12 + random_unit(seed, 2) * 0.38;
            let phase = random_unit(seed, 3) * std::f32::consts::TAU;
            let scale = 0.25 + random_unit(seed, 4) * 0.55;
            let spin_axis = Vec3::new(
                random_unit(seed, 5) - 0.5,
                random_unit(seed, 6) - 0.5,
                random_unit(seed, 7) - 0.5,
            )
            .normalize_or_zero();
            let spin_speed = 0.3 + random_unit(seed, 8) * 1.4;
            let object_index = scene.add_mesh(
                device,
                &asteroid_triangles(seed),
                transform(
                    orbit_radius,
                    orbit_height,
                    phase,
                    self.elapsed_seconds * orbit_speed,
                    self.elapsed_seconds,
                    scale,
                    spin_axis,
                    spin_speed,
                ),
            )?;
            self.asteroids.push(Asteroid {
                object_index,
                orbit_radius,
                orbit_height,
                orbit_speed,
                phase,
                scale,
                spin_axis,
                spin_speed,
            });
        }
        self.update(scene);
        Ok(())
    }

    pub fn advance(&mut self, scene: &mut Scene, delta_seconds: f32) {
        self.elapsed_seconds += delta_seconds;
        self.update(scene);
    }

    fn update(&self, scene: &mut Scene) {
        for asteroid in &self.asteroids {
            if let Some(object) = scene.objects.get_mut(asteroid.object_index) {
                object.transform = transform(
                    asteroid.orbit_radius,
                    asteroid.orbit_height,
                    asteroid.phase,
                    self.elapsed_seconds * asteroid.orbit_speed,
                    self.elapsed_seconds,
                    asteroid.scale,
                    asteroid.spin_axis,
                    asteroid.spin_speed,
                );
            }
        }
    }
}

fn project_sphere(
    camera: &Camera,
    center: Vec3,
    radius: f32,
    camera_right: Vec3,
    camera_up: Vec3,
    viewport_px: [u32; 2],
) -> Option<(glam::Vec2, f32)> {
    let center_px = project_to_screen(camera, center, viewport_px)?;
    let projected_radius = [
        project_to_screen(camera, center + camera_right * radius, viewport_px),
        project_to_screen(camera, center + camera_up * radius, viewport_px),
    ]
    .into_iter()
    .flatten()
    .map(|point| point.distance(center_px))
    .fold(0.0_f32, f32::max);
    Some((center_px, projected_radius))
}

fn transform(
    orbit_radius: f32,
    orbit_height: f32,
    phase: f32,
    orbit_elapsed: f32,
    elapsed_seconds: f32,
    scale: f32,
    spin_axis: Vec3,
    spin_speed: f32,
) -> Mat4 {
    let angle = phase + orbit_elapsed;
    let position = Vec3::new(
        orbit_radius * angle.cos(),
        orbit_height + 0.45 * (angle * 0.37 + phase).sin(),
        orbit_radius * angle.sin(),
    );
    let rotation = Quat::from_axis_angle(spin_axis, elapsed_seconds * spin_speed + phase);
    Mat4::from_scale_rotation_translation(Vec3::splat(scale), rotation, position)
}

fn asteroid_triangles(seed: u32) -> [[[f32; 3]; 3]; 8] {
    let mut vertices = [
        Vec3::X,
        Vec3::NEG_X,
        Vec3::Y,
        Vec3::NEG_Y,
        Vec3::Z,
        Vec3::NEG_Z,
    ];
    for (index, vertex) in vertices.iter_mut().enumerate() {
        *vertex *= 0.68 + random_unit(seed, index as u32 + 17) * 0.64;
    }
    let faces = [
        [2, 0, 4],
        [2, 4, 1],
        [2, 1, 5],
        [2, 5, 0],
        [3, 4, 0],
        [3, 1, 4],
        [3, 5, 1],
        [3, 0, 5],
    ];
    faces.map(|face| face.map(|index| vertices[index].to_array()))
}

fn random_unit(seed: u32, salt: u32) -> f32 {
    let value = (seed as f32 * 127.1 + salt as f32 * 311.7).sin() * 43_758.547;
    value - value.floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_asteroid_geometry_is_finite_and_non_degenerate() {
        for triangle in asteroid_triangles(17) {
            let [a, b, c] = triangle.map(Vec3::from_array);
            assert!(a.is_finite() && b.is_finite() && c.is_finite());
            assert!((b - a).cross(c - a).length() > 0.0);
        }
    }

    #[test]
    fn object_transform_keeps_orbit_and_spin_time_independent() {
        let axis = Vec3::Y;
        let at_start = transform(8.0, 1.0, 0.0, 0.0, 0.0, 1.0, axis, 1.0);
        let orbit_only = transform(8.0, 1.0, 0.0, 1.0, 0.0, 1.0, axis, 1.0);
        let spin_only = transform(8.0, 1.0, 0.0, 0.0, 1.0, 1.0, axis, 1.0);
        assert_ne!(at_start, orbit_only);
        assert_ne!(at_start, spin_only);
    }
}
