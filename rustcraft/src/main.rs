mod player;
mod world;

use bevy::prelude::*;

use world::{Settings, WorldPlugin};

/// Запуск: `cargo run --release -- [seed] [дальность_прорисовки_в_чанках]`
fn main() {
    let mut args = std::env::args().skip(1);
    let seed = args.next().map(|s| parse_seed(&s)).unwrap_or(12345);
    let render_distance = args
        .next()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(8)
        .clamp(2, 32);

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.47, 0.65, 1.0)))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window { title: "Rustcraft 1.20.1".into(), ..default() }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest()), // чёткие пиксели текстур, как в игре
        )
        .add_plugins((WorldPlugin(Settings { seed, render_distance }), player::PlayerPlugin))
        .run();
}

/// Число — как есть; любая строка — через FNV-1a (как «текстовый сид» в игре).
fn parse_seed(s: &str) -> u64 {
    s.parse::<i64>().map(|v| v as u64).unwrap_or_else(|_| {
        s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    })
}
