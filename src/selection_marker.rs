use glam::{Mat4, Vec3};

use crate::scene::Scene;

pub struct SelectionMarker {
    object_index: usize,
}

impl SelectionMarker {
    pub fn add(scene: &mut Scene, device: &wgpu::Device, position: Vec3) -> anyhow::Result<Self> {
        let vertices = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ];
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
        let triangles = faces.map(|face| face.map(|index| vertices[index].to_array()));
        let object_index = scene.add_mesh(device, &triangles, marker_transform(position))?;
        Ok(Self { object_index })
    }

    pub fn set_position(&self, scene: &mut Scene, position: Vec3) {
        if let Some(object) = scene.objects.get_mut(self.object_index) {
            object.transform = marker_transform(position);
        }
    }

    pub fn hide(&self, scene: &mut Scene) {
        if let Some(object) = scene.objects.get_mut(self.object_index) {
            object.transform = Mat4::from_scale(Vec3::ZERO);
        }
    }
}

fn marker_transform(position: Vec3) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::splat(0.18),
        glam::Quat::IDENTITY,
        position + Vec3::Y * 0.18,
    )
}
