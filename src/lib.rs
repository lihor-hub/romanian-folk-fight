//! Romanian Folk Fight — a turn-based arena RPG with Romanian folklore characters.
//!
//! Game logic lives in this library so it is unit-testable; the binary in
//! `main.rs` only configures the window and adds [`GamePlugin`].

pub mod announcer;
pub mod arena;
pub mod audio;
pub mod character;
pub mod combat;
pub mod core;
pub mod creation;
pub mod cutout;
pub mod flow;
pub mod items;
pub mod menu;
pub mod progression;
#[cfg(feature = "review")]
pub mod review;
pub mod roster;
pub mod save;
pub mod settings;
pub mod shop;
pub mod spells;
pub mod theme;
pub mod town;
pub mod ui_widgets;

use bevy::prelude::*;

/// Top-level plugin that wires up every feature plugin of the game.
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(core::CorePlugin);
        app.add_plugins(flow::FlowPlugin);
        app.add_plugins(character::CharacterPlugin);
        app.add_plugins(cutout::CutoutRigPlugin);
        app.add_plugins(menu::MenuPlugin);
        app.add_plugins(creation::CreationPlugin);
        app.add_plugins(items::ItemsPlugin);
        app.add_plugins(spells::SpellsPlugin);
        app.add_plugins(arena::ArenaPlugin);
        app.add_plugins(combat::CombatPlugin);
        app.add_plugins(announcer::AnnouncerPlugin);
        app.add_plugins(audio::GameAudioPlugin);
        app.add_plugins(progression::ProgressionPlugin);
        app.add_plugins(roster::RosterPlugin);
        app.add_plugins(save::SavePlugin);
        app.add_plugins(settings::SettingsPlugin);
        app.add_plugins(shop::ShopPlugin);
        app.add_plugins(town::TownPlugin);
        // Review-only deterministic seam (#187): only compiled in behind the
        // `review` cargo feature (see `Cargo.toml` and `src/review/mod.rs`'s
        // module docs) -- absent entirely from the ordinary build/runtime
        // path.
        #[cfg(feature = "review")]
        app.add_plugins(review::ReviewPlugin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn game_plugin_builds_without_duplicate_plugins() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin));
        app.add_plugins(GamePlugin);
    }
}
