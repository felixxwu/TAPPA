//! A car standing on flat ground, for the tests of the sounds around it.

use game::audio::Audio;
use game::Game;
use physics::car::Car;
use physics::testing::{baseline_car, synthetic_setup};
use physics::world::GameWorld;
use physics::Shape;
use synth::layer::LayerFrame;
use synth::mix::LAYERS_PER_CAR;

pub fn parked() -> Game {
    let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    let mut g = Game::new(gw, car);
    g.audio = Audio::new(&g.config, 0, false, false);
    g.fitted.set_num("sfx_layer_floor_db", -200.0).unwrap();
    g
}

#[allow(dead_code)]
pub fn layers(g: &mut Game, camera: Option<[f32; 3]>, frames: usize) -> [LayerFrame; LAYERS_PER_CAR] {
    let mut out = [LayerFrame::default(); LAYERS_PER_CAR];
    for _ in 0..frames {
        g.tick_no += 1;
        g.update_engine_audio(camera);
        out = g.audio.take_layers().expect("an audible game publishes its layers");
    }
    out
}
