//! Passive effect views. No mutable owner, clocks, commands or save schema.
//! Phone overflow uses the existing scroll widget and, when the actual free
//! band is insufficient, the existing pause overlay (not another modal).

use bevy::prelude::*;
use bevy::text::{LineBreak, LineHeight};
use bevy::transform::TransformSystems;
use bevy::ui::UiSystems;

use super::effect_adapters::effect_summaries;
use super::effects::InstanceId;
use super::hud::{ActionBarRoot, FighterPanelRoot, HudScreen, LogPanelRoot};
use super::position::CombatSide;
use super::systems::CombatEffects;
use crate::core::{GameState, LetterboxRect, UiFont, ViewportInfo, logical_node_rect};
use crate::theme::{CREAM, GOLD, OVERLAY_PANEL, Palette};
use crate::ui_widgets::focus::{Focusable, TabIndex};
use crate::ui_widgets::{ScrollInputPlugin, Scrollable, scroll_with_wheel_and_touch};

pub(crate) const SUMMARY_FONT_SIZE: f32 = 13.0;
const LINE: f32 = 16.0;
const TILE: f32 = 18.0;
pub(super) const GAP: f32 = 8.0;
const PADDING: f32 = 6.0;
// Header + one complete row + overflow cue, including gaps/border/padding.
const MIN_BAND_HEIGHT: f32 = LINE + TILE + 2.0 + LINE + 4.0 + 2.0 * PADDING + 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SummaryPlacement {
    Desktop,
    Phone,
    Pause,
}

#[derive(Component)]
struct SummaryColumn {
    side: CombatSide,
    placement: SummaryPlacement,
}

/// Render identity only: no duplicate duration/timer state in the ECS view.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct EffectSummaryRow {
    pub instance: InstanceId,
    pub side: CombatSide,
    pub placement: SummaryPlacement,
}

#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct EffectSummaryText {
    pub row: EffectSummaryRow,
    pub shape: bool,
}
impl EffectSummaryText {
    fn debug_name(self) -> Name {
        Name::new(format!(
            "effect/{:?}/{:?}/{}/{}",
            self.row.placement,
            self.row.side,
            self.row.instance.0,
            if self.shape {
                "shape"
            } else {
                "label-duration"
            }
        ))
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct EffectOwnerHeading {
    pub side: CombatSide,
    pub placement: SummaryPlacement,
}
impl EffectOwnerHeading {
    fn debug_name(self) -> Name {
        Name::new(format!("effect-owner/{:?}/{:?}", self.placement, self.side))
    }
}

/// Geometry/access projection only, never remaining-duration state. The phone
/// frame also reports clipped desktop columns to the same existing pause path.
#[derive(Component, Default)]
pub(crate) struct PhoneEffectStrip {
    pub available: Option<Rect>,
    pub ready: bool,
    pub needs_details: bool,
    has_effects: bool,
}
impl PhoneEffectStrip {
    pub(super) fn needs_pause_details(&self) -> bool {
        self.has_effects && (!self.ready || self.needs_details)
    }
}
#[derive(Component)]
struct PhoneScroll;
#[derive(Component)]
struct OverflowCue;
#[derive(Component)]
pub(super) struct PauseEffectAccessLabel;

/// Ordering contract for the pause view hook without exposing view queries.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct EffectSummarySync;

pub(super) struct EffectUiPlugin;
impl Plugin for EffectUiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ScrollInputPlugin)
            .add_systems(
                Update,
                (
                    sync_summaries.in_set(EffectSummarySync),
                    anchor_desktop_log,
                    // Settings already drives this shared helper; do not
                    // apply the same wheel/touch delta twice while it is open.
                    scroll_with_wheel_and_touch
                        .run_if(not(resource_exists::<crate::settings::SettingsOpen>)),
                )
                    .chain()
                    .after(super::hud::apply_responsive_hud_layout)
                    .run_if(in_state(GameState::Fight)),
            )
            .add_systems(
                PostUpdate,
                place_phone_strip
                    .after(UiSystems::Layout)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(GameState::Fight)),
            );
    }
}

