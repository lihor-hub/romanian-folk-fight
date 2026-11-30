//! ECS glue for the combat engine: the turn resource, the seeded RNG
//! resource, the HUD input hookup (plus a debug-only 1–4 keyboard mapping),
//! the AI-driven enemy reply, and the write-back of
//! [`engine::resolve_action`] results onto `Health` and `Stamina` components.

use std::time::Duration;

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::character::{Attributes, EnemyFighter, Health, PlayerFighter, Stamina};
use crate::core::{GameState, despawn_screen};
use crate::items::Equipment;
use crate::ui_widgets::focus::{FocusNavigationPlugin, FocusNavigationSet};

use super::action_palette;
use super::actions::ExtraDescriptors;
use super::ai::{self, AiProfile};
use super::effects::{ActiveEffects, EffectError, EffectiveStats, LifecycleEvent};
use super::engine::{self, CombatAction, CombatEvent};
use super::hud;
use super::pause::{self, PauseState};
use super::position::DuelPositions;

pub use super::position::CombatSide;

/// Unity-style combat cooldown: slightly longer than the current 0.4s attack
/// clip, so a readable pose lands before the next fighter acts.
pub const PRESENTATION_DELAY_SECONDS: f32 = 0.5;

/// Turn state of the running duel. Inserted once both fighters exist (the
/// faster `agilitate` opens, ties to the player) and removed when the fight
/// screen exits.
///
/// Temporary state lives exclusively in [`CombatEffects`].
/// The fighters' spacing is *not* here — the authoritative geometry is the
/// [`DuelPositions`] resource (#159), reset by the arena on fight entry and
/// mutated only through the resolver.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatTurn {
    /// Whose action is being awaited.
    pub side: CombatSide,
    /// Set when a fighter is defeated; all combat input stops.
    pub over: bool,
}

/// ECS adapter for the duel's single lifecycle owner.
#[derive(Resource, Debug, Clone, Default)]
pub struct CombatEffects(pub ActiveEffects);

/// Separate from the established combat-log/announcer/animation stream.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct EffectLifecycleEvent(pub LifecycleEvent);

/// Seeded RNG that drives every combat roll; the engine never touches
/// `thread_rng`. [`setup_combat`] seeds it from the app clock unless one was
/// already provided (tests insert a fixed seed for deterministic duels).
#[derive(Resource, Debug, Clone)]
pub struct CombatRng(pub ChaCha8Rng);

/// Presentation gate between resolved combat actions.
#[derive(Resource, Debug, Clone, Default)]
pub struct CombatPresentation {
    timer: Option<Timer>,
}

impl CombatPresentation {
    fn start(&mut self) {
        self.timer = Some(Timer::new(
            Duration::from_secs_f32(PRESENTATION_DELAY_SECONDS),
            TimerMode::Once,
        ));
    }

    /// Whether the presentation window is still blocking the next action.
    pub fn is_busy(&self) -> bool {
        self.timer
            .as_ref()
            .is_some_and(|timer| !timer.is_finished())
    }

    fn tick(&mut self, delta: Duration) {
        let Some(timer) = self.timer.as_mut() else {
            return;
        };
        timer.tick(delta);
        if timer.is_finished() {
            self.timer = None;
        }
    }
}

/// The player's chosen action for this turn. Written by the HUD action
/// buttons (and, in debug builds, the 1–4 keyboard mapping).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerActionEvent(pub CombatAction);

/// A combat event that occurred, tagged with who acted. The HUD log,
/// announcer, and FX issues consume these.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct CombatLogEvent {
    /// Who performed the action that produced this event.
    pub actor: CombatSide,
    /// The action the actor performed (the arena FX shake heavy strikes
    /// differently from regular ones).
    pub action: CombatAction,
    /// What happened.
    pub event: CombatEvent,
}

/// Resolves this frame's actions and authoritative positions before presentation.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CombatResolution;

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(pause::PausePlugin)
            .add_plugins(super::effect_ui::EffectUiPlugin)
            // #213: shared keyboard/gamepad focus navigation — see
            // `crate::ui_widgets::focus`'s module docs. `handle_action_buttons`/
            // `handle_category_buttons` below are ordered `.after(FocusNavigationSet)`
            // so a same-frame Enter/gamepad-South press (which sets
            // `Interaction::Pressed`, see `activate_focused_control`) is
            // observed by them this same `Update` pass, not one frame later —
            // the same reasoning `crate::flow::FlowIntentEmission` documents.
            .add_plugins(FocusNavigationPlugin)
            // Idempotent with ArenaPlugin's registration: the authoritative
            // duel geometry always exists, even in headless combat tests.
            // The arena resets it to the starting placement on fight entry
            // (ordered before its fighter spawn, which reads it).
            .init_resource::<DuelPositions>()
            .init_resource::<ExtraDescriptors>()
            .init_resource::<action_palette::PhonePaletteState>()
            .init_resource::<action_palette::ActionPictograms>()
            .add_systems(Startup, action_palette::load_action_pictograms)
            .add_message::<PlayerActionEvent>()
            .add_message::<CombatLogEvent>()
            .add_message::<EffectLifecycleEvent>()
            .add_systems(OnEnter(GameState::Fight), (setup_combat, hud::spawn_hud))
            .add_systems(
                OnExit(GameState::Fight),
                (
                    teardown_combat,
                    hud::teardown_hud,
                    despawn_screen::<hud::HudScreen>,
                ),
            )
            .add_systems(
                Update,
                (
                    init_turn,
                    // Combat input and the enemy reply freeze while paused
                    // (run condition, not per-system ifs); the HUD display
                    // systems below keep running under the overlay.
                    (
                        tick_presentation,
                        action_palette::handle_action_buttons.after(FocusNavigationSet),
                        resolve_player_action,
                        enemy_turn,
                    )
                        .chain()
                        .in_set(CombatResolution)
                        .run_if(in_state(PauseState::Running)),
                    hud::collect_log_lines,
                    action_palette::update_button_backgrounds,
                    action_palette::update_action_buttons,
                    action_palette::pulse_distance_chip_on_reach_hover,
                    hud::apply_responsive_hud_layout,
                    action_palette::handle_category_buttons.after(FocusNavigationSet),
                    action_palette::rebuild_action_bar_on_breakpoint_change,
                    action_palette::sync_phone_open_category,
                    action_palette::update_category_button_backgrounds,
                    hud::apply_letterbox_to_hud_root,
                    (
                        hud::update_bar_fills,
                        hud::update_labels,
                        hud::update_log_text.after(crate::ui_widgets::ScrollInputSet),
                        hud::sync_hud_palette,
                        hud::sync_hud_panel_alpha,
                    ),
                )
                    .chain()
                    .run_if(in_state(GameState::Fight)),
            );
        app.add_systems(
            PostUpdate,
            action_palette::desktop_fit::fit_desktop_banner
                .after(bevy::ui::UiSystems::Layout)
                .before(bevy::transform::TransformSystems::Propagate)
                .run_if(in_state(GameState::Fight)),
        );
        // The pre-HUD keyboard mapping stays as a debug convenience only;
        // release builds are mouse-driven through the HUD.
        #[cfg(debug_assertions)]
        app.add_systems(
            Update,
            player_input
                .after(init_turn)
                .after(tick_presentation)
                .before(resolve_player_action)
                .run_if(in_state(GameState::Fight))
                .run_if(in_state(PauseState::Running)),
        );
    }
}

/// Query for the components the resolver reads and writes on one side.
type FighterComponents<'w, 's, Side, OtherSide> = Query<
    'w,
    's,
    (
        &'static Attributes,
        &'static Equipment,
        &'static mut Health,
        &'static mut Stamina,
        &'static mut crate::spells::Mana,
        &'static crate::spells::KnownSpells,
    ),
    (With<Side>, Without<OtherSide>),
