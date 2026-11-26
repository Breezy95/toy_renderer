use rapier3d::prelude::*;

pub const HALF_WIDTH: f32 = 6.0;
pub const HALF_LENGTH: f32 = 9.0;
pub const BALL_RADIUS: f32 = 0.4;
pub const BALL_COUNT: usize = 6;

pub struct Billiards {
    pipeline: PhysicsPipeline,
    parameters: IntegrationParameters,
    islands: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    soft_bodies: SoftBodySet,
    ccd: CCDSolver,
    balls: Vec<RigidBodyHandle>,
}

impl Billiards {
    pub fn new() -> Self {
        let mut game = Self {
            pipeline: PhysicsPipeline::new(),
            parameters: IntegrationParameters::default(),
            islands: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            soft_bodies: SoftBodySet::new(),
            ccd: CCDSolver::new(),
            balls: Vec::new(),
        };
        for (center, half_extents) in [
            (
                Vector::new(-HALF_WIDTH - 0.5, 0.0, 0.0),
                Vector::new(0.5, 2.0, HALF_LENGTH + 1.0),
            ),
            (
                Vector::new(HALF_WIDTH + 0.5, 0.0, 0.0),
                Vector::new(0.5, 2.0, HALF_LENGTH + 1.0),
            ),
            (
                Vector::new(0.0, 0.0, -HALF_LENGTH - 0.5),
                Vector::new(HALF_WIDTH, 2.0, 0.5),
            ),
            (
                Vector::new(0.0, 0.0, HALF_LENGTH + 0.5),
                Vector::new(HALF_WIDTH, 2.0, 0.5),
            ),
        ] {
            game.colliders.insert(
                ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z)
                    .translation(center)
                    .friction(0.0)
                    .restitution(1.0),
            );
        }
        for position in [
            Vector::new(0.0, 0.0, 5.0),
            Vector::new(0.0, 0.0, -2.0),
            Vector::new(-0.43, 0.0, -2.76),
            Vector::new(0.43, 0.0, -2.76),
            Vector::new(-0.86, 0.0, -3.52),
            Vector::new(0.0, 0.0, -3.52),
        ] {
            let handle = game.bodies.insert(
                RigidBodyBuilder::dynamic()
                    .translation(position)
                    .enabled_translations(true, false, true)
                    .lock_rotations()
                    .can_sleep(false)
                    .ccd_enabled(true),
            );
            game.colliders.insert_with_parent(
                ColliderBuilder::ball(BALL_RADIUS)
                    .restitution(1.0)
                    .friction(0.0),
                handle,
                &mut game.bodies,
            );
            game.balls.push(handle);
        }
        game
    }

    pub fn shoot(&mut self, angle: f32, speed: f32) {
        self.bodies[self.balls[0]].set_linvel(
            Vector::new(angle.sin() * speed, 0.0, -angle.cos() * speed),
            true,
        );
    }

    pub fn step(&mut self, dt: f32) {
        self.parameters.dt = dt;
        self.pipeline.step(
            Vector::ZERO,
            &self.parameters,
            &mut self.islands,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.soft_bodies,
            &mut self.ccd,
            &(),
            &(),
        );
    }

    pub fn positions(&self) -> Vec<[f32; 2]> {
        self.balls
            .iter()
            .map(|handle| {
                let position = self.bodies[*handle].translation();
                [position.x, position.z]
            })
            .collect()
    }

    pub fn kinetic_energy(&self) -> f32 {
        self.balls
            .iter()
            .map(|handle| {
                let body = &self.bodies[*handle];
                0.5 * body.mass() * body.linvel().length_squared()
            })
            .sum()
    }
}

impl Default for Billiards {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_ball_collides_with_the_rack() {
        let mut game = Billiards::new();
        let initial_positions = game.positions();
        game.shoot(0.0, 8.0);
        for _ in 0..360 {
            game.step(1.0 / 240.0);
        }
        let positions = game.positions();
        assert!(
            positions[1..]
                .iter()
                .zip(&initial_positions[1..])
                .any(|(position, initial)| {
                    (position[0] - initial[0]).abs() + (position[1] - initial[1]).abs() > 0.05
                })
        );
    }

    #[test]
    fn ball_reflects_from_cushion() {
        let mut game = Billiards::new();
        game.shoot(std::f32::consts::FRAC_PI_2, 8.0);
        for _ in 0..240 {
            game.step(1.0 / 240.0);
        }
        assert!(game.bodies[game.balls[0]].linvel().x < 0.0);
        assert!(game.positions()[0][0] < HALF_WIDTH);
    }
}