fn column(side: CombatSide, placement: SummaryPlacement) -> impl Bundle {
    (
        SummaryColumn { side, placement },
        Node {
            display: Display::None,
            flex_direction: FlexDirection::Column,
            flex_grow: if placement == SummaryPlacement::Desktop {
                0.0
            } else {
                1.0
            },
            flex_basis: if placement == SummaryPlacement::Desktop {
                Val::Auto
            } else {
                Val::Px(0.0)
            },
            min_width: Val::Px(0.0),
            width: Val::Percent(100.0),
            row_gap: Val::Px(2.0),
            max_height: if placement == SummaryPlacement::Desktop {
                Val::Vh(20.0)
            } else {
                Val::Auto
            },
            overflow: if placement == SummaryPlacement::Desktop {
                Overflow::scroll_y()
            } else {
                Overflow::default()
            },
            ..default()
        },
        ScrollPosition::default(),
    )
}

pub(super) fn desktop_summary(side: CombatSide) -> impl Bundle {
    column(side, SummaryPlacement::Desktop)
}

pub(super) fn phone_strip(font: &UiFont) -> impl Bundle {
    (
        PhoneEffectStrip::default(),
        Visibility::Hidden,
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            padding: UiRect::all(Val::Px(PADDING)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(OVERLAY_PANEL),
        BorderColor::all(GOLD),
        children![
            (
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(GAP),
                    min_height: Val::Px(0.0),
                    flex_shrink: 1.0,
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                PhoneScroll,
                Scrollable,
                ScrollPosition::default(),
                children![
                    column(CombatSide::Player, SummaryPlacement::Phone),
                    column(CombatSide::Enemy, SummaryPlacement::Phone)
                ]
            ),
            (
                OverflowCue,
                Node {
                    display: Display::None,
                    ..default()
                },
                Text::new("Glisează · Lista completă în Pauză"),
                font.text_font(SUMMARY_FONT_SIZE),
                LineHeight::Px(LINE),
                TextColor(CREAM)
            ),
        ],
    )
}

/// Only added by the ordinary pause overlay's bounded single scroll root.
/// This content is not another scroller. Read-only focus rows let the existing
/// focus-scroll reveal every value along with the retained ordinary controls.
pub(super) fn pause_details() -> impl Bundle {
    (
        Node {
            width: Val::Px(260.0),
            flex_direction: FlexDirection::Row,
            flex_shrink: 0.0,
            column_gap: Val::Px(GAP),
            ..default()
        },
        children![
            column(CombatSide::Player, SummaryPlacement::Pause),
            column(CombatSide::Enemy, SummaryPlacement::Pause)
        ],
    )
}

/// Move the live log, never recreate it or alter its history. The absent-
/// effect/phone branch restores every changed placement field from the legacy
/// HUD constructor, so viewport and effect transitions cannot accumulate drift.
fn anchor_desktop_log(
    mut commands: Commands,
    viewport: Res<ViewportInfo>,
    effects: Option<Res<CombatEffects>>,
    roots: Query<Entity, With<HudScreen>>,
    panels: Query<(Entity, &FighterPanelRoot)>,
    mut logs: Query<(Entity, &mut Node, &ChildOf), With<LogPanelRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let expanded = !viewport.is_mobile
        && effects
            .as_ref()
            .is_some_and(|effects| effects.0.on(CombatSide::Enemy).next().is_some());
    let parent = if expanded {
        panels
            .iter()
            .find(|(_, panel)| panel.0 == CombatSide::Enemy)
            .map(|(entity, _)| entity)
            .unwrap_or(root)
    } else {
        root
    };
    let legacy = super::hud::log_layout(viewport.is_mobile);
    for (entity, mut node, current_parent) in &mut logs {
        if current_parent.parent() != parent {
            commands.entity(entity).insert(ChildOf(parent));
        }
        let (top, left, right, width, margin_top) = if expanded {
            (
                Val::Percent(100.0),
                Val::Auto,
                Val::Px(0.0),
                legacy.width,
                Val::Px(GAP),
            )
        } else {
            (
                legacy.top,
                legacy.left,
                legacy.right,
                legacy.width,
                legacy.margin.top,
            )
        };
        if node.top != top {
            node.top = top;
        }
        if node.left != left {
            node.left = left;
        }
        if node.right != right {
            node.right = right;
        }
        if node.width != width {
            node.width = width;
        }
        if node.margin.top != margin_top {
            node.margin.top = margin_top;
        }
    }
}

fn sync_summaries(
    mut commands: Commands,
    effects: Option<Res<CombatEffects>>,
    viewport: Res<ViewportInfo>,
    font: Res<UiFont>,
    palette: Res<Palette>,
    mut columns: Query<(Entity, Ref<SummaryColumn>, &mut Node)>,
) {
    let changed = effects.as_ref().is_some_and(|effects| effects.is_changed())
        || font.is_changed()
        || palette.is_changed();
    let any = effects
        .as_ref()
        .is_some_and(|effects| effects.0.iter().next().is_some());
    for (entity, column, mut node) in &mut columns {
        if column.is_added() && column.placement == SummaryPlacement::Desktop {
            commands.entity(entity).insert(Scrollable);
        }
        let rebuild = changed
            || column.is_added()
            || (viewport.is_changed() && column.placement != SummaryPlacement::Pause);
        if !rebuild {
            continue;
        }
        let active = any
            && match column.placement {
                SummaryPlacement::Desktop => !viewport.is_mobile,
                SummaryPlacement::Phone => viewport.is_mobile,
                SummaryPlacement::Pause => true,
            };
        let summaries = effects
            .as_ref()
            .map(|effects| effect_summaries(&effects.0, column.side))
            .unwrap_or_default();
        node.display =
            if active && (column.placement != SummaryPlacement::Desktop || !summaries.is_empty()) {
                Display::Flex
            } else {
                Display::None
            };
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parent| {
                if node.display == Display::None {
                    return;
                }
                if column.placement != SummaryPlacement::Desktop {
                    let heading = EffectOwnerHeading {
                        side: column.side,
                        placement: column.placement,
                    };
                    parent.spawn((
                        heading,
                        heading.debug_name(),
                        Text::new(if column.side == CombatSide::Player {
                            "Tu"
                        } else {
                            "Adversar"
                        }),
                        font.text_font(SUMMARY_FONT_SIZE),
                        LineHeight::Px(LINE),
                        TextColor(palette.text_primary),
                    ));
                    if summaries.is_empty() {
                        parent.spawn((
                            Text::new("Fără efecte"),
                            font.text_font(SUMMARY_FONT_SIZE),
                            LineHeight::Px(LINE),
                            TextColor(palette.text_primary),
                        ));
                    }
                }
                for summary in summaries {
                    let metadata = EffectSummaryRow {
                        instance: summary.instance,
                        side: summary.target,
                        placement: column.placement,
                    };
                    let shape = EffectSummaryText {
                        row: metadata,
                        shape: true,
                    };
                    let line = EffectSummaryText {
                        row: metadata,
                        shape: false,
                    };
                    let mut row = parent.spawn((
                        metadata,
                        Node {
                            width: Val::Percent(100.0),
                            min_width: Val::Px(0.0),
                            flex_shrink: 0.0,
                            align_items: AlignItems::FlexStart,
                            column_gap: Val::Px(4.0),
                            ..default()
                        },
                    ));
                    if column.placement == SummaryPlacement::Pause {
                        row.insert((Focusable, TabIndex(0), Interaction::None));
                    }
                    row.with_children(|row| {
                        row.spawn((
                            Node {
                                width: Val::Px(TILE),
                                height: Val::Px(TILE),
                                flex_shrink: 0.0,
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BorderColor::all(palette.text_primary),
                            children![(
                                Text::new(summary.shape),
                                font.text_font(SUMMARY_FONT_SIZE),
                                LineHeight::Px(LINE),
                                TextColor(palette.text_primary),
                                shape,
                                shape.debug_name()
                            )],
                        ));
                        row.spawn((
                            Text::new(summary.line()),
                            font.text_font(SUMMARY_FONT_SIZE),
                            LineHeight::Px(LINE),
                            TextColor(palette.text_primary),
                            Node {
                                flex_grow: 1.0,
                                flex_basis: Val::Px(0.0),
                                min_width: Val::Px(0.0),
                                ..default()
                            },
                            TextLayout::linebreak(LineBreak::WordOrCharacter),
                            line,
                            line.debug_name(),
                        ));
                    });
                }
            });
    }
}

/// Actual stage/window/palette geometry, never a particular screenshot's y.
fn free_phone_band(stage: Rect, window: Rect, palette: Rect) -> Option<Rect> {
    if !window.contains(stage.min) || !window.contains(stage.max) || palette.is_empty() {
        return None;
    }
    let min = Vec2::new(stage.min.x.max(window.min.x) + GAP, stage.max.y + GAP);
    let max = Vec2::new(
        stage.max.x.min(window.max.x) - GAP,
        palette.min.y.min(window.max.y) - GAP,
    );
    (max.x > min.x && max.y - min.y >= MIN_BAND_HEIGHT).then_some(Rect { min, max })
}

type EffectScrollMetrics<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        Option<&'static SummaryColumn>,
        Has<PhoneScroll>,
    ),
    Or<(With<SummaryColumn>, With<PhoneScroll>)>,
