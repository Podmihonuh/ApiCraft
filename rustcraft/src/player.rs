//! Игрок: физика и управление от первого лица, выбор/ломание/установка блоков,
//! хотбар, прицел и подсветка целевого блока. Режим пока только «Творческий»:
//! ломание мгновенное, блоки бесконечные. Выживание и инвентарь — следующий этап.

use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, PrimaryWindow};

use rustcraft::block::BlockId;
use rustcraft::chunk::{ChunkPos, MAX_Y, MIN_Y};
use rustcraft::physics::{raycast, Body, BlockSource, MoveInput, RayHit};
use rustcraft::worldgen::SEA_LEVEL;

use crate::world::{BlockEdit, Settings, VoxelWorld};

const REACH: f32 = 5.0; // дальность в творческом режиме
const REPEAT_BREAK: f32 = 0.25; // удержание ЛКМ: пауза между блоками
const REPEAT_PLACE: f32 = 0.2;
const SKY: Color = Color::srgb(0.47, 0.65, 1.0);

#[derive(Component)]
pub struct Player;

#[derive(Component, Default)]
struct Look {
    yaw: f32,
    pitch: f32,
}

#[derive(Component)]
struct PlayerBody {
    body: Body,
    spawned: bool,
    spawn_point: [f32; 3],
}

#[derive(Resource)]
struct Hotbar {
    slots: [BlockId; 9],
    selected: usize,
}

impl Default for Hotbar {
    fn default() -> Self {
        Self {
            slots: [
                BlockId::STONE,
                BlockId::DIRT,
                BlockId::GRASS_BLOCK,
                BlockId::SAND,
                BlockId::GRAVEL,
                BlockId::OAK_LOG,
                BlockId::OAK_LEAVES,
                BlockId::DEEPSLATE,
                BlockId::SNOW_BLOCK,
            ],
            selected: 0,
        }
    }
}

/// Блок под прицелом (None — луч никуда не попал).
#[derive(Resource, Default)]
struct Target(Option<RayHit>);

#[derive(Component)]
struct HotbarSlot(usize);

#[derive(Component)]
struct HotbarSwatch(usize);

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Hotbar>()
            .init_resource::<Target>()
            .add_systems(Startup, (spawn_player, spawn_ui))
            .add_systems(
                Update,
                (
                    cursor_grab,
                    find_spawn,
                    move_player,
                    hotbar_input,
                    block_interaction,
                    highlight_target,
                    update_hotbar_ui,
                    update_title,
                )
                    .chain(),
            );
    }
}

fn spawn_player(mut commands: Commands, settings: Res<Settings>) {
    let fog_end = settings.render_distance as f32 * 16.0;
    let start = [8.5, 200.0, 8.5];
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(start[0], start[1], start[2]),
        Projection::Perspective(PerspectiveProjection {
            fov: 70f32.to_radians(),
            far: 4000.0,
            ..default()
        }),
        DistanceFog {
            color: SKY,
            falloff: FogFalloff::Linear { start: fog_end * 0.6, end: fog_end },
            ..default()
        },
        Player,
        Look { yaw: 0.0, pitch: -0.2 },
        PlayerBody { body: Body::new(start), spawned: false, spawn_point: start },
    ));
}

/// Прицел и панель хотбара (9 ячеек).
fn spawn_ui(mut commands: Commands) {
    // Прицел: плюс 10×10 в центре экрана.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|root| {
            root.spawn(Node { width: Val::Px(12.0), height: Val::Px(12.0), ..default() })
                .with_children(|cross| {
                    let white = BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.8));
                    cross.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(5.0),
                            width: Val::Px(12.0),
                            height: Val::Px(2.0),
                            ..default()
                        },
                        white.clone(),
                    ));
                    cross.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(5.0),
                            top: Val::Px(0.0),
                            width: Val::Px(2.0),
                            height: Val::Px(12.0),
                            ..default()
                        },
                        white,
                    ));
                });
        });

    // Хотбар внизу по центру.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(12.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|root| {
            root.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(4.0), ..default() })
                .with_children(|bar| {
                    for i in 0..9 {
                        bar.spawn((
                            Node {
                                width: Val::Px(52.0),
                                height: Val::Px(52.0),
                                border: UiRect::all(Val::Px(3.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BorderColor(Color::srgb(0.25, 0.25, 0.25)),
                            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
                            HotbarSlot(i),
                        ))
                        .with_children(|slot| {
                            slot.spawn((
                                Node { width: Val::Px(30.0), height: Val::Px(30.0), ..default() },
                                BackgroundColor(Color::NONE),
                                HotbarSwatch(i),
                            ));
                        });
                    }
                });
        });
}

/// ЛКМ — захватить мышь, Esc — отпустить.
fn cursor_grab(
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    let Ok(mut window) = windows.get_single_mut() else { return };
    if mouse.just_pressed(MouseButton::Left) {
        window.cursor_options.grab_mode = CursorGrabMode::Locked;
        window.cursor_options.visible = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        window.cursor_options.grab_mode = CursorGrabMode::None;
        window.cursor_options.visible = true;
    }
}

