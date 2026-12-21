//! Binary entry point: run the `six` game.

use bevy::prelude::*;
use six::SixPlugin;

fn main() {
    App::new()
        .add_plugins(SixPlugin)
        .run();
}