>;
type EffectAccessControls<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        &'static mut Text,
        &'static mut TextFont,
        Has<PauseEffectAccessLabel>,
    ),
    (
        Or<(With<PauseEffectAccessLabel>, With<OverflowCue>)>,
        Without<PhoneEffectStrip>,
    ),
>;

// Read after layout, before inherited visibility propagates: a pending resize
// cannot draw a stale strip over the arena/palette. Style changes settle on the
// next layout; unavailable metrics do not flap a previously-known access hint.
fn place_phone_strip(
    viewport: Res<ViewportInfo>,
    letterbox: Res<LetterboxRect>,
    effects: Option<Res<CombatEffects>>,
    palette: Query<(&UiGlobalTransform, &ComputedNode), With<ActionBarRoot>>,
    mut strips: Query<(
        &mut PhoneEffectStrip,
        &mut Node,
        &mut Visibility,
        &UiGlobalTransform,
        &ComputedNode,
    )>,
    scroll: EffectScrollMetrics,
    mut controls: EffectAccessControls,
) {
    let Ok((mut state, mut node, mut visibility, transform, computed)) = strips.single_mut() else {
        return;
    };
    state.has_effects = effects
        .as_ref()
        .is_some_and(|effects| effects.0.iter().next().is_some());
    let desktop_overflow = !viewport.is_mobile
        && scroll.iter().any(|(node, column, _)| {
            column.is_some_and(|column| column.placement == SummaryPlacement::Desktop)
                && (node.content_size().y > node.size().y + 0.5
                    || node.content_size().x > node.size().x + 0.5)
        });
    let desktop_ready = !viewport.is_mobile
        && scroll
            .iter()
            .filter(|(_, column, _)| {
                column.is_some_and(|column| {
                    column.placement == SummaryPlacement::Desktop
                        && effects
                            .as_ref()
                            .is_some_and(|effects| effects.0.on(column.side).next().is_some())
                })
            })
            .all(|(node, _, _)| node.size().min_element() > 0.0);
    let mut overflow = false;
    if !state.has_effects {
        node.display = Display::None;
        *visibility = Visibility::Hidden;
        state.ready = false;
        state.available = None;
        state.needs_details = false;
    } else if !viewport.is_mobile {
        node.display = Display::None;
        *visibility = Visibility::Hidden;
        state.ready = desktop_ready;
        state.available = None;
        // Unknown post-layout metrics must not flap an existing access hint
        // or remove a still-focused fallback on a single resize frame.
        if desktop_ready {
            state.needs_details = desktop_overflow;
        }
    } else if let Ok((palette_transform, palette_node)) = palette.single() {
        if palette_node.size().min_element() > 0.0 {
            let stage = Rect::from_corners(letterbox.position, letterbox.position + letterbox.size);
            let window = Rect::from_corners(Vec2::ZERO, Vec2::new(viewport.width, viewport.height));
            state.available = free_phone_band(
                stage,
                window,
                logical_node_rect(palette_transform, palette_node),
            );
            if let Some(band) = state.available {
                node.display = Display::Flex;
                node.left = Val::Px(band.min.x - letterbox.position.x);
                node.top = Val::Px(band.min.y - letterbox.position.y);
                node.width = Val::Px(band.width());
                node.max_height = Val::Px(band.height());
                let rect = logical_node_rect(transform, computed);
                // Pixel rounding may move an edge by half a logical pixel;
                // the real window/stage/palette checks remain strict.
                let palette_rect = logical_node_rect(palette_transform, palette_node);
                state.ready = !rect.is_empty()
                    && band.inflate(0.5).contains(rect.min)
                    && band.inflate(0.5).contains(rect.max)
                    && window.contains(rect.min)
                    && window.contains(rect.max)
                    && rect.intersect(stage).is_empty()
                    && rect.intersect(palette_rect).is_empty();
                overflow = scroll
                    .iter()
                    .any(|(node, _, phone)| phone && node.content_size().y > node.size().y + 0.5);
                state.needs_details = overflow;
                *visibility = if state.ready {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            } else {
                node.display = Display::None;
                *visibility = Visibility::Hidden;
                state.ready = false;
                state.needs_details = true;
            }
        } else {
            state.ready = false;
            *visibility = Visibility::Hidden;
        }
    } else {
        state.ready = false;
        *visibility = Visibility::Hidden;
    }
    for (mut control_node, mut text, mut font, access_label) in &mut controls {
        if access_label {
            let details = state.has_effects && state.needs_details;
            let desired = if details { "Pauză\nEfecte" } else { "||" };
            if text.0 != desired {
                text.0 = desired.into();
                font.font_size = FontSize::Px(if details { SUMMARY_FONT_SIZE } else { 24.0 });
            }
        } else {
            control_node.display = if overflow {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_band_is_derived_from_current_stage_window_and_palette() {
        let window = Rect::new(0.0, 0.0, 640.0, 1000.0);
        let stage = Rect::new(20.0, 100.0, 620.0, 550.0);
        let palette = Rect::new(8.0, 850.0, 632.0, 992.0);
        let band = free_phone_band(stage, window, palette).unwrap();
        assert_eq!(band, Rect::new(28.0, 558.0, 612.0, 842.0));
        assert!(band.intersect(stage).is_empty() && band.intersect(palette).is_empty());
        let taller_palette = Rect::new(8.0, 730.0, 632.0, 992.0);
        assert_eq!(
            free_phone_band(stage, window, taller_palette)
                .unwrap()
                .max
                .y,
            722.0
        );
        let resized = Rect::new(0.0, 0.0, 400.0, 800.0);
        let resized_stage = Rect::new(0.0, 100.0, 400.0, 500.0);
        assert_eq!(
            free_phone_band(resized_stage, resized, Rect::new(8.0, 680.0, 392.0, 792.0)).unwrap(),
            Rect::new(8.0, 508.0, 392.0, 672.0)
        );
    }

    #[test]
    fn insufficient_or_unresolved_geometry_uses_explicit_pause_access_not_overlap() {
        let window = Rect::new(0.0, 0.0, 390.0, 600.0);
        let stage = Rect::new(0.0, 100.0, 390.0, 500.0);
        assert!(free_phone_band(stage, window, Rect::new(8.0, 550.0, 382.0, 592.0)).is_none());
        assert!(free_phone_band(stage, window, Rect::default()).is_none());
        assert!(
            free_phone_band(
                Rect::new(-1.0, 0.0, 390.0, 500.0),
                window,
                Rect::new(8.0, 580.0, 382.0, 592.0)
            )
            .is_none()
        );
        let mut state = PhoneEffectStrip {
            has_effects: true,
            ..default()
        };
        assert!(
            state.needs_pause_details(),
            "unresolved layout still has a reachable ordinary pause path"
        );
        state.ready = true;
        assert!(!state.needs_pause_details());
        state.needs_details = true;
        assert!(
            state.needs_pause_details(),
            "bounded overflow advertises the complete list"
        );
    }
}
