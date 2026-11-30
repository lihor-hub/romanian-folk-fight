//! Main menu plugin: title screen, menu buttons, and the reusable
//! [`MenuAction`] button-interaction system that later screens copy.

use bevy::prelude::*;

use crate::core::{GameState, UiFont, despawn_screen};
use crate::flow::FlowIntent;
use crate::save::{ResumeDestination, SaveStore, SnapshotLoad, load_save, load_save_outcome};
use crate::settings::SettingsOpen;
use crate::theme::{
    ARENA_BROWN, BUTTON_DISABLED, BUTTON_NORMAL, ButtonStyle, CREAM, GOLD, PANEL_LINEN,
    PanelTexture, TEXT_DISABLED, WALNUT, motif_band, motif_emblem, panel_bundle,
};
use crate::ui_widgets::focus::{
    FocusNavigationPlugin, FocusNavigationSet, Focusable, TabGroup, TabIndex,
};

const MENU_ROOT_PADDING: f32 = 18.0;
const MENU_TITLE_STAGE_WIDTH: f32 = 382.0;
const MENU_BUTTON_PANEL_WIDTH: f32 = 318.0;
/// Horizontal gap between the title stage and button panel (the root row's
/// `column_gap`). Named so [`menu_panels_center_horizontally`] can reproduce
/// the root's centering math exactly instead of guessing at the literal
/// (#232).
const MENU_PANEL_GAP: f32 = 24.0;
/// Width of every menu button, including the disabled **Continuă** marker.
/// Named so tests can check it against [`MENU_BUTTON_PANEL_WIDTH`] and
/// [`crate::theme::PANEL_BORDER_INSET`] to prove button fills stay clear of
/// the button panel's embroidered border (#232).
const MENU_BUTTON_WIDTH: f32 = 260.0;
/// Padding on every side of the button panel. Equals
/// [`crate::theme::PANEL_BORDER_INSET`] exactly, so `merge_panel_padding`
/// leaves it untouched and the button column's flow starts right at the
/// border's inner edge -- named so tests can check that equality explicitly
/// instead of re-deriving it from a bare literal (#232).
const MENU_BUTTON_PANEL_PADDING: f32 = 24.0;

/// Shown in place of **Continuă** (#201) when the stored run snapshot is
/// present but unusable — corrupt/partially-written JSON, an unsupported old
/// version, or a version written by a newer build than this one (see
/// `crate::save::SnapshotLoad::Invalid`/`FutureVersion`). "Delete the
/// corrupted save."
const RECOVER_SAVE_LABEL: &str = "Șterge salvarea coruptă";

/// Height of the embroidered divider band — the authored band in the panel
/// texture is [`crate::theme::PANEL_BORDER_INSET`] px tall, so this renders
/// the stitches at their 1:1 authored pixel scale.
const MOTIF_DIVIDER_HEIGHT: f32 = crate::theme::PANEL_BORDER_INSET;

/// Side length of the large central diamond emblem in the title stage; a
/// whole multiple of the emblem's 24px source crop so the upscale stays even.
const MOTIF_EMBLEM_LARGE: f32 = 96.0;
/// Side length of the two flanking emblems.
const MOTIF_EMBLEM_SMALL: f32 = 48.0;

/// Marker for the main-menu screen root; everything under it is despawned by
/// [`despawn_screen`] on `OnExit(GameState::MainMenu)`.
#[derive(Component)]
struct MainMenuScreen;

/// Stable anchors for the game-screen title layout.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum MainMenuLayoutRole {
    TitleStage,
    ButtonPanel,
}

/// What a menu button does when pressed. Attach it next to [`Button`] and the
/// generic [`handle_menu_actions`] system takes care of the rest; no
/// per-button system needed.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    /// Start a new game (transition to [`GameState::CharacterCreation`]).
    NewGame,
    /// Resume the saved run: restore every run resource from the save, then
    /// emit exactly one flow resume intent chosen from the save's own
    /// [`crate::save::ResumeDestination`] (#217) --
    /// [`FlowIntent::ContinueRun`] (the arena, legacy saves),
    /// [`FlowIntent::ContinueToShop`] (the shop), or
    /// [`FlowIntent::ContinueToTown`] (the town hub, #129). Only spawned
    /// when a valid save loads.
    Continue,
    /// Clears (quarantines) the stored run snapshot after it failed to load
    /// as invalid or a newer-than-this-build version (#201) — see
    /// [`RecoverSaveButton`]. Never resumes a run, and never touches
    /// settings/audio/accessibility storage (a completely separate
    /// `SettingsStore`/key, see `crate::settings`) — only the run's own
    /// [`SaveStore`] is cleared.
    ClearCorruptSave,
    /// Open the settings overlay (#30) on top of the menu.
    Settings,
    /// Quit the app; native builds only.
    #[cfg(not(target_arch = "wasm32"))]
    Quit,
}

/// Marker for buttons that are greyed out and ignore all interaction.
#[derive(Component)]
pub struct DisabledButton;

/// Marker for the Romanian recovery button (#201) shown when the stored run
/// snapshot is present but unusable. Distinct from [`DisabledButton`]: this
/// button *is* clickable — its only job is to let the player deliberately
/// discard the bad snapshot (via [`MenuAction::ClearCorruptSave`]) instead of
/// the menu silently doing it before they ever saw it was there, or getting
/// stuck presenting the same broken state with no way out.
#[derive(Component)]
pub struct RecoverSaveButton;

