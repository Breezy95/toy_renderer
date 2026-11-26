use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::camera::Camera;

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoordinateMode {
    #[default]
    Cartesian,
    Polar,
    Spherical,
}

impl CoordinateMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cartesian => "Cartesian",
            Self::Polar => "Polar",
            Self::Spherical => "Spherical",
        }
    }

    pub fn format(self, point: Vec3) -> String {
        match self {
            Self::Cartesian => format!("x {:.2}   y {:.2}   z {:.2}", point.x, point.y, point.z),
            Self::Polar => {
                let radius = point.x.hypot(point.z);
                let theta = point.z.atan2(point.x).to_degrees();
                format!(
                    "r {:.2}   theta {:.1} deg   y {:.2}",
                    radius, theta, point.y
                )
            }
            Self::Spherical => {
                let radius = point.length();
                let azimuth = point.z.atan2(point.x).to_degrees();
                let elevation = if radius > f32::EPSILON {
                    (point.y / radius).clamp(-1.0, 1.0).asin().to_degrees()
                } else {
                    0.0
                };
                format!(
                    "r {:.2}   theta {:.1} deg   phi {:.1} deg",
                    radius, azimuth, elevation
                )
            }
        }
    }
}

pub fn ground_point_from_screen(
    camera: &Camera,
    cursor_px: [f64; 2],
    viewport_px: [u32; 2],
) -> Option<Vec3> {
    let ray = ray_from_screen(camera, cursor_px, viewport_px)?;
    if ray.direction.y.abs() < 1e-6 {
        return None;
    }
    let distance = -ray.origin.y / ray.direction.y;
    if distance < 0.0 || !distance.is_finite() {
        return None;
    }
    let point = ray.origin + ray.direction * distance;
    point.is_finite().then_some(point)
}

pub fn ray_from_screen(camera: &Camera, cursor_px: [f64; 2], viewport_px: [u32; 2]) -> Option<Ray> {
    let [width, height] = viewport_px;
    if width == 0 || height == 0 {
        return None;
    }
    let x = 2.0 * cursor_px[0] as f32 / width as f32 - 1.0;
    let y = 1.0 - 2.0 * cursor_px[1] as f32 / height as f32;
    let inverse = camera.view_projection().inverse();
    let far = unproject(inverse, Vec4::new(x, y, 1.0, 1.0))?;
    let direction = (far - camera.position).try_normalize()?;
    Some(Ray {
        origin: camera.position,
        direction,
    })
}

pub fn project_to_screen(camera: &Camera, point: Vec3, viewport_px: [u32; 2]) -> Option<Vec2> {
    let [width, height] = viewport_px;
    if width == 0 || height == 0 {
        return None;
    }
    let clip = camera.view_projection() * point.extend(1.0);
    if clip.w <= 0.0 || !clip.is_finite() {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if ndc.z < 0.0 || ndc.z > 1.0 {
        return None;
    }
    Some(Vec2::new(
        (ndc.x + 1.0) * 0.5 * width as f32,
        (1.0 - ndc.y) * 0.5 * height as f32,
    ))
}

fn unproject(inverse_view_projection: Mat4, clip: Vec4) -> Option<Vec3> {
    let world = inverse_view_projection * clip;
    if world.w.abs() < f32::EPSILON || !world.is_finite() {
        return None;
    }
    Some(world.truncate() / world.w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinate_modes_are_consistent_at_axis_and_origin() {
        let point = Vec3::new(3.0, 4.0, 0.0);
        assert!(CoordinateMode::Cartesian.format(point).contains("x 3.00"));
        assert!(CoordinateMode::Polar.format(point).contains("r 3.00"));
        assert!(CoordinateMode::Spherical.format(point).contains("r 5.00"));
        assert!(
            CoordinateMode::Spherical
                .format(Vec3::ZERO)
                .contains("r 0.00")
        );
    }

    #[test]
    fn center_screen_ray_hits_ground_in_front_of_default_camera() {
        let camera = Camera::new(800, 600);
        let point = ground_point_from_screen(&camera, [400.0, 300.0], [800, 600]).unwrap();
        assert!(point.x.abs() < 1e-4);
        assert!(point.y.abs() < 1e-4);
        assert!(point.z < camera.position.z);
    }

    #[test]
    fn invalid_viewport_and_horizon_clicks_have_no_ground_hit() {
        let mut camera = Camera::new(800, 600);
        assert!(ground_point_from_screen(&camera, [0.0, 0.0], [0, 600]).is_none());
        camera.rotate_local(0.0, std::f32::consts::FRAC_PI_2, 0.0);
        assert!(ground_point_from_screen(&camera, [400.0, 300.0], [800, 600]).is_none());
    }

    #[test]
    fn center_ray_points_forward_and_world_projection_returns_screen_center() {
        let camera = Camera::new(800, 600);
        let ray = ray_from_screen(&camera, [400.0, 300.0], [800, 600]).unwrap();
        assert!(ray.direction.dot(camera.orientation() * -Vec3::Z) > 0.999);
        let target = camera.position + ray.direction * 10.0;
        let screen = project_to_screen(&camera, target, [800, 600]).unwrap();
        assert!(screen.distance(Vec2::new(400.0, 300.0)) < 1e-3);
    }
}