>;
type PlayerQuery<'w, 's> = FighterComponents<'w, 's, PlayerFighter, EnemyFighter>;
type EnemyQuery<'w, 's> = FighterComponents<'w, 's, EnemyFighter, PlayerFighter>;

/// Seeds the duel RNG from the app clock — unless a [`CombatRng`] already
/// exists, so tests (or a future daily-seed mode) can provide their own.
/// Also resets the phone palette's category disclosure (#199) so every
/// fight starts with no category open, even if the player left the previous
/// fight mid-disclosure, and (#213) clears keyboard/gamepad focus so a
/// previous fight's button entity (now despawned) is never left named by
/// [`InputFocus`].
fn setup_combat(
    mut commands: Commands,
    time: Res<Time>,
    rng: Option<Res<CombatRng>>,
    mut input_focus: ResMut<InputFocus>,
) {
    if rng.is_none() {
        commands.insert_resource(CombatRng(ChaCha8Rng::seed_from_u64(
            time.elapsed().as_micros() as u64,
        )));
    }
    commands.init_resource::<CombatPresentation>();
    commands.init_resource::<CombatEffects>();
    commands.insert_resource(action_palette::PhonePaletteState::default());
    input_focus.clear();
}

/// Drops the duel state so the next fight starts fresh.
fn teardown_combat(mut commands: Commands) {
    commands.remove_resource::<CombatTurn>();
    commands.remove_resource::<CombatRng>();
    commands.remove_resource::<CombatPresentation>();
    commands.remove_resource::<CombatEffects>();
}

/// Advances the presentation gate before action systems decide whether the
/// next fighter may act.
fn tick_presentation(time: Res<Time>, presentation: Option<ResMut<CombatPresentation>>) {
    if let Some(mut presentation) = presentation {
        presentation.tick(time.delta());
    }
}

/// Inserts [`CombatTurn`] once both fighters exist (they are spawned by the
/// arena's own `OnEnter` system): the fighter with higher `agilitate` opens,
/// ties go to the player.
fn init_turn(
    mut commands: Commands,
    turn: Option<Res<CombatTurn>>,
    player: Query<&Attributes, With<PlayerFighter>>,
    enemy: Query<&Attributes, (With<EnemyFighter>, Without<PlayerFighter>)>,
) {
    if turn.is_some() {
        return;
    }
    let (Ok(player), Ok(enemy)) = (player.single(), enemy.single()) else {
        return;
    };
    let side = if engine::player_acts_first(player, enemy) {
        CombatSide::Player
    } else {
        CombatSide::Enemy
    };
    commands.insert_resource(CombatTurn { side, over: false });
}

/// Debug-only keyboard mapping (the HUD buttons are the real input): 1–4 are
/// strikes/guard/rest, 5–7 are movement, and 8 is the normal strike
/// (appended so the long-standing 1–7 bindings keep their meanings). Only
/// listens on the player's turn while the duel is running.
#[cfg(debug_assertions)]
fn player_input(
    keys: Res<ButtonInput<KeyCode>>,
    turn: Option<Res<CombatTurn>>,
    presentation: Option<Res<CombatPresentation>>,
    effects: Option<Res<CombatEffects>>,
    mut actions: MessageWriter<PlayerActionEvent>,
) {
    let (Some(turn), Some(effects)) = (turn, effects) else {
        return;
    };
    if presentation
        .as_deref()
        .is_some_and(CombatPresentation::is_busy)
    {
        return;
    }
    if turn.side != CombatSide::Player || turn.over {
        return;
    }
    let mappings = [
        (KeyCode::Digit1, CombatAction::QuickStrike),
        (KeyCode::Digit2, CombatAction::HeavyStrike),
        (KeyCode::Digit3, CombatAction::Block),
        (KeyCode::Digit4, CombatAction::Rest),
        (KeyCode::Digit5, CombatAction::StepForward),
        (KeyCode::Digit6, CombatAction::StepBack),
        (KeyCode::Digit7, CombatAction::LeapForward),
        (KeyCode::Digit8, CombatAction::NormalStrike),
    ];
    for (key, action) in mappings {
        if keys.just_pressed(key) {
            if action
                .effect_restriction(&effects.0, CombatSide::Player)
                .is_none()
            {
                actions.write(PlayerActionEvent(action));
            }
            return;
        }
    }
}

/// Applies the player's chosen action; any extra queued actions this turn are
/// dropped.
#[allow(clippy::too_many_arguments)]
fn resolve_player_action(
    mut actions: MessageReader<PlayerActionEvent>,
    turn: Option<ResMut<CombatTurn>>,
    rng: Option<ResMut<CombatRng>>,
    effects: Option<ResMut<CombatEffects>>,
    mut positions: ResMut<DuelPositions>,
    presentation: Option<ResMut<CombatPresentation>>,
    mut log: MessageWriter<CombatLogEvent>,
    mut lifecycle: MessageWriter<EffectLifecycleEvent>,
    mut player: PlayerQuery,
    mut enemy: EnemyQuery,
    mut player_run: Option<ResMut<crate::creation::PlayerCharacter>>,
) {
    let (Some(mut turn), Some(mut rng), Some(mut effects)) = (turn, rng, effects) else {
        for PlayerActionEvent(action) in actions.read().copied() {
            if let CombatAction::Cast(spell) = action {
                log.write(CombatLogEvent {
                    actor: CombatSide::Player,
                    action,
                    event: CombatEvent::OutOfMana {
                        spell,
                        reason: crate::spells::CastRejection::NotLiveDuel,
                    },
                });
            }
        }
        return;
    };
    let mut presentation = presentation;
    if presentation
        .as_deref()
        .is_some_and(CombatPresentation::is_busy)
    {
        for PlayerActionEvent(action) in actions.read().copied() {
            if let CombatAction::Cast(spell) = action {
                let reason = if turn.over {
                    crate::spells::CastRejection::NotLiveDuel
                } else if turn.side != CombatSide::Player {
                    crate::spells::CastRejection::WrongTurn
                } else {
                    crate::spells::CastRejection::Busy
                };
                log.write(CombatLogEvent {
                    actor: CombatSide::Player,
                    action,
                    event: CombatEvent::OutOfMana { spell, reason },
                });
            }
        }
        return;
    }
    for PlayerActionEvent(action) in actions.read().copied() {
        if turn.side != CombatSide::Player || turn.over {
            if let CombatAction::Cast(spell) = action {
                let reason = if turn.over {
                    crate::spells::CastRejection::NotLiveDuel
                } else {
                    crate::spells::CastRejection::WrongTurn
                };
                log.write(CombatLogEvent {
                    actor: CombatSide::Player,
                    action,
                    event: CombatEvent::OutOfMana { spell, reason },
                });
            }
            continue;
        }
        let (Ok(player), Ok(enemy)) = (player.single_mut(), enemy.single_mut()) else {
            if let CombatAction::Cast(spell) = action {
                log.write(CombatLogEvent {
                    actor: CombatSide::Player,
                    action,
                    event: CombatEvent::OutOfMana {
                        spell,
                        reason: crate::spells::CastRejection::InvalidCasterState,
                    },
                });
            }
            continue;
        };
        if !apply_action(
            action,
            CombatSide::Player,
            player,
            enemy,
            &mut turn,
            &mut positions,
            &mut effects.0,
            &mut rng,
            &mut log,
            &mut lifecycle,
            player_run.as_deref_mut(),
        ) {
            continue;
        }
        if let Some(presentation) = presentation.as_deref_mut() {
            presentation.start();
        }
    }
}

