//! The two end-of-fight screens: the victory result screen (payout breakdown,
//! XP progress, the level-up point allocation, and the shop / next-fight
//! choice) and the game-over screen (run reset back to the main menu). Both
//! follow the button pattern from the main menu.

use bevy::prelude::*;

use crate::character::{AttributeKind, Health, PlayerFighter, Stamina, stats};
use crate::combat::hud::bar_percent;
use crate::core::{LetterboxRect, UiFont};
use crate::creation::PlayerCharacter;
use crate::flow::FlowIntent;
use crate::save::{ResumeDestination, SaveRequested};
use crate::theme::{
    BAR_TRACK, ButtonStyle, CREAM, NIGHT_BLACK, PanelTexture, STAMINA_FILL, panel_bundle,
};
use crate::ui_widgets::focus::TabGroup;
use crate::ui_widgets::{
    attribute_row::{ATTRIBUTE_CELL_WIDTH, spawn_attribute_row},
    wide_button,
};

use super::{FightOutcome, Level, LevelUpDraft, Wallet, reset_run, top_up_pool, xp_to_next};

/// Width of the result panel's content box.
const RESULT_PANEL_CONTENT_WIDTH: f32 = 300.0;
/// Padding between the result-panel content and its embroidered border.
const RESULT_PANEL_PADDING: f32 = 28.0;
/// Width of the XP progress bar after reserving both visible border insets.
const XP_BAR_WIDTH: f32 = RESULT_PANEL_CONTENT_WIDTH - 2.0 * RESULT_PANEL_PADDING;
/// Width of the level-up allocation grid: two attribute cells plus the 8px
/// wrap gap (#128), forcing the eight cells into four two-cell rows.
const ALLOCATION_GRID_WIDTH: f32 = 2.0 * ATTRIBUTE_CELL_WIDTH + 8.0;
/// Height of the XP progress bar.
const XP_BAR_HEIGHT: f32 = 12.0;

/// Marker for the victory-result screen root; despawned by
/// [`crate::core::despawn_screen`] on `OnExit(GameState::FightResult)`.
#[derive(Component)]
pub struct ResultScreen;

/// Marker for the game-over screen root; despawned on
/// `OnExit(GameState::GameOver)`.
#[derive(Component)]
pub struct GameOverScreen;

/// What a result-screen button does when pressed.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultAction {
    /// The screen's single primary action (**Continuă** →
    /// [`crate::core::GameState::Town`], #129): back to the hub, where the
    /// next fight and the (now optional) shop both live.
    Continue,
}

/// What a game-over-screen button does when pressed.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameOverAction {
    /// **Înapoi la menu** → [`GameState::MainMenu`], resetting the run.
    BackToMenu,
}

/// Marker for the level-up point-allocation panel on the result screen;
/// despawned when the allocation is confirmed (or with the whole screen).
#[derive(Component)]
pub struct AllocationPanel;

/// What a level-up allocation button does when pressed.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocateAction {
    /// Spend one unspent point on the attribute.
    Increase(AttributeKind),
    /// Refund one point allocated in this session.
    Decrease(AttributeKind),
    /// Apply the allocation to [`PlayerCharacter`] (**Confirmă**); leftover
    /// points stay on [`Level`] for later.
    Confirm,
}

/// Which piece of the allocation draft a text label displays.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocationLabel {
    /// The "points remaining" line.
    Points,
    /// One attribute's current value.
    Value(AttributeKind),
}