/// Marker for the embroidered cross-stitch divider bands framing the title
/// (#121) — real motif art sampled from the panel-border texture, never an
/// ASCII placeholder string.
#[derive(Component)]
struct MotifDivider;

/// Marker for the diamond emblems composed inside the title-stage box (#121).
#[derive(Component)]
struct MotifEmblem;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<FlowIntent>()
            .add_plugins((crate::ui_widgets::ScrollInputPlugin, FocusNavigationPlugin))
            .add_systems(OnEnter(GameState::MainMenu), spawn_main_menu)
            .add_systems(
                Update,
                (
                    handle_menu_actions
                        .in_set(crate::flow::FlowIntentEmission)
                        .after(FocusNavigationSet),
                    update_button_backgrounds,
                    crate::ui_widgets::scroll_with_wheel_and_touch,
                )
                    .run_if(in_state(GameState::MainMenu)),
            )
            .add_systems(
                OnExit(GameState::MainMenu),
                despawn_screen::<MainMenuScreen>,
            );
    }
}

/// Spawns the main menu. **Continuă** is enabled exactly when a valid save
/// loads from the [`SaveStore`] (#201: [`SnapshotLoad::Valid`]). When
/// nothing is stored yet ([`SnapshotLoad::NoSave`]), **Continuă** stays a
/// disabled marker, same as before #201. When something *is* stored but
/// unusable ([`SnapshotLoad::Invalid`]/[`SnapshotLoad::FutureVersion`] —
/// corrupt/partially-written JSON, an unsupported old version, or a version
/// from a newer build), the slot becomes [`RecoverSaveButton`] instead: a
/// clickable Romanian recovery action, not an auto-discard. Deliberately
/// does *not* call [`load_save`] here (which would immediately clear an
/// invalid save) — the recovery button only appears if the data survives
/// long enough for the player to see it and choose to discard it via
/// [`MenuAction::ClearCorruptSave`].
///
/// The root row centers the title stage + button panel group via
/// `justify_content: Center` (see the test-only `menu_row_margins` helper
/// for the exact math, and `menu_panels_center_horizontally_at_common_desktop_widths`
/// for the regression test), and every button stays narrower than the
/// button panel's bordered content box (see
/// `button_fill_clears_the_button_panel_border_inset`).
/// #232 reported both as visually broken at 1280×800: the title
/// stage/button panel row read as left-of-center and the disabled
/// **Continuă** fill appeared to overlap the panel's embroidered border.
/// Investigation found neither was a box-model bug -- #338/#341's `panel_border`
/// fix (drawing the 9-slice chrome on the border box instead of the content
/// box) was a render-only change that left every `ComputedNode` untouched,
/// but it also fixed the *visual* symptom: before that fix the border art
/// was drawn inset under the panel content instead of around it, which is
/// what actually read as overlapping content and (by throwing off the
/// panels' apparent visual weight) an off-center row. The tests above lock
/// in the now-correct geometry so a future chrome change can't silently
/// reintroduce either symptom.
fn spawn_main_menu(
    mut commands: Commands,
    store: Option<Res<SaveStore>>,
    ui_font: Res<UiFont>,
    panel_texture: Res<PanelTexture>,
) {
    let outcome = store
        .as_deref()
        .map(load_save_outcome)
        .unwrap_or(SnapshotLoad::NoSave);
    commands
        .spawn((
            MainMenuScreen,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(MENU_PANEL_GAP),
                row_gap: Val::Px(16.0),
                padding: UiRect::all(Val::Px(MENU_ROOT_PADDING)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(ARENA_BROWN),
            ScrollPosition::default(),
            crate::ui_widgets::Scrollable,
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    panel_bundle(
                        &panel_texture,
                        Node {
                            width: Val::Px(MENU_TITLE_STAGE_WIDTH),
                            max_width: Val::Percent(100.0),
                            min_height: Val::Px(430.0),
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::SpaceBetween,
                            padding: UiRect::all(Val::Px(28.0)),
                            ..default()
                        },
                    ),
                    BackgroundColor(PANEL_LINEN),
                    MainMenuLayoutRole::TitleStage,
                ))
                .with_children(|stage| {
                    stage.spawn(motif_divider(&panel_texture));
                    stage.spawn((
                        Text::new("Romanian Folk Fight"),
                        ui_font.text_font_bold(38.0),
                        TextColor(CREAM),
                    ));
                    stage.spawn((
                        Text::new("Basm. Port. Luptă."),
                        ui_font.text_font(19.0),
                        TextColor(CREAM),
                    ));
                    stage.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(190.0),
                            border: UiRect::all(Val::Px(2.0)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(18.0),
                            ..default()
                        },
                        BackgroundColor(WALNUT),
                        BorderColor::all(GOLD),
                        children![
                            title_emblem(&panel_texture, MOTIF_EMBLEM_SMALL),
                            title_emblem(&panel_texture, MOTIF_EMBLEM_LARGE),
                            title_emblem(&panel_texture, MOTIF_EMBLEM_SMALL),
                        ],
                    ));
                    stage.spawn(motif_divider(&panel_texture));
                });

            parent
                .spawn((
                    panel_bundle(
                        &panel_texture,
                        Node {
                            width: Val::Px(MENU_BUTTON_PANEL_WIDTH),
                            max_width: Val::Percent(100.0),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(14.0),
                            padding: UiRect::all(Val::Px(MENU_BUTTON_PANEL_PADDING)),
                            ..default()
                        },
                    ),
                    BackgroundColor(PANEL_LINEN),
                    MainMenuLayoutRole::ButtonPanel,
                    // #216: one shared focus region for the whole button
                    // column — see `crate::ui_widgets::focus`'s
                    // registration API.
                    TabGroup::new(0),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        menu_button("Luptă nouă", CREAM, BUTTON_NORMAL, &ui_font),
                        MenuAction::NewGame,
                    ));
                    match outcome {
                        SnapshotLoad::Valid(_) => {
                            panel.spawn((
                                menu_button("Continuă", CREAM, BUTTON_NORMAL, &ui_font),
                                MenuAction::Continue,
                            ));
                        }
                        SnapshotLoad::Invalid | SnapshotLoad::FutureVersion => {
                            // Something is stored but unusable: offer a
                            // Romanian recovery action instead of an
                            // automatic, silent discard (#201).
                            panel.spawn((
                                menu_button(RECOVER_SAVE_LABEL, CREAM, BUTTON_NORMAL, &ui_font),
                                MenuAction::ClearCorruptSave,
                                RecoverSaveButton,
                            ));
                        }
                        SnapshotLoad::NoSave => {
                            // No save to resume: a greyed-out, inert marker.
                            panel.spawn((
                                menu_button("Continuă", TEXT_DISABLED, BUTTON_DISABLED, &ui_font),
                                DisabledButton,
                            ));
                        }
                    }
                    panel.spawn((
                        menu_button("Setări", CREAM, BUTTON_NORMAL, &ui_font),
                        MenuAction::Settings,
                    ));
                    #[cfg(not(target_arch = "wasm32"))]
                    panel.spawn((
                        menu_button("Ieși", CREAM, BUTTON_NORMAL, &ui_font),
                        MenuAction::Quit,
                    ));
                });
        });
}

