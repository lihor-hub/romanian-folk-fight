//! Native checkpoint integration, NOT the required real browser fight journey.
use super::*;
use crate::combat::{
    CombatAction, CombatTurn,
    systems::{CombatPresentation, PlayerActionEvent},
};
use crate::spells::{KnownSpells, Mana, SpellId};
use std::time::Duration;

#[test]
fn caster_checkpoint_real_paid_depletion_is_saved_at_existing_result_boundary_then_continue_and_next_fight_keep_zero()
 {
    let (mut app, cell) = journey_test_app();
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_millis(250),
    ));
    start_new_run_into_fight(&mut app, HeroPreset::Haiducul);
    assert_eq!(
        app.world()
            .resource::<PlayerCharacter>()
            .caster
            .current_mana,
        10
    );
    assert_eq!(
        stored_save(&cell)
            .unwrap()
            .player_character()
            .unwrap()
            .caster
            .current_mana,
        10
    );
    // Actual player commands and actual pending NPC replies/presentation. No
    // mana/HP/RNG/turn write makes this depletion; both accepted casts cost5.
    for expected in [5, 0] {
        assert_eq!(
            app.world().resource::<CombatTurn>().side,
            CombatSide::Player
        );
        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::Cast(
                SpellId::DescantecDeFoc,
            )));
        app.update();
        assert_eq!(
            app.world()
                .resource::<PlayerCharacter>()
                .caster
                .current_mana,
            expected,
            "same-call authoritative record observed on accepted command frame"
        );
        for _ in 0..16 {
            app.update();
            if app.world().resource::<CombatTurn>().side == CombatSide::Player
                && !app.world().resource::<CombatPresentation>().is_busy()
            {
                break;
            }
        }
        assert_eq!(current_state(&app), GameState::Fight);
        assert!(!app.world().resource::<CombatPresentation>().is_busy());
    }
    // No new unsafe per-cast autosave: the old creation checkpoint is still10.
    assert_eq!(
        stored_save(&cell)
            .unwrap()
            .player_character()
            .unwrap()
            .caster
            .current_mana,
        10
    );
    // Existing save tests intentionally synthesize ONLY the result boundary.
    // This is NOT claimed as a naturally won fight or the browser chronology.
    let opponent = app.world().resource::<LadderProgress>().opponent();
    app.insert_resource(FightOutcome::from_defeat(
        CombatSide::Player,
        opponent.level,
        opponent.is_boss,
    ));
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::FightResult);
    app.update();
    let save = stored_save(&cell).expect("existing result/reward autosave");
    assert_eq!(save.player_character().unwrap().caster.current_mana, 0);
    assert_eq!(
        save.player_character().unwrap().caster.known,
        KnownSpells::FIRE
    );
    let json = cell.lock().unwrap().clone().unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&json).unwrap()["version"],
        6
    );
    let (mut reloaded, _) = journey_test_app_with_seed(Some(&json));
    let continue_button = find_button(&mut reloaded, MenuAction::Continue);
    press_and_transition(&mut reloaded, continue_button);
    assert_eq!(current_state(&reloaded), GameState::Town);
    assert_eq!(
        reloaded
            .world()
            .resource::<PlayerCharacter>()
            .caster
            .current_mana,
        0
    );
    let enter = find_button(&mut reloaded, TownAction::EnterArena);
    press_and_transition(&mut reloaded, enter);
    assert_eq!(current_state(&reloaded), GameState::Fight);
    let mana = *reloaded
        .world_mut()
        .query_filtered::<&Mana, With<crate::character::PlayerFighter>>()
        .single(reloaded.world())
        .unwrap();
    assert_eq!(
        mana,
        Mana {
            current: 0,
            max: 10
        }
    );
    assert_eq!(
        reloaded.world().resource::<PlayerCharacter>().caster.known,
        KnownSpells::FIRE
    );
}