/// The enemy reply, chosen by [`ai::choose_action`] from snapshots of both
/// fighters and the enemy's [`AiProfile`] (default aggression if the spawner
/// did not attach one). Waits for the presentation gate after player actions,
/// while drawing from the same seeded RNG as the resolver.
#[allow(clippy::too_many_arguments)]
fn enemy_turn(
    turn: Option<ResMut<CombatTurn>>,
    rng: Option<ResMut<CombatRng>>,
    effects: Option<ResMut<CombatEffects>>,
    mut positions: ResMut<DuelPositions>,
    presentation: Option<ResMut<CombatPresentation>>,
    mut log: MessageWriter<CombatLogEvent>,
    mut lifecycle: MessageWriter<EffectLifecycleEvent>,
    mut player: PlayerQuery,
    mut enemy: EnemyQuery,
    profile: Query<&AiProfile, With<EnemyFighter>>,
    mut player_run: Option<ResMut<crate::creation::PlayerCharacter>>,
) {
    let (Some(mut turn), Some(mut rng), Some(mut effects)) = (turn, rng, effects) else {
        return;
    };
    if turn.side != CombatSide::Enemy || turn.over {
        return;
    }
    let mut presentation = presentation;
    if presentation
        .as_deref()
        .is_some_and(CombatPresentation::is_busy)
    {
        return;
    }
    let (Ok(player), Ok(enemy)) = (player.single_mut(), enemy.single_mut()) else {
        return;
    };
    let effective_snapshot = |fighter: &FighterItem, side| {
        let base = snapshot(fighter);
        let stats = effects.0.effective_stats(
            side,
            EffectiveStats {
                attributes: base.attributes,
                damage_bonus: base.damage_bonus,
                armor: base.armor,
            },
        );
        engine::FighterState {
            attributes: stats.attributes,
            damage_bonus: stats.damage_bonus,
            armor: stats.armor,
            ..base
        }
    };
    let me = effective_snapshot(&enemy, CombatSide::Enemy);
    let foe = effective_snapshot(&player, CombatSide::Player);
    let profile = profile.single().copied().unwrap_or_else(|error| {
        warn!("no unique enemy AiProfile ({error}); using the default");
        AiProfile::default()
    });
    let action = ai::choose_action_at_separation(
        &me,
        &foe,
        &profile,
        positions.separation(),
        positions.retreat_space(CombatSide::Enemy),
        &mut rng.0,
    );
    // Keep the existing policy and its single RNG pass intact. An unavailable
    // choice must not wedge the enemy turn; only this AI caller substitutes
    // Rest. Both current restriction classes spare Rest, so it is always legal
    // (including zero gain). Reevaluate if a future class can restrict Rest.
    // Direct commands still hit the resolver's exact no-op rejection gate.
    let action = if action
        .effect_restriction(&effects.0, CombatSide::Enemy)
        .is_some()
        || (action == CombatAction::Batjocura
            && engine::validate_taunt(me.stamina, &effects.0, CombatSide::Enemy).is_err())
    {
        CombatAction::Rest
    } else {
        action
    };
    if !apply_action(
        action,
        CombatSide::Enemy,
        enemy,
        player,
        &mut turn,
        &mut positions,
        &mut effects.0,
        &mut rng,
        &mut log,
        &mut lifecycle,
        player_run.as_deref_mut(),
    ) {
        return;
    }
    if let Some(presentation) = presentation.as_deref_mut() {
        presentation.start();
    }
}

/// One side's components as yielded by a [`FighterComponents`] query.
type FighterItem<'a> = (
    &'a Attributes,
    &'a Equipment,
    Mut<'a, Health>,
    Mut<'a, Stamina>,
    Mut<'a, crate::spells::Mana>,
    &'a crate::spells::KnownSpells,
);

/// Snapshots base components and equipment, never temporary state. The owner
/// projects effective stats for AI reads and for the resolver independently.
fn snapshot(fighter: &FighterItem) -> engine::FighterState {
    let (attributes, equipment, hp, stamina, mana, known) = fighter;
    engine::FighterState {
        hp: hp.current,
        stamina: stamina.current,
        mana: mana.current,
        max_mana: mana.max,
        base_magie: attributes.magie,
        known_spells: **known,
        attributes: **attributes,
        damage_bonus: equipment.total_damage_bonus(),
        armor: equipment.total_armor(),
    }
}

/// Snapshots both fighters into pure [`engine::FighterState`]s, resolves the
/// action, writes the results back to the components and the turn resource,
/// logs every event, and passes the turn — ending the duel on `Defeated`.
///
/// The turn passes even on an [`CombatEvent::OutOfStamina`] no-op so a
/// fighter can never wedge the duel by re-trying a strike forever.
#[allow(clippy::too_many_arguments)]
fn apply_action(
    action: CombatAction,
    actor_side: CombatSide,
    actor: FighterItem,
    target: FighterItem,
    turn: &mut CombatTurn,
    positions: &mut DuelPositions,
    effects: &mut ActiveEffects,
    rng: &mut CombatRng,
    log: &mut MessageWriter<CombatLogEvent>,
    lifecycle: &mut MessageWriter<EffectLifecycleEvent>,
    player_run: Option<&mut crate::creation::PlayerCharacter>,
) -> bool {
    if let CombatAction::Cast(spell) = action
        && (turn.over || turn.side != actor_side)
    {
        let reason = if turn.over {
            crate::spells::CastRejection::NotLiveDuel
        } else {
            crate::spells::CastRejection::WrongTurn
        };
        log.write(CombatLogEvent {
            actor: actor_side,
            action,
            event: CombatEvent::OutOfMana { spell, reason },
        });
        return false;
    }
    let mut actor_state = snapshot(&actor);
    let mut target_state = snapshot(&target);
    let (_, _, mut actor_hp, mut actor_stamina, mut actor_mana, _) = actor;
    let (_, _, mut target_hp, mut target_stamina, mut target_mana, _) = target;

    let resolution = engine::resolve_action_positioned(
        &mut actor_state,
        &mut target_state,
        action,
        engine::DuelContext { positions, effects },
        actor_side,
        &mut rng.0,
    );
    let resolution = match resolution {
        Ok(resolution) => resolution,
        Err(engine::ActionError::CastUnavailable { spell, reason }) => {
            log.write(CombatLogEvent {
                actor: actor_side,
                action,
                event: CombatEvent::OutOfMana { spell, reason },
            });
            return false;
        }
        // A normal legality rejection is inert, including diagnostic/combat
        // logs. Other lifecycle failures retain the existing error handling.
        Err(
            engine::ActionError::Effect(EffectError::ActionRestricted(_))
            | engine::ActionError::ShoveUnavailable(_)
            | engine::ActionError::TauntUnavailable(_),
        ) => return false,
        // Taunt's conservative preflight rejection is entirely inert, even
        // diagnostic logs. Preserve all other actions' legacy diagnostics.
        Err(engine::ActionError::Effect(_)) if action == CombatAction::Batjocura => return false,
        Err(engine::ActionError::Effect(error)) => {
            error!("combat effect application rejected: {error:?}");
            return false;
        }
    };
    let events = resolution.combat;

    actor_hp.current = actor_state.hp;
    actor_stamina.current = actor_state.stamina;
    target_hp.current = target_state.hp;
    target_stamina.current = target_state.stamina;
    actor_mana.current = actor_state.mana;
    target_mana.current = target_state.mana;
    // Update the persistent run record in this SAME accepted application,
    // before result/autosave consumers can observe the resolved duel.
    if let Some(run) = player_run {
        let state = if actor_side == CombatSide::Player {
            actor_state
        } else {
            target_state
        };
        run.caster = crate::spells::CasterState {
            current_mana: state.mana,
            known: state.known_spells,
        };
    }
    if events.contains(&CombatEvent::Defeated) {
        turn.over = true;
    }
    for event in events {
        log.write(CombatLogEvent {
            actor: actor_side,
            action,
            event,
        });
    }
    for event in resolution.lifecycle {
        lifecycle.write(EffectLifecycleEvent(event));
    }
    turn.side = actor_side.opponent();
    true
}

