//! Six — a comms-management sim for a mechanized battalion.
//! See `docs/GDD.md` for the design document.

pub mod game;

use bevy::prelude::*;
use bevy_egui::prelude::*;
use game::GamePlugin;

pub struct SixPlugin;

impl Plugin for SixPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(DefaultPlugins)
            .add_plugins(EguiPlugin::default())
            .add_plugins(GamePlugin);
    }
}