/// Spawns the victory screen: title, payout breakdown, wallet total, XP
/// progress towards the next level, the point-allocation panel when there
/// are unspent points, and the shop / next-fight buttons. Runs after the
/// wallet and XP were credited, so the shown totals already include the
/// award.
// A Bevy system: each parameter is a distinct ECS handle the screen needs
// (outcome, wallet, level, player, font, panel texture, the letterbox rect
// added by #125) — the same shape as `handle_allocation_actions` below.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_result_screen(
    mut commands: Commands,
    outcome: Option<Res<FightOutcome>>,
    wallet: Res<Wallet>,
    level: Res<Level>,
    player: Option<Res<PlayerCharacter>>,
    ui_font: Res<UiFont>,
    panel_texture: Res<PanelTexture>,
    letterbox: Res<LetterboxRect>,
) {
    let (reward, xp) = match outcome {
        Some(outcome) => (outcome.reward, outcome.xp),
        None => {
            warn!("entered GameState::FightResult without a FightOutcome; showing zeros");
            (0, 0)
        }
    };
    // A fresh allocation draft over the confirmed build; unspent points from
    // earlier fights are offered again until they are finally spent.
    let draft = player
        .filter(|_| level.unspent_points > 0)
        .map(|player| LevelUpDraft::new(player.attributes, level.unspent_points));
    commands
        .spawn((screen_root(&letterbox), ResultScreen))
        .with_children(|screen| {
            screen
                .spawn((
                    panel_bundle(
                        &panel_texture,
                        Node {
                            // #250: size the panel as a content box, not as
                            // the XP bar itself. The 300px content box holds
                            // the 244px track plus both 28px visible insets.
                            // The screen shell supplies horizontal scrolling
                            // when a viewport is narrower than that contract.
                            box_sizing: BoxSizing::ContentBox,
                            width: Val::Px(RESULT_PANEL_CONTENT_WIDTH),
                            // Preserve room for the XP bar plus both content
                            // insets; the screen shell scrolls when needed.
                            flex_shrink: 0.0,
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(16.0),
                            padding: UiRect::all(Val::Px(RESULT_PANEL_PADDING)),
                            ..default()
                        },
                    ),
                    // #216: one shared focus region for the whole result
                    // panel (including the level-up allocation rows) — see
                    // `crate::ui_widgets::focus`'s registration API.
                    TabGroup::new(0),
                ))
                .with_children(|parent| {
                    parent.spawn(screen_title("Victorie!", &ui_font));
                    parent.spawn(screen_line(
                        format!("Recompensă: {reward} galbeni"),
                        &ui_font,
                    ));
                    parent.spawn(screen_line(format!("Experiență: {xp} XP"), &ui_font));
                    parent.spawn(screen_line(
                        format!("Pungă: {} galbeni", wallet.0),
                        &ui_font,
                    ));
                    parent.spawn(screen_line(
                        format!(
                            "Nivel {} — XP: {}/{}",
                            level.level,
                            level.xp,
                            xp_to_next(level.level)
                        ),
                        &ui_font,
                    ));
                    parent.spawn(xp_bar(&level));
                    if let Some(draft) = &draft {
                        spawn_allocation_panel(parent, draft, &ui_font);
                    }
                    parent
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(16.0),
                            // Bevy's intrinsic panel height does not include
                            // the panel's own bottom padding. Make that inset
                            // explicit in the action group's outer size so
                            // the final button stays above the embroidery.
                            margin: UiRect::bottom(Val::Px(RESULT_PANEL_PADDING)),
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|actions| {
                            // #129: one dominant primary action per the
                            // screen contract — the shop and the next fight
                            // are both reached through the town hub now.
                            actions
                                .spawn((wide_button("Continuă", &ui_font), ResultAction::Continue));
                        });
                });
        });
    if let Some(draft) = draft {
        commands.insert_resource(draft);
    }
}

/// The XP progress bar: a carved-wood track with a thin gold edge and a fill
/// sized to the progress towards the next level (same visual language as the
/// HUD pool bars).
fn xp_bar(level: &Level) -> impl Bundle {
    let percent = bar_percent(level.xp as i32, xp_to_next(level.level) as i32);
    (
        Node {
            width: Val::Px(XP_BAR_WIDTH),
            height: Val::Px(XP_BAR_HEIGHT),
            border: UiRect::all(Val::Px(1.5)),
            ..default()
        },
        BackgroundColor(BAR_TRACK),
        BorderColor::all(crate::theme::GOLD),
        children![(
            Node {
                width: Val::Percent(percent),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(STAMINA_FILL),
        )],
    )
}

/// The "points remaining" label text of the allocation panel.
fn points_text(draft: &LevelUpDraft) -> String {
    format!("Puncte de atribut: {}", draft.points_remaining())
}

/// Spawns the level-up allocation panel: the points-remaining line, one
/// shared attribute row per attribute (the same widget as the creation
/// screen), and the confirm button.
fn spawn_allocation_panel(
    parent: &mut ChildSpawnerCommands,
    draft: &LevelUpDraft,
    ui_font: &UiFont,
) {
    parent
        .spawn((
            AllocationPanel,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0),
                margin: UiRect::vertical(Val::Px(8.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(points_text(draft)),
                ui_font.text_font(24.0),
                TextColor(CREAM),
                AllocationLabel::Points,
            ));
            // #128: eight compact attribute cells, two per row (mirroring
            // the creation deck's grid), so the level-up panel stays inside
            // the scrollable result column instead of doubling in height.
            panel
                .spawn(Node {
                    width: Val::Px(ALLOCATION_GRID_WIDTH),
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    column_gap: Val::Px(8.0),
                    row_gap: Val::Px(6.0),
                    ..default()
                })
                .with_children(|grid| {
                    for kind in AttributeKind::ALL {
                        spawn_attribute_row(
                            grid,
                            kind,
                            draft.get(kind),
                            AllocateAction::Decrease(kind),
                            AllocateAction::Increase(kind),
                            AllocationLabel::Value(kind),
                            ui_font,
                        );
                    }
                });
            panel.spawn((wide_button("Confirmă", ui_font), AllocateAction::Confirm));
        });
}