#[cfg(test)]
mod tests {
    mod fire_spell;
    mod shove;
    mod taunt;
    use super::*;
    use crate::arena::ArenaPlugin;
    use crate::arena::animation::FighterClip;
    use crate::character::stats::{CRIT_PERCENT_CAP, HIT_PERCENT_MIN};
    use crate::combat::effects::{
        ActionRestriction, EffectDefinition, EffectId, GUARD, GUARD_ID, RemovalReason,
    };
    use crate::core::CorePlugin;
    use crate::creation::PlayerCharacter;
    use crate::flow::FlowPlugin;
    use crate::settings::AccessibilityPreferences;
    use bevy::state::app::StatesPlugin;
    use rand::RngExt as _;

    /// Same player build as the arena tests: putere 4 (damage 6), agilitate
    /// 2 (ties the Hoț de codru), vitalitate 4 (90 hp, 50 stamina), noroc 3.
    const PLAYER_ATTRIBUTES: Attributes = Attributes {
        putere: 4,
        agilitate: 2,
        vitalitate: 4,
        noroc: 3,
        atac: 1,
        aparare: 2,
        carisma: 1,
        magie: 0,
    };

    /// Headless app on the fight screen with a deterministic duel RNG whose
    /// first four strikes are clean hits without crits (see [`strikes_rng`]).
    fn test_app() -> App {
        test_app_with(PLAYER_ATTRIBUTES)
    }

    fn test_app_with(attributes: Attributes) -> App {
        test_app_with_build(attributes, crate::spells::CasterState::default(), 0)
    }