/// Пока не загрузился чанк (0,0), игрок «заморожен» в небе. Потом ставим его на поверхность рядом с (8, 8).
fn find_spawn(mut players: Query<&mut PlayerBody>, world: Res<VoxelWorld>) {
    let Ok(mut pb) = players.get_single_mut() else { return };
    if pb.spawned {
        return;
    }
    let Some(chunk) = world.chunk(ChunkPos::new(0, 0)) else { return };

    let mut offsets: Vec<(i32, i32)> =
        (-4..=4).flat_map(|dx| (-4..=4).map(move |dz| (dx, dz))).collect();
    offsets.sort_by_key(|(dx, dz)| dx * dx + dz * dz);

    let mut spawn = [8.5, 250.0, 8.5]; // запасной вариант: упасть с большой высоты
    for (dx, dz) in offsets {
        let (x, z) = ((8 + dx) as usize, (8 + dz) as usize);
        // Первый твёрдый блок сверху, не считая кроны и стволов деревьев.
        let ground = (MIN_Y..MAX_Y).rev().find(|&y| {
            let b = chunk.get(x, y, z);
            b.is_solid() && b != BlockId::OAK_LEAVES && b != BlockId::OAK_LOG
        });
        let Some(ground) = ground else { continue };
        let free = (1..=3).all(|d| !chunk.get(x, ground + d, z).is_solid());
        if free {
            let y = (ground + 1).max(SEA_LEVEL + 1) as f32;
            spawn = [x as f32 + 0.5, y, z as f32 + 0.5];
            break;
        }
    }
    pb.body = Body::new(spawn);
    pb.spawn_point = spawn;
    pb.spawned = true;
}

/// WASD — ходьба, Space — прыжок, Shift — красться, Ctrl — бег.
/// F — полёт, V — «призрак» (без коллизий, на случай застревания).
fn move_player(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut motion: EventReader<MouseMotion>,
    windows: Query<&Window, With<PrimaryWindow>>,
    world: Res<VoxelWorld>,
    mut players: Query<(&mut Transform, &mut Look, &mut PlayerBody)>,
) {
    let Ok(window) = windows.get_single() else { return };
    let Ok((mut tf, mut look, mut pb)) = players.get_single_mut() else { return };

    if window.cursor_options.grab_mode == CursorGrabMode::Locked {
        for ev in motion.read() {
            look.yaw -= ev.delta.x * 0.0025;
            look.pitch = (look.pitch - ev.delta.y * 0.0025).clamp(-1.54, 1.54);
        }
    } else {
        motion.clear();
    }
    tf.rotation = Quat::from_euler(EulerRot::YXZ, look.yaw, look.pitch, 0.0);

    if !pb.spawned {
        return;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        pb.body.flying = !pb.body.flying;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        pb.body.noclip = !pb.body.noclip;
    }

    // Физика идёт только когда чанк под игроком загружен, иначе он провалится в пустоту.
    let here = ChunkPos::from_block(pb.body.pos[0].floor() as i32, pb.body.pos[2].floor() as i32);
    if world.is_loaded(here) {
        let axis = |plus: KeyCode, minus: KeyCode| (keys.pressed(plus) as i32 - keys.pressed(minus) as i32) as f32;
        let input = MoveInput {
            forward: axis(KeyCode::KeyW, KeyCode::KeyS),
            strafe: axis(KeyCode::KeyD, KeyCode::KeyA),
            yaw: look.yaw,
            jump: keys.pressed(KeyCode::Space),
            sneak: keys.pressed(KeyCode::ShiftLeft),
            sprint: keys.pressed(KeyCode::ControlLeft),
        };
        pb.body.step(&*world, &input, time.delta_secs());
    }

    // Вылетел в бездну (как в игре: ниже нижней границы мира на 64 блока) — возвращаем на спавн.
    if pb.body.pos[1] < MIN_Y as f32 - 64.0 {
        let spawn = pb.spawn_point;
        pb.body = Body::new(spawn);
    }
    tf.translation = Vec3::from(pb.body.eye());
}

/// Цифры 1–9 и колесо мыши — выбор ячейки хотбара.
fn hotbar_input(keys: Res<ButtonInput<KeyCode>>, mut wheel: EventReader<MouseWheel>, mut hotbar: ResMut<Hotbar>) {
    const DIGITS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for (i, key) in DIGITS.iter().enumerate() {
        if keys.just_pressed(*key) && hotbar.selected != i {
            hotbar.selected = i;
        }
    }
    for ev in wheel.read() {
        if ev.y > 0.0 {
            hotbar.selected = (hotbar.selected + 8) % 9;
        } else if ev.y < 0.0 {
            hotbar.selected = (hotbar.selected + 1) % 9;
        }
    }
}

fn overlaps_player(body: &Body, cell: [i32; 3]) -> bool {
    let (min, max) = body.aabb();
    (0..3).all(|i| (cell[i] as f32) < max[i] && (cell[i] as f32 + 1.0) > min[i])
}

