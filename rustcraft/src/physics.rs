//! Физика игрока (AABB 0.6×1.8, как в 1.20.1) и луч выбора блока — без зависимости от движка.
//! Единицы: блоки и секунды. Константы подобраны под ванильные значения (20 тиков/с).

use crate::block::BlockId;

/// Источник блоков для физики и лучей (мир в игре, плоский мир в тестах).
pub trait BlockSource {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId;
}

pub const HALF_WIDTH: f32 = 0.3;
pub const HEIGHT: f32 = 1.8;
pub const EYE_HEIGHT: f32 = 1.62;
pub const SNEAK_EYE_HEIGHT: f32 = 1.27;

pub const WALK_SPEED: f32 = 4.317;
pub const SPRINT_SPEED: f32 = 5.612;
pub const SNEAK_SPEED: f32 = 1.31;
pub const FLY_SPEED: f32 = 10.9;

const GRAVITY: f32 = 32.0; // 0.08 блока/тик²
const JUMP_SPEED: f32 = 9.0; // высота прыжка ≈ 1.25 блока
const TERMINAL_VELOCITY: f32 = 78.0;
const WATER_EXIT_BOOST: f32 = 6.0; // 0.3 блока/тик: толчок вверх у берега, как в оригинале
const EPS: f32 = 1e-4;
const MAX_AXIS_STEP: f32 = 0.4; // защита от «туннелирования» сквозь тонкие стены

#[derive(Clone, Copy, Default, Debug)]
pub struct MoveInput {
    pub forward: f32, // -1..1
    pub strafe: f32,  // -1..1 (вправо — плюс)
    pub yaw: f32,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

#[derive(Clone, Debug)]
pub struct Body {
    /// Позиция ног (центр по x/z).
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub on_ground: bool,
    pub in_water: bool,
    pub sneaking: bool,
    pub flying: bool,
    pub noclip: bool,
}

impl Body {
    pub fn new(pos: [f32; 3]) -> Self {
        Self { pos, vel: [0.0; 3], on_ground: false, in_water: false, sneaking: false, flying: false, noclip: false }
    }

    pub fn eye(&self) -> [f32; 3] {
        let h = if self.sneaking { SNEAK_EYE_HEIGHT } else { EYE_HEIGHT };
        [self.pos[0], self.pos[1] + h, self.pos[2]]
    }

    pub fn aabb(&self) -> ([f32; 3], [f32; 3]) {
        let [x, y, z] = self.pos;
        ([x - HALF_WIDTH, y, z - HALF_WIDTH], [x + HALF_WIDTH, y + HEIGHT, z + HALF_WIDTH])
    }

    /// Один кадр физики; внутри делится на подшаги ≤ 1/120 с.
    pub fn step<W: BlockSource + ?Sized>(&mut self, world: &W, input: &MoveInput, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let n = ((dt * 120.0).ceil() as usize).max(1);
        let h = dt / n as f32;
        for _ in 0..n {
            self.step_once(world, input, h);
        }
    }