/// The embroidered cross-stitch divider framing the menu title (#121): a
/// band of the panel-border texture's authored gold-on-red ii stitches (see
/// [`motif_band`]), tiled horizontally at 1:1 pixel scale. Inset by the
/// texture's corner-block size on each side so it phase-aligns with the
/// title panel's own 9-slice band behind it and leaves the panel's corner
/// diamond blocks visible instead of covering them with band tiles.
fn motif_divider(panel_texture: &PanelTexture) -> impl Bundle {
    (
        MotifDivider,
        Node {
            height: Val::Px(MOTIF_DIVIDER_HEIGHT),
            margin: UiRect::horizontal(Val::Px(MOTIF_DIVIDER_HEIGHT)),
            ..default()
        },
        motif_band(panel_texture),
    )
}

/// One diamond emblem for the title stage (#121): the panel border's corner
/// motif — gold cross-stitch diamond, cream heart, black block — cropped via
/// [`motif_emblem`] and scaled to `size` px square.
fn title_emblem(panel_texture: &PanelTexture, size: f32) -> impl Bundle {
    (
        MotifEmblem,
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            ..default()
        },
        motif_emblem(panel_texture),
    )
}

/// A menu button with a centered text label.
///
/// Always [`Focusable`] with `TabIndex(0)` (#216) — including the greyed-out
/// **Continuă** marker: a control the caller separately marks
/// [`DisabledButton`] must stay focusable so its disabled state is still
/// reachable by keyboard, per `crate::ui_widgets::focus`'s registration API.
fn menu_button(label: &str, text_color: Color, background: Color, ui_font: &UiFont) -> impl Bundle {
    (
        Button,
        Focusable,
        TabIndex(0),
        Node {
            width: Val::Px(MENU_BUTTON_WIDTH),
            height: Val::Px(56.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(background),
        children![(
            Text::new(label),
            ui_font.text_font(24.0),
            TextColor(text_color),
        )],
    )
}

#[cfg(test)]
fn menu_panels_fit_width(viewport_width: f32) -> bool {
    let usable_width = viewport_width - MENU_ROOT_PADDING * 2.0;
    MENU_TITLE_STAGE_WIDTH.min(usable_width) <= usable_width
        && MENU_BUTTON_PANEL_WIDTH.min(usable_width) <= usable_width
}

/// Reproduces the root row's flexbox centering math (#232): a `Row` with
/// `justify_content: Center` distributes leftover space evenly around the
/// combined width of its children, inside the content box the root's own
/// `padding` carves out. Returns `(left_margin, right_margin)` from the
/// viewport edges to the title-stage / button-panel group, so tests can
/// assert they match instead of trusting the layout engine to agree with a
/// screenshot by eye.
///
/// Only valid while the two panels sit on a single unwrapped row, i.e. above
/// [`menu_panels_fit_width`]'s breakpoint -- narrower viewports stack the
/// panels (`flex_wrap: Wrap`) and center each independently instead.
#[cfg(test)]
fn menu_row_margins(viewport_width: f32) -> (f32, f32) {
    let content_width = MENU_TITLE_STAGE_WIDTH + MENU_PANEL_GAP + MENU_BUTTON_PANEL_WIDTH;
    let usable_width = viewport_width - MENU_ROOT_PADDING * 2.0;
    let leftover = usable_width - content_width;
    let left_margin = MENU_ROOT_PADDING + leftover / 2.0;
    let right_margin = viewport_width - (left_margin + content_width);
    (left_margin, right_margin)
}

/// Query filter: buttons whose interaction changed this frame.
type ChangedButton = (Changed<Interaction>, With<Button>);

/// Query filter: like [`ChangedButton`], but skipping disabled buttons.
type ChangedEnabledButton = (Changed<Interaction>, With<Button>, Without<DisabledButton>);

/// Generic click handler: runs the [`MenuAction`] of whichever button was
/// pressed. Disabled buttons never carry a `MenuAction`, so they are ignored.
/// **Continuă** re-loads the save on the click (never trusting a stale
/// button) and restores every run resource. Navigation itself is not decided
/// here: `NewGame` and `Continue` apply their domain side effect (run reset,
/// save restore) first, then emit a [`FlowIntent`] so [`crate::flow`]'s
/// single transition table is the only writer of `NextState<GameState>`.
fn handle_menu_actions(
    mut commands: Commands,
    interactions: Query<(&Interaction, &MenuAction), ChangedButton>,
    store: Option<Res<SaveStore>>,
    mut flow_intents: MessageWriter<FlowIntent>,
    #[cfg(not(target_arch = "wasm32"))] mut app_exit: MessageWriter<AppExit>,
) {
    for (interaction, action) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match action {
            MenuAction::NewGame => {
                crate::progression::reset_run(&mut commands);
                flow_intents.write(FlowIntent::StartNewGame);
            }
            MenuAction::Continue => {
                let save = store.as_ref().and_then(|store| load_save(store));
                match save {
                    Some(save) => {
                        // #217: read the destination off the still-serialized
                        // snapshot *before* restoring it into resources (the
                        // destination itself is never inserted as a live
                        // resource -- see `ResumeDestination`'s doc comment),
                        // then emit exactly one flow resume intent chosen
                        // from it. `crate::flow`'s transition table (not this
                        // handler) is what actually validates and applies the
                        // resulting `GameState` change.
                        let destination = save.resume_destination();
                        save.restore(&mut commands);
                        flow_intents.write(match destination {
                            ResumeDestination::Fight => FlowIntent::ContinueRun,
                            ResumeDestination::Shop => FlowIntent::ContinueToShop,
                            ResumeDestination::Town => FlowIntent::ContinueToTown,
                        });
                    }
                    None => warn!("Continuă pressed but no valid save loads; staying on the menu"),
                }
            }
            MenuAction::ClearCorruptSave => {
                // Quarantines only the run snapshot -- `store` is this
                // screen's `SaveStore` resource, a completely separate
                // resource/backend/key from `crate::settings::SettingsStore`
                // (see `game_over_deletes_the_run_save_but_not_the_settings`-
                // style tests), so settings/audio/accessibility storage is
                // never touched here.
                match &store {
                    Some(store) => store.clear(),
                    None => warn!("ClearCorruptSave pressed but no SaveStore resource exists"),
                }
            }
            MenuAction::Settings => commands.insert_resource(SettingsOpen),
            #[cfg(not(target_arch = "wasm32"))]
            MenuAction::Quit => {
                app_exit.write(AppExit::Success);
            }
        }
    }
}

/// Hover/pressed background feedback for every enabled button.
fn update_button_backgrounds(
    mut buttons: Query<(&Interaction, &mut BackgroundColor), ChangedEnabledButton>,
) {
    for (interaction, mut background) in &mut buttons {
        background.0 = ButtonStyle::default_style().background_for(*interaction);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::CorePlugin;
    use crate::theme::{BUTTON_HOVERED, BUTTON_PRESSED};
    use crate::ui_widgets::focus::InputFocus;
    use bevy::state::app::StatesPlugin;

    /// Builds the app and settles it past `GameState::Loading` into
    /// `MainMenu` before handing it back, so every test starts with the real
    /// menu already spawned — same as under the old `#[default] MainMenu`
    /// state, just requiring the two updates the headless fall-through now
    /// takes (#114): one for `PreStartup` to run and the fall-through
    /// transition to be queued, one for it to apply and `OnEnter(MainMenu)`
    /// to spawn the screen.
    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            CorePlugin,
            crate::flow::FlowPlugin,
            MenuPlugin,
        ));
        app.update();
        app.update();
        app
    }

    fn count<C: Component>(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<C>>()
            .iter(app.world())
            .count()
    }

    /// #121: the menu's ornaments must be authored motif art, never ASCII
    /// placeholder strings like `* -- * -- *` or `*  *  *`.
    #[test]
    fn menu_spawns_no_ascii_ornament_text() {
        let mut app = test_app();
        app.update();
        let ornaments: Vec<String> = app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .filter(|text| text.0.starts_with('*'))
            .map(|text| text.0.clone())
            .collect();
        assert!(
            ornaments.is_empty(),
            "ASCII ornament text remains in the menu: {ornaments:?}"
        );
    }

    /// #121: the dividers framing the title are embroidery image bands, not
    /// text entities.
    #[test]
    fn dividers_are_embroidery_image_bands_not_text() {
        let mut app = test_app();
        app.update();
        let dividers: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<MotifDivider>>()
            .iter(app.world())
            .collect();
        assert_eq!(
            dividers.len(),
            2,
            "one divider above the title, one below the stage box"
        );
        for divider in dividers {
            let entity = app.world().entity(divider);
            assert!(
                entity.contains::<ImageNode>(),
                "divider must render motif art via an ImageNode"
            );
            assert!(
                !entity.contains::<Text>(),
                "divider must not be a Text entity"
            );
        }
    }

    /// #121: the title-stage box is filled with authored emblem art composed
    /// from the panel-border texture, not a text glyph.
    #[test]
    fn title_stage_shows_authored_emblem_art() {
        let mut app = test_app();
        app.update();
        let emblems: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<MotifEmblem>>()
            .iter(app.world())
            .collect();
        assert_eq!(emblems.len(), 3, "a large central emblem flanked by two");
        for emblem in emblems {
            let entity = app.world().entity(emblem);
            assert!(entity.contains::<ImageNode>());
            assert!(!entity.contains::<Text>());
        }
    }

    #[test]
    fn pressing_new_game_queues_character_creation() {
        let mut app = test_app();
        app.update();
        app.world_mut()
            .spawn((Button, Interaction::Pressed, MenuAction::NewGame));
        app.update();
        let next = app.world().resource::<NextState<GameState>>();
        assert!(
            matches!(*next, NextState::Pending(GameState::CharacterCreation)),
            "pressing Luptă nouă must queue CharacterCreation"
        );
    }

    #[test]
    fn new_game_resets_the_previous_run_resources_before_creation() {
        let mut app = test_app();
        app.insert_resource(crate::progression::Wallet(210));
        app.insert_resource(crate::progression::Level {
            level: 3,
            xp: 90,
            unspent_points: 2,
        });
        app.insert_resource(PlayerCharacter {
            name: "Greuceanu".to_string(),
            attributes: Attributes {
                putere: 6,
                agilitate: 2,
                vitalitate: 4,
                noroc: 2,
                atac: 3,
                aparare: 2,
                carisma: 1,
                magie: 1,
            },
            appearance: crate::character::PlayerAppearance::default(),
            definition: crate::character::CharacterDefinition::legacy_human(
                crate::character::PlayerAppearance::default(),
            ),
            caster: crate::spells::CasterState::default(),
        });
        app.update();
        app.world_mut()
            .spawn((Button, Interaction::Pressed, MenuAction::NewGame));
        app.update();

        assert_eq!(
            *app.world().resource::<crate::progression::Wallet>(),
            crate::progression::Wallet::default()
        );
        assert_eq!(
            *app.world().resource::<crate::progression::Level>(),
            crate::progression::Level::default()
        );
        assert!(app.world().get_resource::<PlayerCharacter>().is_none());
    }

    #[test]
    fn menu_spawns_on_enter_and_despawns_fully_on_new_game() {
        let mut app = test_app();
        app.update();
        assert_eq!(count::<MainMenuScreen>(&mut app), 1, "menu root spawned");
        let expected_buttons = if cfg!(target_arch = "wasm32") { 3 } else { 4 };
        assert_eq!(count::<Button>(&mut app), expected_buttons);

        let new_game = app
            .world_mut()
            .query_filtered::<Entity, With<MenuAction>>()
            .iter(app.world())
            .find(|&e| app.world().get::<MenuAction>(e) == Some(&MenuAction::NewGame))
            .expect("New Game button exists");
        app.world_mut()
            .entity_mut(new_game)
            .insert(Interaction::Pressed);
        app.update(); // handler queues the transition
        app.update(); // transition applies, OnExit runs

        let state = app.world().resource::<State<GameState>>();
        assert_eq!(*state.get(), GameState::CharacterCreation);
        assert_eq!(count::<MainMenuScreen>(&mut app), 0, "root despawned");
        assert_eq!(count::<Button>(&mut app), 0, "buttons despawned");
        assert_eq!(count::<Text>(&mut app), 0, "labels and title despawned");
    }

    /// #216: presses `Tab` and returns the newly-focused entity's `MenuAction`
    /// (`None` for the disabled **Continuă** marker, which carries no
    /// `MenuAction` at all).
    fn tab_to_next_action(app: &mut App) -> Option<MenuAction> {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Tab);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::Tab);
        keys.clear();
        let focus = app.world().resource::<InputFocus>().get()?;
        app.world().get::<MenuAction>(focus).copied()
    }

    /// #216: every reachable menu button joins one shared `TabGroup`, in the
    /// same top-to-bottom order they are spawned — **Luptă nouă**, **Continuă**
    /// (focusable even greyed-out, so its disabled state is reachable),
    /// **Setări**, and (native builds only) **Ieși** — then wraps back to
    /// the first.
    #[test]
    fn tab_order_reaches_every_menu_button_before_wrapping() {
        let mut app = test_app();
        app.update();
        app.init_resource::<ButtonInput<KeyCode>>();

        assert_eq!(tab_to_next_action(&mut app), Some(MenuAction::NewGame));
        assert_eq!(
            tab_to_next_action(&mut app),
            None,
            "the disabled Continuă marker carries no MenuAction, but must still be reachable"
        );
        assert_eq!(tab_to_next_action(&mut app), Some(MenuAction::Settings));
        #[cfg(not(target_arch = "wasm32"))]
        {
            assert_eq!(tab_to_next_action(&mut app), Some(MenuAction::Quit));
        }
        assert_eq!(
            tab_to_next_action(&mut app),
            Some(MenuAction::NewGame),
            "tab order wraps back to the first button"
        );
    }

    /// #216: Enter on the focused **Luptă nouă** button must drive the exact
    /// same production transition a mouse click does (see
    /// `menu_spawns_on_enter_and_despawns_fully_on_new_game` for the click
    /// version) -- `FocusNavigationPlugin::activate_focused_control` writes
    /// the same `Interaction::Pressed` a click produces, so no separate
    /// keyboard-aware handler is needed.
    #[test]
    fn enter_on_the_focused_new_game_button_drives_the_same_transition_as_a_click() {
        let mut app = test_app();
        app.update();
        app.init_resource::<ButtonInput<KeyCode>>();

        let new_game = app
            .world_mut()
            .query_filtered::<Entity, With<MenuAction>>()
            .iter(app.world())
            .find(|&e| app.world().get::<MenuAction>(e) == Some(&MenuAction::NewGame))
            .expect("New Game button exists");
        app.world_mut()
            .insert_resource(InputFocus::from_entity(new_game));

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update(); // activation writes Interaction::Pressed, handler queues the transition
        app.update(); // transition applies, OnExit runs

        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::CharacterCreation
        );
    }

    #[test]
    fn menu_uses_separate_title_stage_and_command_panel() {
        let mut app = test_app();
        app.update();

        let roles: Vec<MainMenuLayoutRole> = app
            .world_mut()
            .query::<&MainMenuLayoutRole>()
            .iter(app.world())
            .copied()
            .collect();
        assert!(roles.contains(&MainMenuLayoutRole::TitleStage));
        assert!(roles.contains(&MainMenuLayoutRole::ButtonPanel));
        assert!(menu_panels_fit_width(375.0));

        let scroll_roots = app
            .world_mut()
            .query_filtered::<(), (With<MainMenuScreen>, With<crate::ui_widgets::Scrollable>)>()
            .iter(app.world())
            .count();
        assert_eq!(scroll_roots, 1, "narrow stacked menu can scroll");
    }

    /// #232: at common unwrapped desktop widths, the title stage + button
    /// panel row must sit exactly horizontally centered -- equal margins
    /// from the viewport's left and right edges. A screenshot-only check
    /// can't distinguish "centered but visually unbalanced" from "actually
    /// off-center"; this pins down the box-model math directly instead.
    #[test]
    fn menu_panels_center_horizontally_at_common_desktop_widths() {
        // Ground the formula below in the actually-spawned root `Node`:
        // `menu_row_margins` only proves the row centers *if* the root is a
        // full-width `Row` with `justify_content: Center` -- assert that's
        // really what `spawn_main_menu` produces, so a change to any of
        // these fields fails this test instead of only a screenshot diff.
        let mut app = test_app();
        app.update();
        let root = app
            .world_mut()
            .query_filtered::<(Entity, &Node), With<MainMenuScreen>>()
            .iter(app.world())
            .next()
            .expect("menu root spawned")
            .0;
        let node = app.world().get::<Node>(root).expect("root carries a Node");
        assert_eq!(
            node.width,
            Val::Percent(100.0),
            "root must span the full viewport width"
        );
        assert_eq!(node.flex_direction, FlexDirection::Row);
        assert_eq!(node.justify_content, JustifyContent::Center);

        for viewport_width in [1280.0, 1440.0, 1920.0] {
            assert!(
                menu_panels_fit_width(viewport_width),
                "{viewport_width}px must stay on the single unwrapped row this check assumes"
            );
            let (left_margin, right_margin) = menu_row_margins(viewport_width);
            assert!(
                (left_margin - right_margin).abs() < 0.01,
                "menu row not centered at {viewport_width}px: left {left_margin}, right {right_margin}"
            );
        }
    }

    /// #232: every menu button (including the disabled **Continuă** marker,
    /// which shares [`menu_button`]'s node) must be narrower than the button
    /// panel's bordered content box, with room to spare -- otherwise the
    /// button's flat fill paints over the embroidered 9-slice ring the
    /// panel's padding exists to protect (`crate::theme::merge_panel_padding`,
    /// #120/#338).
    #[test]
    fn button_fill_clears_the_button_panel_border_inset() {
        // The panel's own spawn code passes `MENU_BUTTON_PANEL_PADDING`,
        // which `merge_panel_padding` leaves untouched since it already
        // meets `PANEL_BORDER_INSET` -- assert that invariant explicitly so
        // this test breaks (loudly) if either constant ever drifts apart.
        let merged_padding =
            crate::theme::merge_panel_padding(UiRect::all(Val::Px(MENU_BUTTON_PANEL_PADDING)));
        assert_eq!(
            merged_padding,
            UiRect::all(Val::Px(crate::theme::PANEL_BORDER_INSET)),
            "button panel padding must equal the border inset exactly"
        );

        let content_width = MENU_BUTTON_PANEL_WIDTH - 2.0 * crate::theme::PANEL_BORDER_INSET;
        assert!(
            MENU_BUTTON_WIDTH < content_width,
            "button width {MENU_BUTTON_WIDTH} must stay inside the {content_width}px \
             bordered content box, or its fill overlaps the embroidery"
        );
    }

    #[test]
    fn pressing_setari_inserts_the_settings_open_marker() {
        let mut app = test_app();
        app.update();
        app.world_mut()
            .spawn((Button, Interaction::Pressed, MenuAction::Settings));
        app.update();
        assert!(
            app.world().get_resource::<SettingsOpen>().is_some(),
            "Setări opens the settings overlay without leaving the menu"
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::MainMenu,
            "settings is an overlay, not a state change"
        );
    }

    #[test]
    fn disabled_continue_button_ignores_presses() {
        let mut app = test_app();
        app.update();
        let continue_button = app
            .world_mut()
            .query_filtered::<Entity, With<DisabledButton>>()
            .iter(app.world())
            .next()
            .expect("Continuă button exists");
        app.world_mut()
            .entity_mut(continue_button)
            .insert(Interaction::Pressed);
        app.update();
        app.update();

        let state = app.world().resource::<State<GameState>>();
        assert_eq!(*state.get(), GameState::MainMenu, "state unchanged");
        let background = app.world().get::<BackgroundColor>(continue_button);
        assert_eq!(
            background.map(|b| b.0),
            Some(BUTTON_DISABLED),
            "disabled button keeps its greyed-out background"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pressing_quit_writes_app_exit() {
        let mut app = test_app();
        app.update();
        app.world_mut()
            .spawn((Button, Interaction::Pressed, MenuAction::Quit));
        app.update();
        assert!(app.should_exit().is_some(), "quit must raise AppExit");
    }

    // --- Continuă / save-load integration ---

    use crate::character::Attributes;
    use crate::creation::PlayerCharacter;
    use crate::items::ItemId;
    use crate::progression::{Level, LifetimeEarnings, Wallet};
    use crate::roster::LadderProgress;
    use crate::save::SaveGame;
    use crate::shop::{OwnedItems, PlayerEquipment};
    use std::collections::HashSet;

    /// A valid mid-run save as stored JSON, resuming into the arena
    /// ([`ResumeDestination::Fight`]) -- the destination every pre-#217 test
    /// in this module already assumed.
    fn saved_run_json() -> String {
        saved_run_json_with_destination(ResumeDestination::Fight)
    }

    /// Like [`saved_run_json`], but with an explicit [`ResumeDestination`] --
    /// used to prove **Continuă** follows the shop destination too (#217).
    fn saved_run_json_with_destination(resume_destination: ResumeDestination) -> String {
        let player = PlayerCharacter {
            name: "Greuceanu".to_string(),
            attributes: Attributes {
                putere: 6,
                agilitate: 2,
                vitalitate: 4,
                noroc: 2,
                atac: 3,
                aparare: 2,
                carisma: 1,
                magie: 1,
            },
            appearance: crate::character::PlayerAppearance::default(),
            definition: crate::character::CharacterDefinition::legacy_human(
                crate::character::PlayerAppearance::default(),
            ),
            caster: crate::spells::CasterState::default(),
        };
        let level = Level {
            level: 3,
            xp: 40,
            unspent_points: 1,
        };
        let mut equipment = crate::items::Equipment::default();
        equipment.equip(ItemId::ToporDePadurar);
        SaveGame::capture(
            &player,
            &level,
            &Wallet(210),
            &LifetimeEarnings(260),
            &OwnedItems(HashSet::from([ItemId::ToporDePadurar])),
            &PlayerEquipment(equipment),
            &LadderProgress(4),
            crate::roster::CampaignSeed::default(),
            None,
            resume_destination,
        )
        .to_json()
        .expect("plain data serializes")
    }

    /// The menu app over an in-memory save store seeded with `json`. Builds
    /// its own app (rather than calling [`test_app`]) so the store is
    /// inserted *before* the menu ever spawns: [`test_app`] now settles all
    /// the way to `MainMenu` on its own (#114), which would spawn the menu
    /// (and lock in `Continuă`'s enabled/disabled state) before this
    /// function got a chance to insert the store it depends on.
    fn test_app_with_save(
        json: Option<&str>,
    ) -> (App, std::sync::Arc<std::sync::Mutex<Option<String>>>) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            CorePlugin,
            crate::flow::FlowPlugin,
            MenuPlugin,
        ));
        let (store, cell) = SaveStore::in_memory();
        if let Some(json) = json {
            store.store(json);
        }
        app.insert_resource(store);
        app.update(); // PreStartup runs; no `AssetServer` -> fall-through queued.
        app.update(); // fall-through applies; `OnEnter(MainMenu)` spawns the menu.
        (app, cell)
    }

    fn continue_button(app: &mut App) -> Option<Entity> {
        app.world_mut()
            .query_filtered::<(Entity, &MenuAction), With<Button>>()
            .iter(app.world())
            .find(|&(_, &action)| action == MenuAction::Continue)
            .map(|(entity, _)| entity)
    }

    #[test]
    fn a_valid_save_enables_continua() {
        let (mut app, _cell) = test_app_with_save(Some(&saved_run_json()));
        let button = continue_button(&mut app).expect("Continuă carries MenuAction::Continue");
        assert!(
            !app.world().entity(button).contains::<DisabledButton>(),
            "the resumable button is not a disabled marker"
        );
        assert_eq!(count::<DisabledButton>(&mut app), 0);
    }

    #[test]
    fn pressing_continua_restores_the_run_and_enters_the_fight() {
        let (mut app, _cell) = test_app_with_save(Some(&saved_run_json()));
        let button = continue_button(&mut app).expect("Continuă is enabled");
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update(); // handler restores + queues the transition
        app.update(); // transition applies

        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Fight,
            "Continuă resumes straight into the fight"
        );
        let player = app.world().resource::<PlayerCharacter>();
        assert_eq!(player.name, "Greuceanu");
        assert_eq!(
            player.attributes,
            Attributes {
                putere: 6,
                agilitate: 2,
                vitalitate: 4,
                noroc: 2,
                atac: 3,
                aparare: 2,
                carisma: 1,
                magie: 1,
            }
        );
        assert_eq!(
            *app.world().resource::<Level>(),
            Level {
                level: 3,
                xp: 40,
                unspent_points: 1,
            }
        );
        assert_eq!(*app.world().resource::<Wallet>(), Wallet(210));
        assert_eq!(
            *app.world().resource::<LifetimeEarnings>(),
            LifetimeEarnings(260),
            "the saved lifetime-earnings total is restored too (#193)"
        );
        assert_eq!(
            *app.world().resource::<OwnedItems>(),
            OwnedItems(HashSet::from([ItemId::ToporDePadurar]))
        );
        assert_eq!(
            app.world()
                .resource::<PlayerEquipment>()
                .0
                .equipped(crate::items::Slot::Weapon),
            Some(ItemId::ToporDePadurar)
        );
        assert_eq!(
            *app.world().resource::<LadderProgress>(),
            LadderProgress(4),
            "the run resumes on the saved opponent"
        );
    }

    /// #217: a save whose stored [`ResumeDestination`] is `Shop` resumes
    /// straight into the shop, not the arena -- `MenuAction::Continue` emits
    /// exactly one flow intent, chosen from the save, and restores every run
    /// resource exactly like the Fight-destination case above.
    #[test]
    fn pressing_continua_resumes_into_the_shop_when_the_saved_destination_is_shop() {
        let (mut app, _cell) = test_app_with_save(Some(&saved_run_json_with_destination(
            ResumeDestination::Shop,
        )));
        let button = continue_button(&mut app).expect("Continuă is enabled");
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update(); // handler restores + queues the transition
        app.update(); // transition applies

        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Shop,
            "Continuă resumes into the shop when that's the saved destination"
        );
        assert_eq!(
            *app.world().resource::<Wallet>(),
            Wallet(210),
            "run resources are restored exactly like the Fight-destination case"
        );
    }

    /// #129: a save whose stored [`ResumeDestination`] is `Town` -- the
    /// default every non-shop checkpoint writes since the hub landed --
    /// resumes into the town hub, restoring the run exactly like the other
    /// destinations.
    #[test]
    fn pressing_continua_resumes_into_the_town_hub_when_the_saved_destination_is_town() {
        let (mut app, _cell) = test_app_with_save(Some(&saved_run_json_with_destination(
            ResumeDestination::Town,
        )));
        let button = continue_button(&mut app).expect("Continuă is enabled");
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update(); // handler restores + queues the transition
        app.update(); // transition applies

        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Town,
            "Continuă resumes into the town hub when that's the saved destination"
        );
        assert_eq!(
            *app.world().resource::<Wallet>(),
            Wallet(210),
            "run resources are restored exactly like the other destinations"
        );
    }

    // --- #201: recoverable-invalid-save menu states ---

    fn recover_button(app: &mut App) -> Option<Entity> {
        app.world_mut()
            .query_filtered::<Entity, With<RecoverSaveButton>>()
            .iter(app.world())
            .next()
    }

    /// A future-version save: a well-formed payload, just claiming a version
    /// this build has never seen (see `save::snapshot::SnapshotLoadError::FutureVersion`).
    fn future_version_save_json() -> String {
        let mut save = SaveGame::from_json(&saved_run_json()).expect("saved_run_json is valid");
        save.version = crate::save::CURRENT_VERSION + 1;
        save.to_json().expect("plain data serializes")
    }

    #[test]
    fn a_corrupt_save_shows_a_recovery_button_and_preserves_the_data_until_recovery() {
        let (mut app, cell) = test_app_with_save(Some("garbage, not JSON"));
        assert!(
            continue_button(&mut app).is_none(),
            "no resumable button for a corrupt save"
        );
        assert!(
            recover_button(&mut app).is_some(),
            "a Romanian recovery action is shown instead of silently discarding the save"
        );
        assert_eq!(
            count::<DisabledButton>(&mut app),
            0,
            "the recovery button is clickable, not the disabled marker"
        );
        assert!(
            cell.lock().expect("test store lock").is_some(),
            "the corrupt save is preserved on mere menu load -- never silently \
             discarded before the player has a chance to see and act on it"
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::MainMenu
        );
    }

    #[test]
    fn a_future_version_save_shows_the_same_recovery_button() {
        let (mut app, cell) = test_app_with_save(Some(&future_version_save_json()));
        assert!(
            continue_button(&mut app).is_none(),
            "no resumable button for a future-version save"
        );
        assert!(
            recover_button(&mut app).is_some(),
            "a future-version save gets the same Romanian recovery action as a corrupt one"
        );
        assert!(cell.lock().expect("test store lock").is_some());
    }

    #[test]
    fn pressing_the_recovery_button_clears_only_the_run_snapshot_and_never_navigates() {
        let (mut app, cell) = test_app_with_save(Some("garbage, not JSON"));
        let button = recover_button(&mut app).expect("recovery button exists for a corrupt save");
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update();

        assert_eq!(
            *cell.lock().expect("test store lock"),
            None,
            "recovery quarantines the run snapshot"
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::MainMenu,
            "recovery never navigates away from the menu"
        );
    }

    #[test]
    fn an_empty_store_keeps_continua_disabled() {
        let (mut app, _cell) = test_app_with_save(None);
        assert!(continue_button(&mut app).is_none());
        assert!(
            recover_button(&mut app).is_none(),
            "no recovery action when there is nothing stored at all"
        );
        assert_eq!(count::<DisabledButton>(&mut app), 1);
    }

    #[test]
    fn enabled_button_background_tracks_interaction() {
        let mut app = test_app();
        app.update();
        let button = app
            .world_mut()
            .spawn((Button, Interaction::Hovered, BackgroundColor(BUTTON_NORMAL)))
            .id();
        app.update();
        let bg = |app: &App| app.world().get::<BackgroundColor>(button).unwrap().0;
        assert_eq!(bg(&app), BUTTON_HOVERED, "hover feedback");
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update();
        assert_eq!(bg(&app), BUTTON_PRESSED, "pressed feedback");
        app.world_mut().entity_mut(button).insert(Interaction::None);
        app.update();
        assert_eq!(bg(&app), BUTTON_NORMAL, "returns to normal");
    }
}