    fn test_app_with_build(
        attributes: Attributes,
        caster: crate::spells::CasterState,
        opponent: usize,
    ) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CorePlugin, FlowPlugin));
        app.add_plugins((ArenaPlugin, CombatPlugin));
        app.init_resource::<ButtonInput<KeyCode>>();
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(Duration::from_secs(10));
        app.insert_resource(PlayerCharacter {
            caster,
            name: "Făt-Frumos".to_string(),
            attributes,
            appearance: crate::character::PlayerAppearance::default(),
            definition: crate::character::CharacterDefinition::legacy_human(
                crate::character::PlayerAppearance::default(),
            ),
        });
        app.insert_resource(CombatRng(strikes_rng(4)));
        if opponent != 0 {
            app.insert_resource(crate::roster::LadderProgress(opponent));
        }
        app.update();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Fight);
        app.update(); // transition + OnEnter + first combat frame
        app
    }

    /// Same fixture as [`test_app_with`], with [`AccessibilityPreferences`]
    /// pinned to a chosen `reduced_motion` value -- used by the #200 timing-
    /// invariance test below. `insert_resource` unconditionally overwrites
    /// whatever `ArenaPlugin`'s `FxPlugin`/`AnimationPlugin` already
    /// idempotently initialized, regardless of plugin registration order.
    fn test_app_with_motion(attributes: Attributes, reduced_motion: bool) -> App {
        let mut app = test_app_with(attributes);
        app.insert_resource(AccessibilityPreferences {
            reduced_motion,
            high_contrast: false,
        });
        app
    }

    /// A `ChaCha8Rng` whose first `strikes` strikes are guaranteed clean
    /// hits without crits, regardless of attributes: a landed strike
    /// consumes two `0..100` rolls (hit, then crit), so the stream must
    /// alternate below the minimum hit chance / at or above the crit cap.
    fn strikes_rng(strikes: usize) -> ChaCha8Rng {
        'seed: for seed in 0..1_000_000u64 {
            let mut probe = ChaCha8Rng::seed_from_u64(seed);
            for _ in 0..strikes {
                if probe.random_range(0..100) >= HIT_PERCENT_MIN
                    || probe.random_range(0..100) < CRIT_PERCENT_CAP
                {
                    continue 'seed;
                }
            }
            return ChaCha8Rng::seed_from_u64(seed);
        }
        panic!("no seed under 1000000 lands {strikes} clean strikes");
    }

    // The keyboard mapping (and thus every key-driven test) only exists in
    // debug builds; the HUD tests cover the same resolution paths through
    // mouse input in every profile.
    #[cfg(debug_assertions)]
    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
    }

    fn turn(app: &App) -> CombatTurn {
        *app.world().resource::<CombatTurn>()
    }

    fn presentation_busy(app: &App) -> bool {
        app.world().resource::<CombatPresentation>().is_busy()
    }

    fn advance_presentation(app: &mut App) {
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(PRESENTATION_DELAY_SECONDS + 0.1),
        ));
        app.update();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
    }

    fn player_pools(app: &mut App) -> (i32, i32) {
        pools::<PlayerFighter>(app)
    }

    fn enemy_pools(app: &mut App) -> (i32, i32) {
        pools::<EnemyFighter>(app)
    }

    fn pools<M: Component>(app: &mut App) -> (i32, i32) {
        let (health, stamina) = app
            .world_mut()
            .query_filtered::<(&Health, &Stamina), With<M>>()
            .single(app.world())
            .expect("fighter exists");
        (health.current, stamina.current)
    }

    fn clip<M: Component>(app: &mut App) -> FighterClip {
        *app.world_mut()
            .query_filtered::<&FighterClip, With<M>>()
            .single(app.world())
            .expect("fighter exists")
    }

    /// Drains the enemy's stamina below the quick-strike cost, forcing the
    /// AI's deterministic Rest branch (which consumes no RNG rolls) so the
    /// player-side expectations stay exact.
    #[cfg(debug_assertions)]
    fn drain_enemy_stamina(app: &mut App) {
        let mut query = app
            .world_mut()
            .query_filtered::<&mut Stamina, With<EnemyFighter>>();
        query
            .single_mut(app.world_mut())
            .expect("enemy fighter exists")
            .current = 0;
    }

    /// Presses `key` against an inert enemy: the drain must be re-applied
    /// before every press because the forced Rest refills 20 stamina.
    #[cfg(debug_assertions)]
    fn press_vs_resting_enemy(app: &mut App, key: KeyCode) {
        drain_enemy_stamina(app);
        press(app, key);
        advance_presentation(app);
        advance_presentation(app);
    }

    #[test]
    fn the_turn_opens_with_the_player_on_an_agility_tie() {
        let mut app = test_app(); // player agilitate 2 vs Hoț de codru 2
        assert_eq!(
            turn(&app),
            CombatTurn {
                side: CombatSide::Player,
                over: false,
            }
        );
        assert_eq!(
            *app.world().resource::<DuelPositions>(),
            DuelPositions::starting(),
            "the duel opens at the starting placement"
        );
        assert_eq!(enemy_pools(&mut app), (70, 40), "enemy untouched");
    }

    #[test]
    fn a_faster_enemy_opens_the_round_and_acts_immediately() {
        let mut app = test_app_with(Attributes {
            agilitate: 1, // the Hoț de codru has 2
            ..PLAYER_ATTRIBUTES
        });
        // The enemy opened via the AI and passed the turn. Whatever it
        // chose, it paid stamina for it: the AI never Rests at full, and
        // every other action at full pools costs stamina.
        assert_eq!(turn(&app).side, CombatSide::Player);
        assert!(
            enemy_pools(&mut app).1 < 40,
            "the enemy paid stamina for its opening action"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn key_one_quick_strikes_and_the_drained_enemy_rests() {
        let mut app = test_app();
        press_vs_resting_enemy(&mut app, KeyCode::Digit1);
        // Player: hit for base damage 6, -7 stamina. Enemy reply: forced
        // Rest, +20 stamina. Turn is back with the player.
        assert_eq!(enemy_pools(&mut app), (64, 20));
        assert_eq!(player_pools(&mut app), (90, 43));
        assert_eq!(turn(&app).side, CombatSide::Player);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn enemy_reply_waits_for_the_player_presentation_window() {
        let mut app = test_app();
        drain_enemy_stamina(&mut app);
        press(&mut app, KeyCode::Digit1);
        assert_eq!(enemy_pools(&mut app), (64, 0), "player hit resolved");
        assert_eq!(player_pools(&mut app), (90, 43));
        assert_eq!(turn(&app).side, CombatSide::Enemy);
        assert!(presentation_busy(&app));

        app.update();
        assert_eq!(
            enemy_pools(&mut app),
            (64, 0),
            "zero-length frames do not release the reply"
        );
        assert_eq!(
            clip::<PlayerFighter>(&mut app),
            FighterClip::Attack,
            "the player attack is not overwritten by a same-frame reply"
        );

        advance_presentation(&mut app);
        assert_eq!(enemy_pools(&mut app), (64, 20), "enemy rested after delay");
        assert_eq!(turn(&app).side, CombatSide::Player);
        assert!(
            presentation_busy(&app),
            "enemy action now owns presentation"
        );
    }

    #[test]
    fn queued_player_actions_during_presentation_are_discarded() {
        let mut app = test_app();
        drain_enemy_stamina(&mut app);
        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::QuickStrike));
        app.update();
        assert_eq!(turn(&app).side, CombatSide::Enemy);
        assert!(presentation_busy(&app));
        let player_after_first_action = player_pools(&mut app);

        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::HeavyStrike));
        app.update();
        advance_presentation(&mut app);
        advance_presentation(&mut app);

        assert_eq!(
            player_pools(&mut app),
            player_after_first_action,
            "queued input during presentation never replays on the next player turn"
        );
        assert_eq!(turn(&app).side, CombatSide::Player);
    }

    /// Equips `id` on the fighter marked `M`; fighters spawn with an empty
    /// [`Equipment`], so this mirrors what the shop issue will do.
    #[cfg(debug_assertions)]
    fn equip<M: Component>(app: &mut App, id: crate::items::ItemId) {
        let mut query = app.world_mut().query_filtered::<&mut Equipment, With<M>>();
        query
            .single_mut(app.world_mut())
            .expect("fighter exists")
            .equip(id);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn an_equipped_weapon_raises_the_damage_written_back() {
        use crate::items::ItemId;
        let mut app = test_app();
        equip::<PlayerFighter>(&mut app, ItemId::Palos); // damage 10
        press_vs_resting_enemy(&mut app, KeyCode::Digit1);
        assert_eq!(
            enemy_pools(&mut app).0,
            54,
            "70 hp - (base damage 6 + Paloș 10)"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn equipped_armor_reduces_the_damage_written_back() {
        use crate::items::ItemId;
        let mut app = test_app();
        equip::<EnemyFighter>(&mut app, ItemId::CojocGros); // armor 2
        equip::<EnemyFighter>(&mut app, ItemId::CaciulaDeOaie); // armor 1
        press_vs_resting_enemy(&mut app, KeyCode::Digit1);
        assert_eq!(
            enemy_pools(&mut app).0,
            67,
            "70 hp - (base damage 6 - armor 3)"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn key_two_heavy_strikes_for_double_damage() {
        let mut app = test_app();
        press_vs_resting_enemy(&mut app, KeyCode::Digit2);
        assert_eq!(enemy_pools(&mut app), (58, 20), "70 hp - 2 * 6 damage");
        assert_eq!(player_pools(&mut app), (90, 39), "heavy strike costs 11");
    }

    fn positions(app: &App) -> DuelPositions {
        *app.world().resource::<DuelPositions>()
    }

    #[cfg(debug_assertions)]
    #[test]
    fn movement_actions_update_positions_and_pass_the_turn() {
        use crate::combat::position::{MIN_SEPARATION, step_distance};

        let mut app = test_app();
        press_vs_resting_enemy(&mut app, KeyCode::Digit6);
        assert_eq!(
            positions(&app).separation(),
            MIN_SEPARATION + step_distance(PLAYER_ATTRIBUTES.agilitate),
            "the step back opened exactly one of the player's own agility-scaled steps"
        );
        assert_eq!(
            positions(&app).enemy_x,
            DuelPositions::starting().enemy_x,
            "only the retreating player moved"
        );
        assert_eq!(
            turn(&app).side,
            CombatSide::Player,
            "the drained enemy rested and passed back"
        );

        press_vs_resting_enemy(&mut app, KeyCode::Digit5);
        assert_eq!(positions(&app).separation(), MIN_SEPARATION);
        assert!(positions(&app).in_melee_reach());
        assert_eq!(enemy_pools(&mut app).0, 70, "movement deals no damage");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn enemy_advances_back_after_the_player_opens_distance() {
        use crate::combat::position::{MIN_SEPARATION, step_distance};

        let mut app = test_app();
        press(&mut app, KeyCode::Digit6);
        assert_eq!(
            positions(&app).separation(),
            MIN_SEPARATION + step_distance(PLAYER_ATTRIBUTES.agilitate)
        );
        assert_eq!(turn(&app).side, CombatSide::Enemy);

        advance_presentation(&mut app);
        assert_eq!(
            positions(&app).separation(),
            MIN_SEPARATION,
            "the player steps back out of reach, then the ready enemy steps forward"
        );
        assert_eq!(turn(&app).side, CombatSide::Player);
        assert_eq!(player_pools(&mut app), (90, 50));
        assert_eq!(enemy_pools(&mut app), (70, 40));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn key_three_blocks_and_the_guard_holds_until_the_next_turn() {
        let mut app = test_app();
        press_vs_resting_enemy(&mut app, KeyCode::Digit3);
        assert_eq!(player_pools(&mut app), (90, 47), "block costs 3");
        assert!(
            app.world()
                .resource::<CombatEffects>()
                .0
                .contains(CombatSide::Player, super::super::effects::GUARD_ID)
        );
        press_vs_resting_enemy(&mut app, KeyCode::Digit4);
        assert!(
            !app.world()
                .resource::<CombatEffects>()
                .0
                .contains(CombatSide::Player, super::super::effects::GUARD_ID),
            "guard lapses on the next turn"
        );
    }

    #[test]
    fn guard_owner_survives_pause_rejection_presentation_and_opponent_boundary() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<CombatEffects>()
            .0
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        let before = app.world().resource::<CombatEffects>().0.clone();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_secs(1),
        ));
        app.world_mut()
            .resource_mut::<NextState<PauseState>>()
            .set(PauseState::Paused);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<CombatEffects>().0,
            before,
            "paused time is not an action boundary"
        );
        app.world_mut()
            .resource_mut::<NextState<PauseState>>()
            .set(PauseState::Running);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
        app.update();
        let mut query = app
            .world_mut()
            .query_filtered::<&mut Stamina, With<PlayerFighter>>();
        query.single_mut(app.world_mut()).unwrap().current = 0;
        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::QuickStrike));
        app.update();
        assert_eq!(
            turn(&app).side,
            CombatSide::Enemy,
            "legacy no-op still passes the turn"
        );
        assert_eq!(player_pools(&mut app), (90, 0));
        assert_eq!(
            app.world().resource::<CombatEffects>().0,
            before,
            "rejected strike does not advance effects"
        );
        assert!(
            app.world()
                .resource::<Messages<EffectLifecycleEvent>>()
                .is_empty()
        );
        app.update();
        assert_eq!(
            app.world().resource::<CombatEffects>().0,
            before,
            "presentation frames do not advance effects"
        );
        advance_presentation(&mut app);
        assert_eq!(turn(&app).side, CombatSide::Player);
        assert_eq!(
            app.world()
                .resource::<CombatEffects>()
                .0
                .on(CombatSide::Player)
                .collect::<Vec<_>>(),
            before.on(CombatSide::Player).collect::<Vec<_>>(),
            "the opponent's resolved action cannot tick the target's Guard"
        );
    }

    #[derive(Debug, PartialEq)]
    struct RejectedDuelState {
        pools: ((i32, i32), (i32, i32)),
        caster_pools: (crate::spells::Mana, crate::spells::Mana),
        knowledge: (crate::spells::KnownSpells, crate::spells::KnownSpells),
        run_caster: Option<crate::spells::CasterState>,
        attributes: (Attributes, Attributes),
        positions: DuelPositions,
        turn: CombatTurn,
        effects: ActiveEffects,
        rng_position: u128,
        next_roll: u32,
        presentation: String,
        clips: (FighterClip, FighterClip),
    }

    fn rejected_duel_state(app: &mut App) -> RejectedDuelState {
        let attributes = (
            *app.world_mut()
                .query_filtered::<&Attributes, With<PlayerFighter>>()
                .single(app.world())
                .unwrap(),
            *app.world_mut()
                .query_filtered::<&Attributes, With<EnemyFighter>>()
                .single(app.world())
                .unwrap(),
        );
        RejectedDuelState {
            pools: (player_pools(app), enemy_pools(app)),
            caster_pools: (
                *app.world_mut()
                    .query_filtered::<&crate::spells::Mana, With<PlayerFighter>>()
                    .single(app.world())
                    .unwrap(),
                *app.world_mut()
                    .query_filtered::<&crate::spells::Mana, With<EnemyFighter>>()
                    .single(app.world())
                    .unwrap(),
            ),
            knowledge: (
                *app.world_mut()
                    .query_filtered::<&crate::spells::KnownSpells, With<PlayerFighter>>()
                    .single(app.world())
                    .unwrap(),
                *app.world_mut()
                    .query_filtered::<&crate::spells::KnownSpells, With<EnemyFighter>>()
                    .single(app.world())
                    .unwrap(),
            ),
            run_caster: app
                .world()
                .get_resource::<PlayerCharacter>()
                .map(|player| player.caster),
            attributes,
            positions: positions(app),
            turn: turn(app),
            effects: app.world().resource::<CombatEffects>().0.clone(),
            rng_position: app.world().resource::<CombatRng>().0.get_word_pos(),
            next_roll: app
                .world()
                .resource::<CombatRng>()
                .0
                .clone()
                .random_range(0..100u32),
            presentation: format!("{:?}", app.world().resource::<CombatPresentation>()),
            clips: (clip::<PlayerFighter>(app), clip::<EnemyFighter>(app)),
        }
    }

    fn app_with_restriction(restriction: ActionRestriction) -> App {
        use crate::combat::effect_adapters::fixtures::FIGHT_DEBUFF;
        let mut app = test_app();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
        let definition = EffectDefinition {
            id: EffectId("fixture-input-restriction"),
            restrictions: match restriction {
                ActionRestriction::Movement => &[ActionRestriction::Movement],
                ActionRestriction::Strikes => &[ActionRestriction::Strikes],
                ActionRestriction::Taunts => &[ActionRestriction::Taunts],
                ActionRestriction::Spells => &[ActionRestriction::Spells],
            },
            ..FIGHT_DEBUFF
        };
        {
            let mut effects = app.world_mut().resource_mut::<CombatEffects>();
            effects
                .0
                .apply(GUARD, CombatSide::Player, CombatSide::Player)
                .unwrap();
            effects
                .0
                .apply(definition, CombatSide::Enemy, CombatSide::Player)
                .unwrap();
        }
        app.world_mut()
            .resource_mut::<Messages<CombatLogEvent>>()
            .clear();
        app.world_mut()
            .resource_mut::<Messages<EffectLifecycleEvent>>()
            .clear();
        app.world_mut()
            .resource_mut::<Messages<PlayerActionEvent>>()
            .clear();
        app
    }

    fn base_rule_snapshot<M: Component>(app: &mut App) -> engine::FighterState {
        let (attributes, equipment, hp, stamina, mana, known) = app
            .world_mut()
            .query_filtered::<(
                &Attributes,
                &Equipment,
                &Health,
                &Stamina,
                &crate::spells::Mana,
                &crate::spells::KnownSpells,
            ), With<M>>()
            .single(app.world())
            .unwrap();
        engine::FighterState {
            hp: hp.current,
            stamina: stamina.current,
            mana: mana.current,
            max_mana: mana.max,
            base_magie: attributes.magie,
            known_spells: *known,
            attributes: *attributes,
            damage_bonus: equipment.total_damage_bonus(),
            armor: equipment.total_armor(),
        }
    }

    fn enemy_strike_seed(
        enemy: &engine::FighterState,
        player: &engine::FighterState,
        profile: &AiProfile,
        positions: DuelPositions,
    ) -> (u64, CombatAction, ChaCha8Rng) {
        for seed in 0..256 {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            let action = ai::choose_action_at_separation(
                enemy,
                player,
                profile,
                positions.separation(),
                positions.retreat_space(CombatSide::Enemy),
                &mut rng,
            );
            if matches!(
                action,
                CombatAction::QuickStrike | CombatAction::NormalStrike | CombatAction::HeavyStrike
            ) {
                return (seed, action, rng);
            }
        }
        panic!("reference policy must produce a strike in this full-stamina in-reach fixture");
    }

    #[test]
    fn enemy_restrictions_fall_back_to_one_legal_rest_without_reroll_or_deadlock() {
        use crate::combat::effects::Duration as EffectDuration;
        for restriction in [ActionRestriction::Movement, ActionRestriction::Strikes] {
            let mut app = test_app();
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::ZERO,
            ));
            if restriction == ActionRestriction::Movement {
                let mut positions = app.world_mut().resource_mut::<DuelPositions>();
                positions.retreat(CombatSide::Enemy, crate::combat::position::STEP_DISTANCE);
                positions.retreat(CombatSide::Enemy, crate::combat::position::STEP_DISTANCE);
            }
            let enemy = base_rule_snapshot::<EnemyFighter>(&mut app);
            let player = base_rule_snapshot::<PlayerFighter>(&mut app);
            let profile = *app
                .world_mut()
                .query::<&AiProfile>()
                .single(app.world())
                .unwrap();
            let positions = positions(&app);
            let (seed, selected, expected_rng) = if restriction == ActionRestriction::Strikes {
                enemy_strike_seed(&enemy, &player, &profile, positions)
            } else {
                let mut rng = ChaCha8Rng::seed_from_u64(17);
                let action = ai::choose_action_at_separation(
                    &enemy,
                    &player,
                    &profile,
                    positions.separation(),
                    positions.retreat_space(CombatSide::Enemy),
                    &mut rng,
                );
                (17, action, rng)
            };
            let definition = EffectDefinition {
                id: EffectId("fixture-enemy-caller-lock"),
                restrictions: match restriction {
                    ActionRestriction::Movement => &[ActionRestriction::Movement],
                    ActionRestriction::Strikes => &[ActionRestriction::Strikes],
                    ActionRestriction::Taunts => &[ActionRestriction::Taunts],
                    ActionRestriction::Spells => &[ActionRestriction::Spells],
                },
                ..GUARD
            };
            {
                let mut owner = app.world_mut().resource_mut::<CombatEffects>();
                owner
                    .0
                    .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
                    .unwrap();
                owner
                    .0
                    .apply(definition, CombatSide::Player, CombatSide::Enemy)
                    .unwrap();
                owner
                    .0
                    .apply(
                        EffectDefinition {
                            id: EffectId("fixture-untouched-opponent"),
                            duration: EffectDuration::Actions(2),
                            ..GUARD
                        },
                        CombatSide::Player,
                        CombatSide::Player,
                    )
                    .unwrap();
                assert_eq!(
                    selected.effect_restriction(&owner.0, CombatSide::Enemy),
                    Some(restriction)
                );
            }
            app.world_mut().resource_mut::<CombatRng>().0 = ChaCha8Rng::seed_from_u64(seed);
            app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
            app.world_mut()
                .resource_mut::<Messages<CombatLogEvent>>()
                .clear();
            app.world_mut()
                .resource_mut::<Messages<EffectLifecycleEvent>>()
                .clear();
            app.update();
            assert_eq!(
                app.world().resource::<CombatTurn>().side,
                CombatSide::Player,
                "{restriction:?} must not wedge the enemy turn"
            );
            assert!(presentation_busy(&app));
            assert_eq!(
                base_rule_snapshot::<EnemyFighter>(&mut app),
                enemy,
                "full-stamina Rest is accepted even at zero gain"
            );
            assert_eq!(base_rule_snapshot::<PlayerFighter>(&mut app), player);
            assert_eq!(self::positions(&app), positions);
            assert_eq!(
                app.world().resource::<CombatRng>().0,
                expected_rng,
                "selection runs once and Rest consumes no RNG"
            );
            let logs: Vec<_> = app
                .world_mut()
                .resource_mut::<Messages<CombatLogEvent>>()
                .drain()
                .collect();
            assert!(matches!(
                logs.as_slice(),
                [CombatLogEvent {
                    actor: CombatSide::Enemy,
                    action: CombatAction::Rest,
                    event: CombatEvent::Rested { amount: 0 }
                }]
            ));
            let lifecycle: Vec<_> = app
                .world_mut()
                .resource_mut::<Messages<EffectLifecycleEvent>>()
                .drain()
                .collect();
            assert_eq!(
                lifecycle.len(),
                2,
                "enemy Guard and one-action lock expire on its accepted Rest"
            );
            for EffectLifecycleEvent(event) in lifecycle {
                assert!(
                    matches!(event, LifecycleEvent::Removed { effect, reason: RemovalReason::Expired } if effect.target == CombatSide::Enemy)
                );
            }
            let remaining: Vec<_> = app.world().resource::<CombatEffects>().0.iter().collect();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].target, CombatSide::Player);
            assert_eq!(remaining[0].remaining, EffectDuration::Actions(2));
            advance_presentation(&mut app);
            assert!(
                !presentation_busy(&app),
                "ordinary accepted-action presentation finishes"
            );
            assert_eq!(
                app.world().resource::<CombatTurn>().side,
                CombatSide::Player
            );
        }
    }

    #[test]
    fn unrestricted_enemy_matches_reference_selection_resolution_and_next_rng() {
        let mut app = test_app();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
        let mut enemy = base_rule_snapshot::<EnemyFighter>(&mut app);
        let mut player = base_rule_snapshot::<PlayerFighter>(&mut app);
        let profile = *app
            .world_mut()
            .query::<&AiProfile>()
            .single(app.world())
            .unwrap();
        let mut expected_positions = positions(&app);
        let (seed, action, mut expected_rng) =
            enemy_strike_seed(&enemy, &player, &profile, expected_positions);
        let mut expected_owner = app.world().resource::<CombatEffects>().0.clone();
        let expected = engine::resolve_action_positioned(
            &mut enemy,
            &mut player,
            action,
            engine::DuelContext {
                positions: &mut expected_positions,
                effects: &mut expected_owner,
            },
            CombatSide::Enemy,
            &mut expected_rng,
        )
        .unwrap();
        app.world_mut().resource_mut::<CombatRng>().0 = ChaCha8Rng::seed_from_u64(seed);
        app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
        app.world_mut()
            .resource_mut::<Messages<CombatLogEvent>>()
            .clear();
        app.update();
        assert_eq!(base_rule_snapshot::<EnemyFighter>(&mut app), enemy);
        assert_eq!(base_rule_snapshot::<PlayerFighter>(&mut app), player);
        assert_eq!(positions(&app), expected_positions);
        assert_eq!(app.world().resource::<CombatEffects>().0, expected_owner);
        assert_eq!(app.world().resource::<CombatRng>().0, expected_rng);
        assert_eq!(
            app.world()
                .resource::<CombatRng>()
                .0
                .clone()
                .random_range(0..100u32),
            expected_rng.random_range(0..100u32)
        );
        let actual: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<CombatLogEvent>>()
            .drain()
            .map(|event| (event.actor, event.action, event.event))
            .collect();
        let expected: Vec<_> = expected
            .combat
            .into_iter()
            .map(|event| (CombatSide::Enemy, action, event))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn direct_restricted_commands_leave_every_duel_and_presentation_stream_unchanged() {
        use CombatAction::*;
        for (restriction, actions) in [
            (
                ActionRestriction::Movement,
                [StepForward, StepBack, LeapForward],
            ),
            (
                ActionRestriction::Strikes,
                [QuickStrike, NormalStrike, HeavyStrike],
            ),
        ] {
            let mut app = app_with_restriction(restriction);
            let before = rejected_duel_state(&mut app);
            for action in actions {
                app.world_mut().write_message(PlayerActionEvent(action));
                app.update();
                assert_eq!(
                    rejected_duel_state(&mut app),
                    before,
                    "direct {action:?} must not pass the turn/start presentation/spend pools/advance effects/consume RNG"
                );
                assert!(
                    app.world()
                        .resource::<Messages<CombatLogEvent>>()
                        .is_empty()
                );
                assert!(
                    app.world()
                        .resource::<Messages<EffectLifecycleEvent>>()
                        .is_empty()
                );
            }
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    fn restricted_debug_keys_never_emit_commands_or_change_the_duel() {
        for (restriction, keys) in [
            (
                ActionRestriction::Movement,
                [KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7],
            ),
            (
                ActionRestriction::Strikes,
                [KeyCode::Digit1, KeyCode::Digit8, KeyCode::Digit2],
            ),
        ] {
            let mut app = app_with_restriction(restriction);
            let before = rejected_duel_state(&mut app);
            for key in keys {
                press(&mut app, key);
                assert!(
                    app.world()
                        .resource::<Messages<PlayerActionEvent>>()
                        .is_empty(),
                    "{key:?} must be rejected before command emission"
                );
                assert_eq!(rejected_duel_state(&mut app), before);
                assert!(
                    app.world()
                        .resource::<Messages<CombatLogEvent>>()
                        .is_empty()
                );
                assert!(
                    app.world()
                        .resource::<Messages<EffectLifecycleEvent>>()
                        .is_empty()
                );
            }
        }
    }

    #[test]
    fn full_stamina_rest_expires_guard_and_publishes_only_separate_lifecycle_messages() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<CombatEffects>()
            .0
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::Rest));
        app.update();
        assert_eq!(player_pools(&mut app), (90, 50));
        assert!(
            !app.world()
                .resource::<CombatEffects>()
                .0
                .contains(CombatSide::Player, GUARD_ID)
        );
        let lifecycle = app
            .world_mut()
            .resource_mut::<Messages<EffectLifecycleEvent>>()
            .drain()
            .collect::<Vec<_>>();
        assert!(
            matches!(lifecycle.as_slice(), [EffectLifecycleEvent(LifecycleEvent::Removed { effect, reason: RemovalReason::Expired })] if effect.definition.id == GUARD_ID)
        );
        let combat = app
            .world_mut()
            .resource_mut::<Messages<CombatLogEvent>>()
            .drain()
            .collect::<Vec<_>>();
        assert_eq!(
            combat,
            vec![CombatLogEvent {
                actor: CombatSide::Player,
                action: CombatAction::Rest,
                event: CombatEvent::Rested { amount: 0 }
            }]
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn key_four_rests_stamina_back_up_to_the_cap() {
        let mut app = test_app();
        for _ in 0..3 {
            press_vs_resting_enemy(&mut app, KeyCode::Digit2); // 3 heavy strikes: 50 -> 17
        }
        assert_eq!(player_pools(&mut app).1, 17);
        press_vs_resting_enemy(&mut app, KeyCode::Digit4);
        assert_eq!(player_pools(&mut app).1, 37, "rest restores 20");
        press_vs_resting_enemy(&mut app, KeyCode::Digit4);
        press_vs_resting_enemy(&mut app, KeyCode::Digit4);
        assert_eq!(player_pools(&mut app).1, 50, "capped at max stamina");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_strike_without_stamina_is_a_no_op_but_passes_the_turn() {
        let mut app = test_app();
        let below_cost = CombatAction::HeavyStrike.stamina_cost() - 1;
        app.world_mut()
            .query_filtered::<&mut Stamina, With<PlayerFighter>>()
            .single_mut(app.world_mut())
            .unwrap()
            .current = below_cost;
        assert_eq!(player_pools(&mut app), (90, below_cost));
        assert_eq!(
            enemy_pools(&mut app).0,
            70,
            "no setup hits change the fixture"
        );
        press_vs_resting_enemy(&mut app, KeyCode::Digit2);
        assert_eq!(enemy_pools(&mut app).0, 70, "no damage dealt");
        assert_eq!(
            player_pools(&mut app),
            (90, below_cost),
            "no HP or stamina spent"
        );
        assert_eq!(
            enemy_pools(&mut app).1,
            20,
            "the turn still passed: the drained enemy rested its reply"
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn defeat_ends_the_duel_and_stops_combat_input() {
        let mut app = test_app();
        // Quick-strike the enemy down (resting when out of stamina) while
        // keeping the enemy drained so it can only Rest and never fights
        // back; the player can never lose this race.
        for _ in 0..200 {
            if turn(&app).over {
                break;
            }
            drain_enemy_stamina(&mut app);
            let key = if player_pools(&mut app).1 >= CombatAction::QuickStrike.stamina_cost() {
                KeyCode::Digit1
            } else {
                KeyCode::Digit4
            };
            press(&mut app, key);
            advance_presentation(&mut app);
        }
        assert!(turn(&app).over, "duel ends");
        assert_eq!(enemy_pools(&mut app).0, 0, "enemy is defeated");
        assert!(player_pools(&mut app).0 > 0, "player survives");

        // Input is dead now: nothing changes anymore.
        let before = (player_pools(&mut app), enemy_pools(&mut app));
        press(&mut app, KeyCode::Digit1);
        assert_eq!((player_pools(&mut app), enemy_pools(&mut app)), before);
        assert!(turn(&app).over);
    }

    #[test]
    fn reduced_motion_movement_is_rendered_in_the_resolution_frame() {
        let mut app = test_app_with_motion(PLAYER_ATTRIBUTES, true);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
        drain_enemy_stamina(&mut app);
        let before = positions(&app);
        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::StepBack));
        app.update();
        let after = positions(&app);
        assert_ne!(before.player_x, after.player_x, "the action really moved");
        let rendered = app
            .world_mut()
            .query_filtered::<&Transform, With<PlayerFighter>>()
            .single(app.world())
            .unwrap()
            .translation
            .x;
        assert_eq!(
            rendered, after.player_x,
            "reduced motion must snap to combat truth before the frame is published"
        );
    }

    /// #159's transform-synchronization acceptance, end to end through the
    /// real ECS schedule: after every settled action of one deterministic
    /// scripted fight, each fighter's rendered `Transform.translation.x`
    /// equals the authoritative combat position, and the positions stay
    /// ordered and inside the arena across every action — including the
    /// wall pair-slide and both movement clamps. Run with `--nocapture` to
    /// print the rule-vs-rendered trace.
    #[test]
    fn a_scripted_fight_keeps_rendered_transforms_equal_to_rule_positions() {
        use crate::combat::position::ARENA_BOUNDS;

        fn fighter_x<M: Component>(app: &mut App) -> f32 {
            app.world_mut()
                .query_filtered::<&Transform, With<M>>()
                .single(app.world())
                .expect("fighter exists")
                .translation
                .x
        }

        let mut app = test_app();
        let script = [
            CombatAction::StepBack,    // 250 apart, only the player moved
            CombatAction::StepBack,    // wall pair-slide: 360 apart at the left wall
            CombatAction::StepBack,    // clamped no-op at MAX_SEPARATION
            CombatAction::LeapForward, // 220 back in: toe-to-toe again
            CombatAction::QuickStrike, // melee reachable at the equivalent separation
            CombatAction::StepForward, // clamped no-op at MIN_SEPARATION
        ];
        println!("turn | action        | rule player/enemy x | rendered player/enemy x");
        for (turn, &action) in script.iter().enumerate() {
            drain_enemy_stamina(&mut app);
            app.world_mut().write_message(PlayerActionEvent(action));
            app.update();
            advance_presentation(&mut app); // settles the 0.45s footwork/lunge
            advance_presentation(&mut app); // releases + settles the enemy reply
            let rule = *app.world().resource::<DuelPositions>();
            let rendered = (
                fighter_x::<PlayerFighter>(&mut app),
                fighter_x::<EnemyFighter>(&mut app),
            );
            println!(
                "{turn:4} | {action:?} | {:.1} / {:.1} | {:.1} / {:.1}",
                rule.player_x, rule.enemy_x, rendered.0, rendered.1
            );
            assert_eq!(
                rendered,
                (rule.player_x, rule.enemy_x),
                "turn {turn} ({action:?}): rendered transforms must equal the rule positions"
            );
            assert!(
                rule.player_x < rule.enemy_x,
                "turn {turn}: ordering holds ({rule:?})"
            );
            assert!(
                ARENA_BOUNDS.contains(rule.player_x) && ARENA_BOUNDS.contains(rule.enemy_x),
                "turn {turn}: both fighters stay inside the arena ({rule:?})"
            );
        }
        let final_positions = *app.world().resource::<DuelPositions>();
        assert!(
            final_positions.in_melee_reach(),
            "the leap brought the duel back into melee reach"
        );
        assert!(
            enemy_pools(&mut app).0 < 70,
            "the closing quick strike landed at the equivalent separation"
        );
    }

    #[test]
    fn leaving_the_fight_drops_the_combat_resources() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::FightResult);
        app.update();
        assert!(app.world().get_resource::<CombatTurn>().is_none());
        assert!(app.world().get_resource::<CombatRng>().is_none());
        assert!(app.world().get_resource::<CombatEffects>().is_none());
    }

    /// #200's critical invariant, proven end-to-end through the real ECS
    /// schedule (not just the pure `combat::engine`/`combat::ai` functions
    /// `review::gold_journey_seed` pins): with the exact same `CombatRng`
    /// seed and the exact same sequence of player actions, reduced motion
    /// changes only `arena::fx`/`arena::animation`'s *presentation*
    /// (parallax hold, no camera shake, shrunk lunge/footwork) and never
    /// the duel itself -- costs, outcomes, RNG-driven rolls (crit/hit/AI
    /// choice), and the `CombatPresentation` gating duration are all
    /// bit-for-bit identical. `advance_presentation` always waits out the
    /// full `PRESENTATION_DELAY_SECONDS` window in both runs, so a
    /// regression that made presentation gating itself motion-dependent
    /// would desync the two apps' turn order and fail this test too.
    #[test]
    fn seeded_combat_is_bit_for_bit_identical_with_and_without_reduced_motion() {
        let actions = [
            CombatAction::QuickStrike,
            CombatAction::QuickStrike,
            CombatAction::HeavyStrike,
            CombatAction::Block,
            CombatAction::QuickStrike,
        ];

        let mut full_motion = test_app_with_motion(PLAYER_ATTRIBUTES, false);
        let mut reduced_motion = test_app_with_motion(PLAYER_ATTRIBUTES, true);

        for &action in &actions {
            for app in [&mut full_motion, &mut reduced_motion] {
                if turn(app).over {
                    continue;
                }
                app.world_mut().write_message(PlayerActionEvent(action));
                app.update();
                advance_presentation(app);
                advance_presentation(app);
            }
        }

        assert_eq!(
            player_pools(&mut full_motion),
            player_pools(&mut reduced_motion),
            "player health/stamina match regardless of the motion preference"
        );
        assert_eq!(
            enemy_pools(&mut full_motion),
            enemy_pools(&mut reduced_motion),
            "enemy health/stamina (and thus every RNG-driven roll) match"
        );
        assert_eq!(
            turn(&full_motion),
            turn(&reduced_motion),
            "turn side, block flags, and over flag all match"
        );
        assert_eq!(
            positions(&full_motion),
            positions(&reduced_motion),
            "the authoritative duel positions match bit for bit"
        );
    }
}