/// ЛКМ — сломать, ПКМ — поставить, СКМ — взять блок под прицелом в текущую ячейку.
fn block_interaction(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    world: Res<VoxelWorld>,
    players: Query<(&Transform, &PlayerBody)>,
    mut target: ResMut<Target>,
    mut hotbar: ResMut<Hotbar>,
    mut edits: EventWriter<BlockEdit>,
    mut was_locked: Local<bool>,
    mut break_cd: Local<f32>,
    mut place_cd: Local<f32>,
) {
    let Ok(window) = windows.get_single() else { return };
    let Ok((tf, pb)) = players.get_single() else { return };
    if !pb.spawned {
        target.0 = None;
        return;
    }

    let dir: Vec3 = tf.forward().into();
    let hit = raycast(&*world, tf.translation.to_array(), dir.to_array(), REACH);
    if target.0 != hit {
        target.0 = hit;
    }

    // Клик, которым захватили мышь, не должен ломать блок.
    let locked = window.cursor_options.grab_mode == CursorGrabMode::Locked;
    let active = locked && *was_locked;
    *was_locked = locked;

    let dt = time.delta_secs();
    *break_cd -= dt;
    *place_cd -= dt;
    if !active {
        return;
    }
    let Some(hit) = hit else { return };

    if mouse.just_pressed(MouseButton::Left) || (mouse.pressed(MouseButton::Left) && *break_cd <= 0.0) {
        *break_cd = REPEAT_BREAK;
        edits.send(BlockEdit { x: hit.pos[0], y: hit.pos[1], z: hit.pos[2], block: BlockId::AIR });
    }

    if mouse.just_pressed(MouseButton::Middle) {
        let picked = world.block(hit.pos[0], hit.pos[1], hit.pos[2]);
        if !picked.is_air() {
            let i = hotbar.selected;
            hotbar.slots[i] = picked;
        }
    }

    if mouse.just_pressed(MouseButton::Right) || (mouse.pressed(MouseButton::Right) && *place_cd <= 0.0) {
        *place_cd = REPEAT_PLACE;
        if hit.normal != [0, 0, 0] {
            let p = [hit.pos[0] + hit.normal[0], hit.pos[1] + hit.normal[1], hit.pos[2] + hit.normal[2]];
            let free = world.block(p[0], p[1], p[2]).is_replaceable();
            let in_world = (MIN_Y..MAX_Y).contains(&p[1]);
            if free && in_world && (pb.body.noclip || !overlaps_player(&pb.body, p)) {
                edits.send(BlockEdit { x: p[0], y: p[1], z: p[2], block: hotbar.slots[hotbar.selected] });
            }
        }
    }
}

/// Чёрная рамка вокруг блока под прицелом.
fn highlight_target(mut gizmos: Gizmos, target: Res<Target>) {
    if let Some(hit) = target.0 {
        let center = Vec3::new(hit.pos[0] as f32 + 0.5, hit.pos[1] as f32 + 0.5, hit.pos[2] as f32 + 0.5);
        gizmos.cuboid(Transform::from_translation(center).with_scale(Vec3::splat(1.004)), Color::BLACK);
    }
}

fn update_hotbar_ui(
    hotbar: Res<Hotbar>,
    mut slots: Query<(&HotbarSlot, &mut BorderColor)>,
    mut swatches: Query<(&HotbarSwatch, &mut BackgroundColor)>,
) {
    if !hotbar.is_changed() {
        return;
    }
    for (slot, mut border) in &mut slots {
        border.0 = if slot.0 == hotbar.selected { Color::WHITE } else { Color::srgb(0.25, 0.25, 0.25) };
    }
    for (swatch, mut bg) in &mut swatches {
        let [r, g, b] = hotbar.slots[swatch.0].color_srgb();
        bg.0 = Color::srgb_u8(r, g, b);
    }
}

/// Мини-HUD в заголовке окна: режим, координаты, выбранный и целевой блок.
fn update_title(
    time: Res<Time>,
    mut last: Local<f32>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    players: Query<&PlayerBody>,
    hotbar: Res<Hotbar>,
    target: Res<Target>,
    world: Res<VoxelWorld>,
) {
    if time.elapsed_secs() - *last < 0.25 {
        return;
    }
    *last = time.elapsed_secs();
    let (Ok(mut window), Ok(pb)) = (windows.get_single_mut(), players.get_single()) else { return };

    let mode = if !pb.spawned {
        "загрузка мира"
    } else if pb.body.noclip {
        "призрак"
    } else if pb.body.flying {
        "полёт"
    } else if pb.body.in_water {
        "в воде"
    } else if pb.body.on_ground {
        "на земле"
    } else {
        "в воздухе"
    };
    let aimed = target
        .0
        .map(|h| world.block(h.pos[0], h.pos[1], h.pos[2]).name())
        .unwrap_or("-");
    let [x, y, z] = pb.body.pos;
    let (loaded, rendered, pending) = world.stats();
    window.title = format!(
        "Rustcraft 1.20.1 | Творческий | {mode} | XYZ {x:.1} {y:.1} {z:.1} | в руке: {} [{}/9] | цель: {aimed} | чанки {loaded}/{rendered}/{pending}",
        hotbar.slots[hotbar.selected].name(),
        hotbar.selected + 1,
    );
}
