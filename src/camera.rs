use std::collections::HashSet;

use glam::{Mat4, Quat, Vec2, Vec3};
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};

pub struct Camera {
    pub position: Vec3,
    orientation: Quat,
    aspect: f32,
}

impl Camera {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            position: Vec3::new(0.0, 6.0, 10.0),
            orientation: Quat::from_rotation_x(-0.45),
            aspect: width.max(1) as f32 / height.max(1) as f32,
        }
    }

    pub fn orientation(&self) -> Quat {
        self.orientation
    }

    pub fn rotate_local(&mut self, yaw: f32, pitch: f32, roll: f32) {
        let rotation =
            Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll);
        self.orientation = (self.orientation * rotation).normalize();
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.aspect = width as f32 / height as f32;
        }
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.orientation, self.position).inverse()
    }

    pub fn view_projection(&self) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(
            60.0_f32.to_radians(),
            self.aspect,
            0.1,
            1000.0,
        ) * self.view_matrix()
    }
}

pub struct CameraController {
    pub speed: f32,
    pub sensitivity: f32,
    pub roll_speed: f32,
    pressed: HashSet<KeyCode>,
    dragging: bool,
    cursor: Option<Vec2>,
}

impl Default for CameraController {
    fn default() -> Self {
        Self {
            speed: 5.0,
            sensitivity: 0.003,
            roll_speed: 1.5,
            pressed: HashSet::new(),
            dragging: false,
            cursor: None,
        }
    }
}

impl CameraController {
    pub fn handle_event(&mut self, camera: &mut Camera, event: &WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if key == KeyCode::Escape && event.state == ElementState::Pressed {
                        self.reset();
                    } else if event.state == ElementState::Pressed {
                        self.pressed.insert(key);
                    } else {
                        self.pressed.remove(&key);
                    }
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } => {
                self.dragging = *state == ElementState::Pressed;
                self.cursor = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let current = Vec2::new(position.x as f32, position.y as f32);
                if self.dragging {
                    if let Some(previous) = self.cursor {
                        let delta = current - previous;
                        camera.rotate_local(
                            -delta.x * self.sensitivity,
                            -delta.y * self.sensitivity,
                            0.0,
                        );
                    }
                }
                self.cursor = Some(current);
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) => self.reset(),
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.pressed.clear();
        self.dragging = false;
        self.cursor = None;
    }

    pub fn forget_cursor_position(&mut self) {
        self.cursor = None;
    }

    fn axis(&self, positive: KeyCode, negative: KeyCode) -> f32 {
        u8::from(self.pressed.contains(&positive)) as f32
            - u8::from(self.pressed.contains(&negative)) as f32
    }

    pub fn update(&self, camera: &mut Camera, seconds: f32) {
        camera.rotate_local(
            0.0,
            0.0,
            self.axis(KeyCode::KeyQ, KeyCode::KeyE) * self.roll_speed * seconds,
        );
        let movement = Vec3::new(
            self.axis(KeyCode::KeyD, KeyCode::KeyA),
            self.axis(KeyCode::Space, KeyCode::ControlLeft),
            self.axis(KeyCode::KeyS, KeyCode::KeyW),
        )
        .normalize_or_zero();
        let boost = if self.pressed.contains(&KeyCode::ShiftLeft)
            || self.pressed.contains(&KeyCode::ShiftRight)
        {
            3.0
        } else {
            1.0
        };
        camera.position += camera.orientation * movement * self.speed * boost * seconds;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_uses_webgpu_depth_and_y_up() {
        let mut camera = Camera::new(800, 600);
        camera.position = Vec3::ZERO;
        camera.orientation = Quat::IDENTITY;
        let projection = camera.view_projection();
        let near = projection.project_point3(Vec3::new(0.0, 0.0, -0.1));
        let far = projection.project_point3(Vec3::new(0.0, 0.0, -1000.0));
        let above = projection.project_point3(Vec3::new(0.0, 0.1, -1.0));
        assert!(near.z.abs() < 1e-5);
        assert!((far.z - 1.0).abs() < 1e-5);
        assert!(above.y > 0.0);
    }

    #[test]
    fn local_yaw_remains_effective_at_vertical_pitch() {
        let mut camera = Camera::new(800, 600);
        camera.rotate_local(0.0, std::f32::consts::FRAC_PI_2, 0.0);
        let before = camera.orientation * Vec3::NEG_Z;
        camera.rotate_local(0.2, 0.0, 0.0);
        let after = camera.orientation * Vec3::NEG_Z;
        assert!(before.distance(after) > 0.1);
        camera.rotate_local(0.0, 0.2, 0.3);
        assert!(camera.view_projection().is_finite());
    }

    #[test]
    fn repeated_rotations_preserve_orthonormal_basis() {
        let mut camera = Camera::new(800, 600);
        for _ in 0..10_000 {
            camera.rotate_local(0.03, 0.02, 0.01);
        }
        let right = camera.orientation * Vec3::X;
        let up = camera.orientation * Vec3::Y;
        let forward = camera.orientation * Vec3::NEG_Z;
        assert!((camera.orientation.length() - 1.0).abs() < 1e-5);
        assert!(right.dot(up).abs() < 1e-5);
        assert!(right.dot(forward).abs() < 1e-5);
        assert!(up.dot(forward).abs() < 1e-5);
    }

    #[test]
    fn movement_is_frame_rate_independent_and_diagonal_is_normalized() {
        let mut controller = CameraController::default();
        controller.pressed.extend([KeyCode::KeyW, KeyCode::KeyD]);
        let mut single = Camera::new(800, 600);
        let mut stepped = Camera::new(800, 600);
        let start = single.position;
        controller.update(&mut single, 1.0);
        for _ in 0..100 {
            controller.update(&mut stepped, 0.01);
        }
        assert!(single.position.distance(stepped.position) < 1e-4);
        assert!((single.position.distance(start) - controller.speed).abs() < 1e-5);
    }

    #[test]
    fn movement_follows_camera_orientation_and_reset_stops_it() {
        let mut controller = CameraController::default();
        controller.pressed.insert(KeyCode::KeyW);
        let mut camera = Camera::new(800, 600);
        camera.rotate_local(std::f32::consts::FRAC_PI_2, 0.0, 0.0);
        let start = camera.position;
        controller.update(&mut camera, 1.0);
        let expected_forward = camera.orientation * Vec3::NEG_Z;
        assert!((camera.position - start).distance(expected_forward * controller.speed) < 1e-5);
        controller.handle_event(&mut camera, &WindowEvent::Focused(false));
        let stopped = camera.position;
        controller.update(&mut camera, 1.0);
        assert_eq!(camera.position, stopped);
    }

    #[test]
    fn minimized_resize_preserves_projection_and_view_inverts_pose() {
        let mut camera = Camera::new(800, 600);
        camera.rotate_local(0.4, 0.5, 0.6);
        let projection = camera.view_projection();
        camera.resize(0, 0);
        assert_eq!(camera.view_projection(), projection);
        assert!(
            camera
                .view_matrix()
                .transform_point3(camera.position)
                .length()
                < 1e-5
        );
        camera.resize(1200, 600);
        assert_ne!(camera.view_projection(), projection);
    }
}