/// Spawns the game-over screen: epitaph, the run's galbeni total, and the
/// back-to-menu button.
pub(super) fn spawn_game_over_screen(
    mut commands: Commands,
    wallet: Res<Wallet>,
    ui_font: Res<UiFont>,
    letterbox: Res<LetterboxRect>,
) {
    commands
        .spawn((
            screen_root(&letterbox),
            GameOverScreen,
            // #216: one shared focus region for the game-over screen — see
            // `crate::ui_widgets::focus`'s registration API.
            TabGroup::new(0),
        ))
        .with_children(|parent| {
            parent.spawn(screen_title("Ai fost răpus…", &ui_font));
            parent.spawn(screen_line(
                format!("Galbeni strânși: {}", wallet.0),
                &ui_font,
            ));
            parent.spawn((
                wide_button("Înapoi la menu", &ui_font),
                GameOverAction::BackToMenu,
            ));
        });
}

/// Centered column constrained to the letterboxed stage rect (#125) rather
/// than the full window, so the result/game-over dialog never bleeds past
/// the same 4:3 bounds the arena art and the combat HUD use.
///
/// Scrollable (#216, #31's `Scrollable` pattern): on a short viewport (200%
/// desktop zoom halves the CSS-pixel height) the result panel is taller
/// than the stage rect -- wheel/touch scroll it for pointer users, and the
/// shared focus widget's scroll-into-view does for keyboard users.
fn screen_root(letterbox: &LetterboxRect) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(letterbox.position.x),
            top: Val::Px(letterbox.position.y),
            width: Val::Px(letterbox.size.x),
            height: Val::Px(letterbox.size.y),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: Val::Px(16.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(NIGHT_BLACK),
        ScrollPosition::default(),
        crate::ui_widgets::Scrollable,
    )
}

/// Query filter: either end-of-fight screen's root node.
type ResultOrGameOverRoot = Or<(With<ResultScreen>, With<GameOverScreen>)>;

/// Re-fits the result/game-over screen root to [`LetterboxRect`] whenever it
/// changes (a window resize on either screen) — the result-dialog
/// counterpart of the combat HUD's own resize handling (#125).
pub(super) fn resize_result_screens(
    letterbox: Res<LetterboxRect>,
    mut roots: Query<&mut Node, ResultOrGameOverRoot>,
) {
    if !letterbox.is_changed() {
        return;
    }
    for mut node in &mut roots {
        node.left = Val::Px(letterbox.position.x);
        node.top = Val::Px(letterbox.position.y);
        node.width = Val::Px(letterbox.size.x);
        node.height = Val::Px(letterbox.size.y);
    }
}

/// Large screen title with the same styling as the main-menu title.
fn screen_title(label: &str, ui_font: &UiFont) -> impl Bundle {
    (
        Text::new(label),
        ui_font.text_font_bold(56.0),
        TextColor(CREAM),
        Node {
            margin: UiRect::bottom(Val::Px(32.0)),
            ..default()
        },
    )
}

/// One line of the breakdown text.
fn screen_line(label: String, ui_font: &UiFont) -> impl Bundle {
    (Text::new(label), ui_font.text_font(24.0), TextColor(CREAM))
}

/// Query filter: buttons whose interaction changed this frame.
pub(super) type ChangedButton = (Changed<Interaction>, With<Button>);

/// Runs the [`ResultAction`] of whichever result-screen button was pressed:
/// emits the matching [`FlowIntent`] — the payout was already credited on
/// `OnEnter(FightResult)`, so this handler has no domain side effect of its
/// own to order before the intent.
pub(super) fn handle_result_actions(
    interactions: Query<(&Interaction, &ResultAction), ChangedButton>,
    mut intents: MessageWriter<FlowIntent>,
) {
    for (interaction, action) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        intents.write(match action {
            ResultAction::Continue => FlowIntent::GoToTown,
        });
    }
}

type AllocationPools<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Health,
        &'static mut Stamina,
        Option<&'static mut crate::spells::Mana>,
        Option<&'static mut crate::spells::KnownSpells>,
    ),
    With<PlayerFighter>,
>;