    fn step_once<W: BlockSource + ?Sized>(&mut self, world: &W, input: &MoveInput, dt: f32) {
        self.in_water = self.water_depth(world) > 0.0;
        let flying = self.flying || self.noclip;
        self.sneaking = input.sneak && !flying;

        // --- горизонталь: желаемое направление из yaw ---
        let (s, c) = input.yaw.sin_cos();
        let (forward, right) = ([-s, -c], [c, -s]);
        let mut wish = [
            forward[0] * input.forward + right[0] * input.strafe,
            forward[1] * input.forward + right[1] * input.strafe,
        ];
        let len = (wish[0] * wish[0] + wish[1] * wish[1]).sqrt();
        if len > 1.0 {
            wish = [wish[0] / len, wish[1] / len];
        }

        let sprint = input.sprint && input.forward > 0.0 && !self.sneaking;
        let mut speed = if flying {
            if sprint { FLY_SPEED * 2.0 } else { FLY_SPEED }
        } else if self.sneaking {
            SNEAK_SPEED
        } else if sprint {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        if self.in_water && !flying {
            speed *= 0.6;
        }
        let accel = if flying {
            50.0
        } else if self.in_water {
            20.0
        } else if self.on_ground {
            60.0
        } else {
            12.0
        };

        let target = [wish[0] * speed, wish[1] * speed];
        let diff = [target[0] - self.vel[0], target[1] - self.vel[2]];
        let dist = (diff[0] * diff[0] + diff[1] * diff[1]).sqrt();
        let max_change = accel * dt;
        if dist <= max_change {
            self.vel[0] = target[0];
            self.vel[2] = target[1];
        } else {
            self.vel[0] += diff[0] / dist * max_change;
            self.vel[2] += diff[1] / dist * max_change;
        }

        // --- вертикаль ---
        if flying {
            let up = (input.jump as i32 - input.sneak as i32) as f32;
            let dv = up * 7.5 - self.vel[1];
            self.vel[1] += dv.clamp(-50.0 * dt, 50.0 * dt);
        } else if self.in_water {
            self.vel[1] *= 0.8f32.powf(dt * 20.0);
            self.vel[1] -= 3.6 * dt;
            if input.jump {
                self.vel[1] += 10.8 * dt;
            }
            self.vel[1] = self.vel[1].clamp(-4.0, 6.0);
        } else {
            if input.jump && self.on_ground {
                self.vel[1] = JUMP_SPEED;
            }
            self.vel[1] -= GRAVITY * dt;
            self.vel[1] *= 0.98f32.powf(dt * 20.0);
            self.vel[1] = self.vel[1].max(-TERMINAL_VELOCITY);
        }

        // --- перемещение с коллизиями по осям: Y, X, Z ---
        self.on_ground = false;
        if self.noclip {
            for i in 0..3 {
                self.pos[i] += self.vel[i] * dt;
            }
            return;
        }
        let v = self.vel;
        self.move_axis(world, 1, v[1] * dt);
        let hit_x = self.move_axis(world, 0, v[0] * dt);
        let hit_z = self.move_axis(world, 2, v[2] * dt);

        // Как в оригинале: в воде упёрся в стену, а на 0.6 блока выше свободно —
        // толчок вверх. Так выбираются на берег и по стенке бассейна.
        if self.in_water && !flying && (hit_x || hit_z) && self.is_free(world, [0.0, 0.6, 0.0]) {
            self.vel[1] = WATER_EXIT_BOOST;
        }
    }

    /// Глубина воды над ногами (поверхность воды на 14/16 высоты блока); 0 — не в воде.
    fn water_depth<W: BlockSource + ?Sized>(&self, world: &W) -> f32 {
        let (x, z) = (self.pos[0].floor() as i32, self.pos[2].floor() as i32);
        let mut y = self.pos[1].floor() as i32;
        if !world.block(x, y, z).is_water() {
            return 0.0;
        }
        for _ in 0..384 {
            if world.block(x, y + 1, z).is_water() {
                y += 1;
            } else {
                break;
            }
        }
        ((y as f32 + 0.875) - self.pos[1]).max(0.0)
    }

    /// Свободно ли (нет твёрдых блоков) для тела, сдвинутого на offset.
    fn is_free<W: BlockSource + ?Sized>(&self, world: &W, offset: [f32; 3]) -> bool {
        let (min, max) = self.aabb();
        let lo = [
            (min[0] + offset[0] + 1e-5).floor() as i32,
            (min[1] + offset[1] + 1e-5).floor() as i32,
            (min[2] + offset[2] + 1e-5).floor() as i32,
        ];
        let hi = [
            (max[0] + offset[0] - 1e-5).floor() as i32,
            (max[1] + offset[1] - 1e-5).floor() as i32,
            (max[2] + offset[2] - 1e-5).floor() as i32,
        ];
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if world.block(x, y, z).is_solid() {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Возвращает true, если движение упёрлось в твёрдый блок.
    fn move_axis<W: BlockSource + ?Sized>(&mut self, world: &W, axis: usize, delta: f32) -> bool {
        let mut remaining = delta;
        while remaining.abs() > 1e-7 {
            let step = remaining.clamp(-MAX_AXIS_STEP, MAX_AXIS_STEP);
            remaining -= step;
            self.pos[axis] += step;
            if self.resolve(world, axis, step) {
                self.vel[axis] = 0.0;
                if axis == 1 && step < 0.0 {
                    self.on_ground = true;
                }
                return true;
            }
        }
        false
    }

    /// Если после сдвига по оси тело пересекает твёрдые блоки — выталкивает к ближайшей грани.
    fn resolve<W: BlockSource + ?Sized>(&mut self, world: &W, axis: usize, step: f32) -> bool {
        let (min, max) = self.aabb();
        let lo = [(min[0] + 1e-5).floor() as i32, (min[1] + 1e-5).floor() as i32, (min[2] + 1e-5).floor() as i32];
        let hi = [(max[0] - 1e-5).floor() as i32, (max[1] - 1e-5).floor() as i32, (max[2] - 1e-5).floor() as i32];

        let mut best: Option<f32> = None;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    if !world.block(x, y, z).is_solid() {
                        continue;
                    }
                    let cell = [x, y, z][axis] as f32;
                    let candidate = match (axis, step > 0.0) {
                        (1, true) => cell - HEIGHT - EPS,
                        (1, false) => cell + 1.0,
                        (_, true) => cell - HALF_WIDTH - EPS,
                        (_, false) => cell + 1.0 + HALF_WIDTH + EPS,
                    };
                    best = Some(match best {
                        None => candidate,
                        Some(b) if step > 0.0 => b.min(candidate),
                        Some(b) => b.max(candidate),
                    });
                }
            }
        }
        match best {
            Some(p) => {
                self.pos[axis] = p;
                true
            }
            None => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Блок, в который попал луч.
    pub pos: [i32; 3],
    /// Нормаль грани, через которую вошёл луч (куда ставить новый блок).
    pub normal: [i32; 3],
    pub distance: f32,
}

/// Обход вокселей (Amanatides–Woo). Попадает в первый твёрдый блок; жидкости не выбираются.
pub fn raycast<W: BlockSource + ?Sized>(world: &W, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<RayHit> {
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len < 1e-6 {
        return None;
    }
    let d = [dir[0] / len, dir[1] / len, dir[2] / len];

    let mut cell = [origin[0].floor() as i32, origin[1].floor() as i32, origin[2].floor() as i32];
    let mut step = [0i32; 3];
    let mut t_max = [f32::INFINITY; 3];
    let mut t_delta = [f32::INFINITY; 3];
    for i in 0..3 {
        if d[i] > 0.0 {
            step[i] = 1;
            t_delta[i] = 1.0 / d[i];
            t_max[i] = (cell[i] as f32 + 1.0 - origin[i]) / d[i];
        } else if d[i] < 0.0 {
            step[i] = -1;
            t_delta[i] = -1.0 / d[i];
            t_max[i] = (origin[i] - cell[i] as f32) / -d[i];
        }
    }

    let mut normal = [0i32; 3];
    let mut t = 0.0f32;
    loop {
        if world.block(cell[0], cell[1], cell[2]).is_solid() {
            return Some(RayHit { pos: cell, normal, distance: t });
        }
        let axis = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        if t_max[axis] > max_dist {
            return None;
        }
        cell[axis] += step[axis];
        t = t_max[axis];
        t_max[axis] += t_delta[axis];
        normal = [0; 3];
        normal[axis] = -step[axis];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Плоский мир: всё при y <= 63 твёрдое; опционально стена при x >= wall_x.
    struct Flat {
        wall_x: Option<i32>,
    }

    impl BlockSource for Flat {
        fn block(&self, x: i32, y: i32, _z: i32) -> BlockId {
            if y <= 63 || self.wall_x.map_or(false, |w| x >= w) {
                BlockId::STONE
            } else {
                BlockId::AIR
            }
        }
    }

    #[test]
    fn falls_and_lands_on_floor() {
        let w = Flat { wall_x: None };
        let mut b = Body::new([0.5, 70.0, 0.5]);
        for _ in 0..180 {
            b.step(&w, &MoveInput::default(), 1.0 / 60.0);
        }
        assert!(b.on_ground);
        assert!((b.pos[1] - 64.0).abs() < 1e-3, "y = {}", b.pos[1]);
    }

    #[test]
    fn wall_stops_the_player() {
        let w = Flat { wall_x: Some(10) };
        let mut b = Body::new([5.5, 64.0, 0.5]);
        let input = MoveInput { forward: 1.0, yaw: -std::f32::consts::FRAC_PI_2, ..Default::default() };
        for _ in 0..240 {
            b.step(&w, &input, 1.0 / 60.0);
        }
        assert!(b.pos[0] <= 9.7001 && b.pos[0] > 9.5, "x = {}", b.pos[0]);
    }

    #[test]
    fn jump_height_is_about_vanilla() {
        let w = Flat { wall_x: None };
        let mut b = Body::new([0.5, 64.0, 0.5]);
        let input = MoveInput { jump: true, ..Default::default() };
        let mut max_h = 0.0f32;
        for _ in 0..36 {
            b.step(&w, &input, 1.0 / 60.0);
            max_h = max_h.max(b.pos[1] - 64.0);
        }
        assert!((1.0..1.5).contains(&max_h), "высота прыжка = {max_h}");
    }

    /// Бассейн глубиной 8 блоков (вода до y=63) и берег при x >= 10 (верх на y=64).
    struct Pool;

    impl BlockSource for Pool {
        fn block(&self, x: i32, y: i32, _z: i32) -> BlockId {
            if x >= 10 {
                if y <= 63 { BlockId::STONE } else { BlockId::AIR }
            } else if y <= 55 {
                BlockId::STONE
            } else if y <= 63 {
                BlockId::WATER
            } else {
                BlockId::AIR
            }
        }
    }

    #[test]
    fn climbs_out_of_water_onto_the_shore() {
        let w = Pool;
        let mut b = Body::new([5.5, 56.0, 0.5]);
        let input = MoveInput {
            forward: 1.0,
            jump: true,
            yaw: -std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        for _ in 0..480 {
            b.step(&w, &input, 1.0 / 60.0);
        }
        assert!(b.pos[0] > 10.0, "x = {}", b.pos[0]);
        assert!(b.pos[1] >= 63.99, "y = {}", b.pos[1]);
    }

    #[test]
    fn raycast_hits_floor_from_above() {
        let w = Flat { wall_x: None };
        let hit = raycast(&w, [0.5, 70.5, 0.5], [0.0, -1.0, 0.0], 20.0).expect("луч должен попасть");
        assert_eq!(hit.pos, [0, 63, 0]);
        assert_eq!(hit.normal, [0, 1, 0]);
        assert!(raycast(&w, [0.5, 70.5, 0.5], [0.0, -1.0, 0.0], 3.0).is_none());
    }
}