/// Runs the [`AllocateAction`] of whichever allocation button was pressed.
/// The draft methods enforce the invariants (no overspend, never below the
/// confirmed build), so a press that would break them is a no-op. Confirm
/// applies the draft: [`PlayerCharacter`] takes the new attributes, a live
/// player fighter's pools top up by exactly the vitalitate max-delta,
/// leftover points persist on [`Level`], the panel closes, and the new
/// build is autosaved (see [`crate::save`]) with
/// [`ResumeDestination::Town`] -- this panel only ever shows on the
/// [`crate::core::GameState::FightResult`] screen (never victory's), so its
/// checkpoint shares the result/reward destination (#129).
// A Bevy system: each parameter is a distinct ECS handle the confirm branch
// needs (draft, level, player, fighter pools, panel, autosave trigger).
#[allow(clippy::too_many_arguments)]
pub(super) fn handle_allocation_actions(
    mut commands: Commands,
    interactions: Query<(&Interaction, &AllocateAction), ChangedButton>,
    draft: Option<ResMut<LevelUpDraft>>,
    level: Option<ResMut<Level>>,
    player: Option<ResMut<PlayerCharacter>>,
    mut fighters: AllocationPools,
    panels: Query<Entity, With<AllocationPanel>>,
    mut save_requests: MessageWriter<SaveRequested>,
) {
    let (Some(mut draft), Some(mut level), Some(mut player)) = (draft, level, player) else {
        return;
    };
    for (interaction, action) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match *action {
            AllocateAction::Increase(kind) => {
                draft.increase(kind);
            }
            AllocateAction::Decrease(kind) => {
                draft.decrease(kind);
            }
            AllocateAction::Confirm => {
                let attributes = draft.attributes();
                let previous = player.attributes;
                player.caster.attributes_changed(&previous, &attributes);
                for (mut health, mut stamina, mana, known) in &mut fighters {
                    (health.current, health.max) =
                        top_up_pool(health.current, health.max, stats::max_hp(&attributes));
                    (stamina.current, stamina.max) = top_up_pool(
                        stamina.current,
                        stamina.max,
                        stats::max_stamina(&attributes),
                    );
                    if let Some(mut mana) = mana {
                        mana.max = stats::max_mana(&attributes);
                        mana.current = player.caster.current_mana;
                    }
                    if let Some(mut known) = known {
                        *known = player.caster.known;
                    }
                }
                player.attributes = attributes;
                level.unspent_points = draft.points_remaining();
                commands.remove_resource::<LevelUpDraft>();
                for panel in &panels {
                    commands.entity(panel).despawn();
                }
                // #129: the post-fight checkpoints resume into the town
                // hub, same as the result/reward autosave this panel rides
                // on.
                save_requests.write(SaveRequested(ResumeDestination::Town));
            }
        }
    }
}

/// Refreshes every [`AllocationLabel`] text from the draft. Scheduled after
/// the action handler and gated on `resource_exists_and_changed`, so labels
/// react on the same frame as the click.
pub(super) fn update_allocation_labels(
    draft: Res<LevelUpDraft>,
    mut labels: Query<(&mut Text, &AllocationLabel)>,
) {
    for (mut text, label) in &mut labels {
        text.0 = match label {
            AllocationLabel::Points => points_text(&draft),
            AllocationLabel::Value(kind) => draft.get(*kind).to_string(),
        };
    }
}

/// Runs the [`GameOverAction`] of whichever game-over button was pressed:
/// resets every run resource, then emits [`FlowIntent::BackToMenu`] — the
/// reset must land before the intent so the flow table never routes to the
/// menu with stale run state.
pub(super) fn handle_game_over_actions(
    mut commands: Commands,
    interactions: Query<(&Interaction, &GameOverAction), ChangedButton>,
    mut intents: MessageWriter<FlowIntent>,
) {
    for (interaction, action) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match action {
            GameOverAction::BackToMenu => {
                reset_run(&mut commands);
                intents.write(FlowIntent::BackToMenu);
            }
        }
    }
}

/// Hover/pressed background feedback, same palette as the main menu.
pub(super) fn update_button_backgrounds(
    mut buttons: Query<(&Interaction, &mut BackgroundColor), ChangedButton>,
) {
    for (interaction, mut background) in &mut buttons {
        background.0 = ButtonStyle::default_style().background_for(*interaction);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FIGHT_END_DELAY_SECONDS, FightEndDelay, ProgressionPlugin};
    use super::*;
    use crate::arena::ArenaPlugin;
    use crate::character::{Attributes, EnemyFighter, Health, PlayerFighter, Stamina};
    use crate::combat::{CombatEvent, CombatLogEvent, CombatPlugin, CombatSide};
    use crate::core::{CorePlugin, GameState};
    use crate::creation::PlayerCharacter;
    use crate::flow::FlowPlugin;
    use bevy::state::app::StatesPlugin;
    use std::time::Duration;

    /// Headless app with only the progression flow (no arena or combat).
    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            CorePlugin,
            FlowPlugin,
            ProgressionPlugin,
        ));
        app.add_message::<CombatLogEvent>();
        app.update();
        app
    }

    /// Same player build as the arena/combat tests: agilitate 2 ties the
    /// Hoț de codru, so the player opens and combat idles without input.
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

    /// Headless app with the full fight loop: arena, combat, progression.
    fn full_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CorePlugin, FlowPlugin));
        app.add_plugins((ArenaPlugin, CombatPlugin, ProgressionPlugin));
        app.init_resource::<ButtonInput<KeyCode>>();
        app.insert_resource(PlayerCharacter {
            caster: crate::spells::CasterState::default(),
            name: "Făt-Frumos".to_string(),
            attributes: PLAYER_ATTRIBUTES,
            appearance: crate::character::PlayerAppearance::default(),
            definition: crate::character::CharacterDefinition::legacy_human(
                crate::character::PlayerAppearance::default(),
            ),
        });
        app.update();
        app
    }

    fn set_state(app: &mut App, state: GameState) {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(state);
        app.update();
    }

    fn state(app: &App) -> GameState {
        *app.world().resource::<State<GameState>>().get()
    }

    fn texts(app: &mut App) -> Vec<String> {
        app.world_mut()
            .query::<&Text>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect()
    }

    fn count<C: Component>(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<C>>()
            .iter(app.world())
            .count()
    }

    /// Presses `button`: the handler queues the transition on the first
    /// update, the second update applies it and runs OnExit/OnEnter.
    fn press(app: &mut App, button: Entity) {
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update();
        app.update();
    }

    /// Presses the result-screen button carrying `action`.
    fn press_result_button(app: &mut App, action: ResultAction) {
        let button = app
            .world_mut()
            .query_filtered::<(Entity, &ResultAction), With<Button>>()
            .iter(app.world())
            .find(|&(_, &a)| a == action)
            .map(|(entity, _)| entity)
            .expect("result button exists");
        press(app, button);
    }

    /// Presses the game-over screen's back-to-menu button.
    fn press_back_to_menu(app: &mut App) {
        let button = app
            .world_mut()
            .query_filtered::<Entity, (With<Button>, With<GameOverAction>)>()
            .single(app.world())
            .expect("back-to-menu button exists");
        press(app, button);
    }

    /// Presses the allocation-panel button carrying `action`.
    fn press_allocate_button(app: &mut App, action: AllocateAction) {
        let button = app
            .world_mut()
            .query_filtered::<(Entity, &AllocateAction), With<Button>>()
            .iter(app.world())
            .find(|&(_, &a)| a == action)
            .map(|(entity, _)| entity)
            .expect("allocation button exists");
        press(app, button);
    }

    /// A confirmed default-build character for allocation tests.
    fn default_character() -> PlayerCharacter {
        PlayerCharacter {
            caster: crate::spells::CasterState::default(),
            name: "Făt-Frumos".to_string(),
            attributes: Attributes::default(),
            appearance: crate::character::PlayerAppearance::default(),
            definition: crate::character::CharacterDefinition::legacy_human(
                crate::character::PlayerAppearance::default(),
            ),
        }
    }

    #[test]
    fn the_victory_screen_shows_the_payout_and_the_credited_wallet() {
        let mut app = test_app();
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        let texts = texts(&mut app);
        assert!(texts.contains(&"Victorie!".to_string()), "{texts:?}");
        assert!(
            texts.contains(&"Recompensă: 35 galbeni".to_string()),
            "{texts:?}"
        );
        assert!(
            texts.contains(&"Pungă: 85 galbeni".to_string()),
            "the shown total already includes the reward: {texts:?}"
        );
        assert!(
            texts.contains(&"Continuă".to_string()),
            "one dominant primary action back to the hub (#129): {texts:?}"
        );
        assert!(
            !texts.contains(&"La prăvălie".to_string())
                && !texts.contains(&"Lupta următoare".to_string()),
            "the pre-#129 shop/next-fight shortcuts are gone: {texts:?}"
        );
    }

    #[test]
    fn the_victory_screen_shows_the_xp_progress_after_the_award() {
        let mut app = test_app();
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        let texts = texts(&mut app);
        assert!(
            texts.contains(&"Nivel 1 — XP: 20/100".to_string()),
            "the shown progress already includes the award: {texts:?}"
        );
        assert_eq!(
            count::<AllocationPanel>(&mut app),
            0,
            "no unspent points, no allocation panel"
        );
        assert!(
            app.world().get_resource::<LevelUpDraft>().is_none(),
            "no draft without points to spend"
        );
    }

    /// #250: the responsive result panel must reserve its border inset around
    /// the XP bar, and its fixed-height action buttons must not make the
    /// panel shrink inside the scrollable screen shell.
    #[test]
    fn result_panel_keeps_xp_and_actions_inside_its_content_box() {
        let mut app = test_app();
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        let panel = app
            .world_mut()
            .query_filtered::<&Node, With<TabGroup>>()
            .single(app.world())
            .expect("result panel exists");
        assert_eq!(panel.box_sizing, BoxSizing::ContentBox);
        assert_eq!(panel.width, Val::Px(RESULT_PANEL_CONTENT_WIDTH));
        assert_eq!(panel.max_width, Val::Auto);
        assert_eq!(panel.flex_shrink, 0.0);

        let xp = app
            .world_mut()
            .query::<&Node>()
            .iter(app.world())
            .find(|node| node.height == Val::Px(XP_BAR_HEIGHT))
            .expect("XP bar exists");
        assert_eq!(xp.width, Val::Px(XP_BAR_WIDTH));
        assert_eq!(xp.max_width, Val::Auto);

        let action_parent = app
            .world_mut()
            .query_filtered::<&ChildOf, With<ResultAction>>()
            .iter(app.world())
            .map(ChildOf::parent)
            .next()
            .expect("result actions exist");
        let actions = app
            .world()
            .get::<Node>(action_parent)
            .expect("result action group has a layout node");
        assert_eq!(actions.margin.bottom, Val::Px(RESULT_PANEL_PADDING));
        assert_eq!(actions.flex_shrink, 0.0);
    }

    #[test]
    fn unspent_points_open_the_allocation_panel() {
        let mut app = test_app();
        app.insert_resource(default_character());
        app.insert_resource(Level {
            level: 2,
            xp: 0,
            unspent_points: 2,
        });
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        assert_eq!(count::<AllocationPanel>(&mut app), 1, "panel spawned");
        let texts = texts(&mut app);
        assert!(
            texts.contains(&"Puncte de atribut: 2".to_string()),
            "{texts:?}"
        );
        for kind in AttributeKind::ALL {
            assert!(texts.contains(&kind.label().to_string()), "{texts:?}");
        }
        assert!(texts.contains(&"Confirmă".to_string()), "{texts:?}");
        let draft = app
            .world()
            .get_resource::<LevelUpDraft>()
            .expect("a fresh draft over the confirmed build");
        assert_eq!(draft.attributes(), Attributes::default());
        assert_eq!(draft.points_remaining(), 2);
    }

    #[test]
    fn allocation_clicks_drive_the_draft_and_its_labels() {
        let mut app = test_app();
        app.insert_resource(default_character());
        app.insert_resource(Level {
            level: 2,
            xp: 0,
            unspent_points: 2,
        });
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        press_allocate_button(
            &mut app,
            AllocateAction::Increase(AttributeKind::Vitalitate),
        );
        let draft = app.world().resource::<LevelUpDraft>();
        assert_eq!(draft.get(AttributeKind::Vitalitate), 2);
        assert_eq!(draft.points_remaining(), 1);
        let texts = texts(&mut app);
        assert!(
            texts.contains(&"Puncte de atribut: 1".to_string()),
            "{texts:?}"
        );

        press_allocate_button(
            &mut app,
            AllocateAction::Decrease(AttributeKind::Vitalitate),
        );
        let draft = app.world().resource::<LevelUpDraft>();
        assert_eq!(draft.get(AttributeKind::Vitalitate), 1, "refunded");
        assert_eq!(draft.points_remaining(), 2);

        press_allocate_button(
            &mut app,
            AllocateAction::Decrease(AttributeKind::Vitalitate),
        );
        assert_eq!(
            app.world().resource::<LevelUpDraft>().attributes(),
            Attributes::default(),
            "the confirmed build is the floor"
        );
    }

    #[test]
    fn fire_allocation_real_confirmation_grants_first_access_but_never_tops_up_mana() {
        for (magic, current) in [(0, 0), (1, 3)] {
            let mut app = test_app();
            let mut player = default_character();
            player.attributes.magie = magic;
            player.caster = crate::spells::CasterState {
                current_mana: current,
                known: if magic == 0 {
                    crate::spells::KnownSpells::EMPTY
                } else {
                    crate::spells::KnownSpells::FIRE
                },
            };
            app.insert_resource(player);
            app.insert_resource(Level {
                level: 2,
                xp: 10,
                unspent_points: 2,
            });
            app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
            set_state(&mut app, GameState::FightResult);
            let actor = app
                .world_mut()
                .spawn((
                    PlayerFighter,
                    Health {
                        current: 41,
                        max: 60,
                    },
                    Stamina {
                        current: 10,
                        max: 35,
                    },
                    crate::spells::Mana {
                        current,
                        max: magic as i32 * 10,
                    },
                    if magic == 0 {
                        crate::spells::KnownSpells::EMPTY
                    } else {
                        crate::spells::KnownSpells::FIRE
                    },
                ))
                .id();
            press_allocate_button(&mut app, AllocateAction::Increase(AttributeKind::Magie));
            press_allocate_button(&mut app, AllocateAction::Confirm);
            let player = app.world().resource::<PlayerCharacter>();
            assert_eq!(player.attributes.magie, magic + 1);
            assert_eq!(player.caster.current_mana, current);
            assert_eq!(player.caster.known, crate::spells::KnownSpells::FIRE);
            assert_eq!(
                *app.world().get::<crate::spells::Mana>(actor).unwrap(),
                crate::spells::Mana {
                    current,
                    max: (magic as i32 + 1) * 10
                }
            );
            assert_eq!(
                *app.world()
                    .get::<crate::spells::KnownSpells>(actor)
                    .unwrap(),
                crate::spells::KnownSpells::FIRE
            );
            assert_eq!(app.world().get::<Health>(actor).unwrap().current, 41);
            assert_eq!(app.world().get::<Stamina>(actor).unwrap().current, 10);
        }
    }

    #[test]
    fn confirm_applies_the_allocation_and_keeps_leftover_points() {
        let mut app = test_app();
        app.insert_resource(default_character());
        app.insert_resource(Level {
            level: 2,
            xp: 10,
            unspent_points: 3,
        });
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);
        // A wounded player fighter left over from the fight: 41/60 HP,
        // 10/35 stamina (the default build's pools).
        app.world_mut().spawn((
            PlayerFighter,
            Health {
                current: 41,
                max: 60,
            },
            Stamina {
                current: 10,
                max: 35,
            },
        ));

        press_allocate_button(
            &mut app,
            AllocateAction::Increase(AttributeKind::Vitalitate),
        );
        press_allocate_button(
            &mut app,
            AllocateAction::Increase(AttributeKind::Vitalitate),
        );
        press_allocate_button(&mut app, AllocateAction::Confirm);

        let player = app.world().resource::<PlayerCharacter>();
        assert_eq!(
            player.attributes,
            Attributes {
                vitalitate: 3,
                ..Attributes::default()
            },
            "the confirmed build gains the allocation"
        );
        assert_eq!(
            app.world().resource::<Level>().unspent_points,
            1,
            "the unspent point persists"
        );
        assert!(
            app.world().get_resource::<LevelUpDraft>().is_none(),
            "the draft is consumed"
        );
        assert_eq!(count::<AllocationPanel>(&mut app), 0, "panel closed");

        let (health, stamina) = app
            .world_mut()
            .query_filtered::<(&Health, &Stamina), With<PlayerFighter>>()
            .single(app.world())
            .expect("the fighter survives the confirm");
        assert_eq!(
            *health,
            Health {
                current: 61,
                max: 80,
            },
            "current HP tops up by exactly the max-delta (60 → 80)"
        );
        assert_eq!(
            *stamina,
            Stamina {
                current: 20,
                max: 45,
            },
            "current stamina tops up by exactly the max-delta (35 → 45)"
        );
    }

    #[test]
    fn leaving_without_confirm_keeps_the_points_for_the_next_visit() {
        let mut app = test_app();
        app.insert_resource(default_character());
        app.insert_resource(Level {
            level: 2,
            xp: 0,
            unspent_points: 2,
        });
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        press_allocate_button(&mut app, AllocateAction::Increase(AttributeKind::Putere));
        press_result_button(&mut app, ResultAction::Continue);

        assert_eq!(state(&app), GameState::Town);
        assert!(
            app.world().get_resource::<LevelUpDraft>().is_none(),
            "the abandoned draft is dropped"
        );
        assert_eq!(
            app.world().resource::<PlayerCharacter>().attributes,
            Attributes::default(),
            "nothing applies without confirm"
        );
        assert_eq!(
            app.world().resource::<Level>().unspent_points,
            2,
            "unconfirmed points stay unspent"
        );

        set_state(&mut app, GameState::FightResult);
        let draft = app
            .world()
            .get_resource::<LevelUpDraft>()
            .expect("a fresh draft on re-entry");
        assert_eq!(draft.points_remaining(), 2, "all points offered again");
        assert_eq!(draft.attributes(), Attributes::default());
    }

    /// #216: Enter on the focused **Continuă** button must drive the same
    /// transition a click does (see
    /// `continua_leads_to_the_town_hub_and_the_screen_despawns` for the
    /// click version) -- `FocusNavigationPlugin::activate_focused_control`
    /// writes the same `Interaction::Pressed` a click produces.
    #[test]
    fn enter_on_the_focused_continua_button_leads_to_the_town_hub() {
        let mut app = test_app();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        let button = app
            .world_mut()
            .query_filtered::<(Entity, &ResultAction), With<Button>>()
            .iter(app.world())
            .find(|&(_, &a)| a == ResultAction::Continue)
            .map(|(entity, _)| entity)
            .expect("Continuă button exists");
        app.world_mut()
            .insert_resource(crate::ui_widgets::focus::InputFocus::from_entity(button));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();

        assert_eq!(state(&app), GameState::Town);
    }

    /// #129: the result screen's single primary action returns to the hub.
    #[test]
    fn continua_leads_to_the_town_hub_and_the_screen_despawns() {
        let mut app = test_app();
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Player, 1, false));
        set_state(&mut app, GameState::FightResult);

        press_result_button(&mut app, ResultAction::Continue);

        assert_eq!(state(&app), GameState::Town);
        assert_eq!(count::<ResultScreen>(&mut app), 0, "root despawned");
        assert_eq!(count::<Button>(&mut app), 0, "buttons despawned");
        assert_eq!(count::<Text>(&mut app), 0, "labels despawned");
    }

    #[test]
    fn the_game_over_screen_shows_the_run_total() {
        let mut app = test_app();
        app.insert_resource(Wallet(123));
        set_state(&mut app, GameState::GameOver);

        let texts = texts(&mut app);
        assert!(texts.contains(&"Ai fost răpus…".to_string()), "{texts:?}");
        assert!(
            texts.contains(&"Galbeni strânși: 123".to_string()),
            "{texts:?}"
        );
    }

    /// #216: Enter on the focused **Înapoi la menu** button must drive the
    /// same transition a click does.
    #[test]
    fn enter_on_the_focused_game_over_back_to_menu_button_resets_the_run() {
        let mut app = test_app();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Enemy, 1, false));
        set_state(&mut app, GameState::GameOver);

        let button = app
            .world_mut()
            .query_filtered::<Entity, (With<Button>, With<GameOverAction>)>()
            .single(app.world())
            .expect("back-to-menu button exists");
        app.world_mut()
            .insert_resource(crate::ui_widgets::focus::InputFocus::from_entity(button));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();

        assert_eq!(state(&app), GameState::MainMenu);
    }

    #[test]
    fn back_to_menu_resets_the_run() {
        let mut app = test_app();
        app.insert_resource(Wallet(123));
        app.insert_resource(crate::roster::LadderProgress(7));
        app.insert_resource(default_character());
        app.insert_resource(Level {
            level: 4,
            xp: 55,
            unspent_points: 3,
        });
        app.insert_resource(FightOutcome::from_defeat(CombatSide::Enemy, 1, false));
        set_state(&mut app, GameState::GameOver);

        press_back_to_menu(&mut app);

        assert_eq!(state(&app), GameState::MainMenu);
        assert_eq!(
            *app.world().resource::<Wallet>(),
            Wallet::default(),
            "wallet back to the starting galbeni"
        );
        assert_eq!(
            *app.world().resource::<Level>(),
            Level::default(),
            "level back to 1 with nothing gathered"
        );
        assert_eq!(
            *app.world().resource::<crate::roster::LadderProgress>(),
            crate::roster::LadderProgress::default(),
            "the ladder starts over with the run"
        );
        assert!(
            app.world().get_resource::<PlayerCharacter>().is_none(),
            "character cleared for a fresh run"
        );
        assert!(
            app.world().get_resource::<FightOutcome>().is_none(),
            "no stale outcome survives the run"
        );
        assert_eq!(count::<GameOverScreen>(&mut app), 0, "screen despawned");
        assert_eq!(count::<Button>(&mut app), 0, "buttons despawned");
    }

    /// #129: the loop now runs result → Continuă → Town → Luptă în arenă →
    /// Fight; the fresh fight must still respawn both fighters at full
    /// pools. The Town → Fight hop is driven by writing
    /// [`FlowIntent::EnterArena`] directly — this harness has no
    /// `TownPlugin`, and the hub's own button is covered by `crate::town`'s
    /// tests.
    #[test]
    fn continuing_through_the_town_hub_starts_a_fresh_fight_at_full_pools() {
        let mut app = full_app();
        set_state(&mut app, GameState::Fight);

        // Wound the player, then land the killing blow on the enemy.
        app.world_mut()
            .query_filtered::<&mut Health, With<PlayerFighter>>()
            .single_mut(app.world_mut())
            .expect("player fighter exists")
            .current = 1;
        app.world_mut().write_message(CombatLogEvent {
            actor: CombatSide::Player,
            action: crate::combat::CombatAction::QuickStrike,
            event: CombatEvent::Defeated,
        });
        app.update();
        app.world_mut()
            .resource_mut::<FightEndDelay>()
            .0
            .tick(Duration::from_secs_f32(FIGHT_END_DELAY_SECONDS + 1.0));
        app.update();
        app.update();
        assert_eq!(state(&app), GameState::FightResult);

        press_result_button(&mut app, ResultAction::Continue);
        assert_eq!(state(&app), GameState::Town);

        app.world_mut()
            .resource_mut::<bevy::ecs::message::Messages<FlowIntent>>()
            .write(FlowIntent::EnterArena);
        app.update();
        app.update();

        assert_eq!(state(&app), GameState::Fight);
        assert!(
            app.world().get_resource::<FightOutcome>().is_none(),
            "the fresh fight starts with no outcome"
        );
        let (player_health, player_stamina) = app
            .world_mut()
            .query_filtered::<(&Health, &Stamina), With<PlayerFighter>>()
            .single(app.world())
            .expect("exactly one player fighter respawned");
        assert_eq!(
            player_health.current, player_health.max,
            "the wounded player is back at full HP"
        );
        assert_eq!(player_stamina.current, player_stamina.max);
        let (enemy_health, enemy_stamina) = app
            .world_mut()
            .query_filtered::<(&Health, &Stamina), With<EnemyFighter>>()
            .single(app.world())
            .expect("exactly one enemy fighter respawned");
        assert_eq!(enemy_health.current, enemy_health.max);
        assert_eq!(enemy_stamina.current, enemy_stamina.max);
    }
}
