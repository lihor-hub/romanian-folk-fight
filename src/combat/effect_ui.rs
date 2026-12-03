//! Passive effect views. No mutable owner, clocks, commands or save schema.
//! Phone overflow uses the existing scroll widget and, when the actual free
//! band is insufficient, the existing pause overlay (not another modal).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::text::{LineBreak, LineHeight};
use bevy::transform::TransformSystems;
use bevy::ui::UiSystems;

use super::effect_adapters::effect_summaries;
use super::effects::InstanceId;
use super::hud::{ActionBarRoot, FighterPanelRoot, HudScreen, LogPanelRoot, Pool, PoolRow};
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
const STRIP_BORDER: f32 = 1.0;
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
                PostUpdate,
                super::hud::sync_log_accessibility
                    .after(bevy::ui::UiSystems::PostLayout)
                    .before(bevy::a11y::AccessibilitySystems::Update)
                    .run_if(in_state(GameState::Fight)),
            )
            .add_systems(
                Last,
                (
                    super::hud::measure_log_painted_extent,
                    super::hud::settle_log_reader,
                )
                    .chain()
                    .run_if(in_state(GameState::Fight)),
            )
            .add_systems(
                Update,
                (
                    sync_summaries.in_set(EffectSummarySync),
                    anchor_log_below_expanded_status.after(super::hud::update_bar_fills),
                    // Settings already drives this shared helper; do not
                    // apply the same wheel/touch delta twice while it is open.
                    scroll_with_wheel_and_touch
                        .in_set(crate::ui_widgets::ScrollInputSet)
                        .run_if(not(resource_exists::<crate::settings::SettingsOpen>)),
                )
                    .chain()
                    .after(super::hud::apply_responsive_hud_layout)
                    .run_if(in_state(GameState::Fight)),
            )
            .add_systems(
                PostUpdate,
                (place_phone_strip, super::hud::settle_log_scroll_mount)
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
            border: UiRect::all(Val::Px(STRIP_BORDER)),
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

fn laid_out_rect(node: &ComputedNode, transform: &UiGlobalTransform) -> Option<Rect> {
    let rect = logical_node_rect(transform, node);
    (rect.min.is_finite() && rect.max.is_finite() && rect.width() > 0.0 && rect.height() > 0.0)
        .then_some(rect)
}

type LogPoolNodes<'w, 's> = Query<
    'w,
    's,
    (&'static PoolRow, &'static Node),
    (Without<LogPanelRoot>, Without<super::hud::LogText>),
>;
type PlacedLogRoots<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Node,
        &'static ChildOf,
        Option<&'static super::hud::BoundedPhoneLog>,
        Option<&'static bevy::a11y::AccessibilityNode>,
    ),
    With<LogPanelRoot>,
>;

/// One placement authority for the same live log, never its history/limits.
/// Extra visible pool rows use measured status geometry, not spell/preset/name
/// offsets. Nongrowth placement remains exactly the legacy constructor.
/// Panel/HUD measurements exclude the absolute log: no layout self-feedback.
#[derive(SystemParam)]
struct LogPlacementReads<'w, 's> {
    viewport: Res<'w, ViewportInfo>,
    letterbox: Res<'w, LetterboxRect>,
    effects: Option<Res<'w, CombatEffects>>,
    roots:
        Query<'w, 's, (Entity, &'static ComputedNode, &'static UiGlobalTransform), With<HudScreen>>,
    panels: Query<
        'w,
        's,
        (
            Entity,
            &'static FighterPanelRoot,
            &'static ComputedNode,
            &'static UiGlobalTransform,
        ),
    >,
    pools: LogPoolNodes<'w, 's>,
    banners: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static Visibility,
            &'static BackgroundColor,
        ),
        With<crate::announcer::BannerPanel>,
    >,
    texts: Query<'w, 's, (Entity, &'static bevy::text::TextLayoutInfo), With<super::hud::LogText>>,
    pause: Query<'w, 's, Entity, With<super::pause::PauseButton>>,
}

fn anchor_log_below_expanded_status(
    mut commands: Commands,
    reads: LogPlacementReads,
    mut focus: ResMut<crate::ui_widgets::focus::InputFocus>,
    mut text_nodes: Query<&mut Node, (With<super::hud::LogText>, Without<LogPanelRoot>)>,
    mut logs: PlacedLogRoots,
) {
    let LogPlacementReads {
        viewport,
        letterbox,
        effects,
        roots,
        panels,
        pools,
        banners,
        texts,
        pause,
    } = reads;
    let Ok((root, root_node, root_transform)) = roots.single() else {
        return;
    };
    let visible_extra_pool = |side: CombatSide| {
        pools.iter().any(|(row, node)| {
            row.pool == Pool::Mana && row.side == side && node.display != Display::None
        })
    };
    let expanded = !viewport.is_mobile
        && (visible_extra_pool(CombatSide::Enemy)
            || effects
                .as_ref()
                .is_some_and(|effects| effects.0.on(CombatSide::Enemy).next().is_some()));
    let phone_growth = viewport.is_mobile
        && (visible_extra_pool(CombatSide::Player) || visible_extra_pool(CombatSide::Enemy));
    let phone_rect = if phone_growth {
        let Some(root_rect) = laid_out_rect(root_node, root_transform) else {
            return;
        };
        let mut ceiling = letterbox.position.y - GAP;
        for (_, _, node, transform) in &panels {
            let Some(panel) = laid_out_rect(node, transform) else {
                return;
            };
            ceiling = ceiling.min(panel.min.y - GAP);
        }
        let mut intervals = vec![(GAP, ceiling)];
        for (node, transform, visibility, background) in &banners {
            if *visibility == Visibility::Hidden || background.0.alpha() <= 0. {
                continue;
            }
            let Some(banner) = laid_out_rect(node, transform) else {
                return;
            };
            let mut next = Vec::new();
            for (lo, hi) in intervals {
                if banner.max.y + GAP <= lo || banner.min.y - GAP >= hi {
                    next.push((lo, hi));
                } else {
                    if banner.min.y - GAP > lo {
                        next.push((lo, banner.min.y - GAP));
                    }
                    if banner.max.y + GAP < hi {
                        next.push((banner.max.y + GAP, hi));
                    }
                }
            }
            intervals = next;
        }
        let Some((lo, hi)) = intervals
            .into_iter()
            .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        else {
            return;
        };
        let outline = crate::ui_widgets::focus::FOCUS_RING_OUTSET;
        let inset = crate::theme::PANEL_BORDER_INSET;
        // Existing15px/default1.2 log line: nominal threshold only; actual
        // glyph/clip readability and measured key page advance are proof gates.
        let min_content = 15. * 1.2 + 1.;
        if hi - lo < 2. * outline + 2. * inset + min_content {
            return;
        }
        let Ok((_, text)) = texts.single() else {
            return;
        };
        let unit = root_node.inverse_scale_factor();
        if !unit.is_finite() || unit <= 0. {
            return;
        }
        // Snap INWARD at the real physical-pixel scale. Never spend the8px
        // obstacle gap or unchanged5px outline on rounded UI borders.
        let lower = ((lo + outline) / unit).ceil() * unit;
        let upper = ((hi - outline) / unit).floor() * unit;
        let intrinsic = text.size.y + 2. * inset;
        let minimum = ((2. * inset + min_content) / unit).ceil() * unit;
        let height = (intrinsic.max(minimum).min(upper - lower) / unit).floor() * unit;
        if height < minimum {
            return;
        }
        Some(Rect::from_corners(
            Vec2::new(0., upper - height - root_rect.min.y),
            Vec2::new(root_rect.width(), upper - root_rect.min.y),
        ))
    } else {
        None
    };
    let parent = if expanded {
        panels
            .iter()
            .find(|(_, panel, _, _)| panel.0 == CombatSide::Enemy)
            .map(|(entity, _, _, _)| entity)
            .unwrap_or(root)
    } else {
        root
    };
    let legacy = super::hud::log_layout(viewport.is_mobile);
    for (entity, mut node, current_parent, bounded, accessibility) in &mut logs {
        let mut log_parent = parent;
        if let Some(slot) = phone_rect {
            if let Some(bounded) = bounded {
                log_parent = bounded.focus_group;
            }
            if node.height != Val::Px(slot.height()) {
                node.height = Val::Px(slot.height());
            }
            if bounded.is_none() {
                let Ok((text, _)) = texts.single() else {
                    continue;
                };
                let Ok(original_text_node) = text_nodes.get(text).cloned() else {
                    continue;
                };
                let group = commands
                    .spawn((
                        crate::ui_widgets::focus::TabGroup::new(-2),
                        bevy::picking::Pickable::IGNORE,
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.),
                            top: Val::Px(0.),
                            width: Val::Percent(100.),
                            height: Val::Percent(100.),
                            ..default()
                        },
                        ChildOf(root),
                    ))
                    .id();
                log_parent = group;
                let inner = commands
                    .spawn((super::hud::log_scroll_viewport(), ChildOf(entity)))
                    .id();
                commands.entity(text).insert((ChildOf(inner), Label));
                if let Ok(mut node) = text_nodes.get_mut(text) {
                    node.flex_shrink = 0.;
                }
                commands.entity(entity).insert((
                    super::hud::BoundedPhoneLog {
                        focus_group: group,
                        viewport: inner,
                        mount_pending: true,
                        reader: default(),
                        original_text_node,
                        original_accessibility: accessibility.cloned(),
                    },
                    crate::ui_widgets::ScrollTarget(inner),
                    crate::ui_widgets::focus::Focusable,
                    crate::ui_widgets::focus::TabIndex(0),
                    super::hud::log_accessibility(),
                ));
            }
        } else if let Some(bounded) = bounded {
            crate::ui_widgets::focus::redirect_focus_if_inside(
                &mut focus,
                [entity, bounded.viewport],
                pause.single().ok(),
            );
            if let Ok((text, _)) = texts.single() {
                commands
                    .entity(text)
                    .insert(ChildOf(entity))
                    .remove::<(Label, bevy::a11y::AccessibilityNode)>();
                if let Ok(mut node) = text_nodes.get_mut(text) {
                    *node = bounded.original_text_node.clone();
                }
            }
            // Preserve the original root before recursive group teardown.
            commands.entity(entity).insert(ChildOf(parent));
            commands.entity(bounded.viewport).despawn();
            commands.entity(bounded.focus_group).despawn();
            commands.entity(entity).remove::<(
                super::hud::BoundedPhoneLog,
                crate::ui_widgets::ScrollTarget,
                crate::ui_widgets::focus::Focusable,
                crate::ui_widgets::focus::TabGroup,
                crate::ui_widgets::focus::TabIndex,
                Outline,
            )>();
            if let Some(original) = &bounded.original_accessibility {
                commands.entity(entity).insert(original.clone());
            } else {
                commands
                    .entity(entity)
                    .remove::<bevy::a11y::AccessibilityNode>();
            }
            node.height = legacy.height;
        }
        if current_parent.parent() != log_parent {
            commands.entity(entity).insert(ChildOf(log_parent));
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
                phone_rect.map_or(legacy.top, |rect| Val::Px(rect.min.y)),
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
                                // Contain the text measurer's min-content probe
                                // extent; the final wrapped box owns layout.
                                // Keep X visible for negative glyph bearings.
                                overflow: Overflow::clip_y(),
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
                // Judge whether the list fits without a cue. Comparing with
                // the current cue-reduced viewport makes a once-needed cue
                // sustain its own overflow after content shrinks or resize.
                let list_capacity = (band.height() - 2.0 * (PADDING + STRIP_BORDER)).max(0.0);
                overflow = scroll.iter().any(|(node, _, phone)| {
                    phone
                        && node.content_size().y > list_capacity / node.inverse_scale_factor() + 0.5
                });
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
    fn phone_real_text_layout_does_not_request_overflow_details() {
        use super::super::effect_adapters::fixtures::{FIGHT_BUFF, FIGHT_DEBUFF};
        use super::super::effects::{ActiveEffects, GUARD};
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::input::InputPlugin,
            bevy::input_focus::InputFocusPlugin,
            bevy::input_focus::InputDispatchPlugin,
            bevy::a11y::AccessibilityPlugin,
            bevy::picking::DefaultPickingPlugins,
            WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            },
            bevy::transform::TransformPlugin,
            bevy::image::ImagePlugin::default(),
            bevy::image::TextureAtlasPlugin,
            bevy::mesh::MeshPlugin,
            bevy::camera::CameraPlugin,
            bevy::text::TextPlugin,
            bevy::ui::UiPlugin,
        ));
        let font = app
            .world_mut()
            .resource_mut::<Assets<Font>>()
            .add(Font::from_bytes(
                include_bytes!("../../assets/fonts/Alegreya-Variable.ttf").to_vec(),
            ));
        let font_resource = UiFont { font };
        app.insert_resource(UiFont {
            font: font_resource.font.clone(),
        });
        app.insert_resource(Palette::default());
        app.insert_resource(ViewportInfo {
            width: 390.0,
            height: 844.0,
            is_mobile: true,
        });
        let mut owner = ActiveEffects::default();
        owner
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        owner
            .apply(FIGHT_DEBUFF, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        owner
            .apply(FIGHT_BUFF, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        app.insert_resource(CombatEffects(owner));
        app.world_mut().spawn((
            Camera2d,
            bevy::camera::RenderTarget::None {
                size: UVec2::new(390, 844),
            },
        ));
        let before = app.world().resource::<CombatEffects>().0.clone();
        let root = app.world_mut().spawn(phone_strip(&font_resource)).id();
        let stage = app
            .world_mut()
            .spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(275.75),
                width: Val::Px(390.0),
                height: Val::Px(292.5),
                ..default()
            })
            .id();
        app.world_mut().entity_mut(stage).add_child(root);
        let palette = app
            .world_mut()
            .spawn((
                ActionBarRoot,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(16.0),
                    top: Val::Px(708.0),
                    width: Val::Px(358.0),
                    height: Val::Px(120.0),
                    ..default()
                },
            ))
            .id();
        app.insert_resource(LetterboxRect {
            position: Vec2::new(0.0, 275.75),
            size: Vec2::new(390.0, 292.5),
        });
        {
            let mut node = app.world_mut().get_mut::<Node>(root).unwrap();
            node.display = Display::Flex;
            node.width = Val::Px(374.0);
            node.max_height = Val::Px(123.75);
            node.left = Val::Px(8.0);
            node.top = Val::Px(577.0);
        }
        app.add_systems(Update, sync_summaries);
        app.add_systems(
            PostUpdate,
            place_phone_strip
                .after(UiSystems::Layout)
                .before(TransformSystems::Propagate),
        );
        for _ in 0..12 {
            app.update();
        }
        let scroll = app
            .world_mut()
            .query_filtered::<&ComputedNode, With<PhoneScroll>>()
            .single(app.world())
            .unwrap();
        println!(
            "real-font scroll size={:?} content={:?}",
            scroll.size(),
            scroll.content_size()
        );
        assert!(
            scroll.size().min_element() > 0.0,
            "real UI layout must have resolved"
        );
        assert!(
            scroll.content_size().y <= scroll.size().y + 0.5,
            "normal fully shown fixture must not request overflow details"
        );
        let state = app.world().get::<PhoneEffectStrip>(root).unwrap();
        assert!(state.ready && !state.needs_details);
        let cue = app
            .world_mut()
            .query_filtered::<Entity, With<OverflowCue>>()
            .single(app.world())
            .unwrap();
        assert_eq!(app.world().get::<Node>(cue).unwrap().display, Display::None);
        let assert_glyph_boxes = |world: &mut World| {
            for (text, style, node, layout) in world
                .query::<(
                    &EffectSummaryText,
                    &Node,
                    &ComputedNode,
                    &bevy::text::TextLayoutInfo,
                )>()
                .iter(world)
            {
                if text.shape {
                    continue;
                }
                assert_eq!(
                    style.overflow.x,
                    bevy::ui::OverflowAxis::Visible,
                    "negative horizontal bearings must remain visible"
                );
                assert!(!layout.glyphs.is_empty());
                assert!(
                    layout.size.y <= node.size().y + 0.5,
                    "full wrapped block must be allocated, not truncated"
                );
                let bounds = Rect::from_corners(Vec2::ZERO, node.size()).inflate(0.5);
                for glyph in &layout.glyphs {
                    let ink = Rect::from_center_size(glyph.position, glyph.atlas_info.rect.size());
                    assert!(
                        bounds.min.y <= ink.min.y && bounds.max.y >= ink.max.y,
                        "vertical containment cannot clip real glyph ink: {ink:?} vs {bounds:?}"
                    );
                }
            }
        };
        assert_glyph_boxes(app.world_mut());
        // Enough space without a cue, but a stale cue would consume that space.
        app.world_mut().get_mut::<Node>(palette).unwrap().top = Val::Px(656.0);
        for _ in 0..12 {
            app.update();
        }
        assert!(
            !app.world()
                .get::<PhoneEffectStrip>(root)
                .unwrap()
                .needs_details
        );
        let labels: Vec<_> = app
            .world_mut()
            .query::<(Entity, &EffectSummaryText, &Text)>()
            .iter(app.world())
            .filter(|(_, text, _)| !text.shape)
            .map(|(entity, _, text)| (entity, text.0.clone()))
            .collect();
        for (entity, _) in &labels {
            app.world_mut().get_mut::<Text>(*entity).unwrap().0="Imobilizat cu efect foarte lung pentru verificarea înfășurării textului · 3 acțiuni".into();
        }
        for _ in 0..12 {
            app.update();
        }
        assert!(
            app.world()
                .get::<PhoneEffectStrip>(root)
                .unwrap()
                .needs_details,
            "genuine wrapped overflow must keep the existing pause access and cue"
        );
        assert_eq!(app.world().get::<Node>(cue).unwrap().display, Display::Flex);
        assert_glyph_boxes(app.world_mut());
        assert!(
            app.world_mut()
                .query::<(&EffectSummaryText, &bevy::text::TextLayoutInfo)>()
                .iter(app.world())
                .filter(|(text, _)| !text.shape)
                .all(|(_, layout)| layout.glyphs.iter().any(|glyph| glyph.line_index > 0)),
            "positive control really wraps across multiple lines"
        );
        for (entity, text) in labels {
            app.world_mut().get_mut::<Text>(entity).unwrap().0 = text;
        }
        for _ in 0..12 {
            app.update();
        }
        assert!(
            !app.world()
                .get::<PhoneEffectStrip>(root)
                .unwrap()
                .needs_details,
            "removed overflow must not leave a self-sustaining cue"
        );
        assert_eq!(app.world().get::<Node>(cue).unwrap().display, Display::None);
        assert_glyph_boxes(app.world_mut());
        assert_eq!(app.world().resource::<CombatEffects>().0, before);
    }

    #[test]
    fn phone_layout_measured_fixture_does_not_request_overflow_details() {
        use super::super::effect_adapters::fixtures::{FIGHT_BUFF, FIGHT_DEBUFF};
        use super::super::effects::{ActiveEffects, GUARD};
        use bevy::ecs::system::{RunSystemOnce, SystemState};
        use bevy::ui::{FixedMeasure, LayoutContext, NodeMeasure, ui_surface::UiSurface};
        let mut world = World::new();
        world.insert_resource(UiFont::default());
        world.insert_resource(Palette::default());
        world.insert_resource(ViewportInfo {
            width: 390.0,
            height: 844.0,
            is_mobile: true,
        });
        let mut owner = ActiveEffects::default();
        owner
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        owner
            .apply(FIGHT_DEBUFF, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        owner
            .apply(FIGHT_BUFF, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        world.insert_resource(CombatEffects(owner));
        let root = world.spawn(phone_strip(&UiFont::default())).id();
        world.run_system_once(sync_summaries).unwrap();
        let scroll = world
            .query_filtered::<Entity, With<PhoneScroll>>()
            .single(&world)
            .unwrap();
        let cue = world
            .query_filtered::<Entity, With<OverflowCue>>()
            .single(&world)
            .unwrap();
        {
            let mut node = world.get_mut::<Node>(root).unwrap();
            node.display = Display::Flex;
            node.width = Val::Px(374.0);
            node.max_height = Val::Px(123.75);
            node.left = Val::Px(8.0);
            node.top = Val::Px(577.0);
        }
        // Use the actual CI fixture's measured one-line16px text metrics,
        // through Bevy's real layout surface and the production node factory.
        let context = LayoutContext {
            scale_factor: 1.0,
            physical_size: Vec2::new(390.0, 844.0),
        };
        for show_cue in [false, true] {
            world.get_mut::<Node>(cue).unwrap().display = if show_cue {
                Display::Flex
            } else {
                Display::None
            };
            let mut surface = UiSurface::default();
            let entities: Vec<_> = world
                .query_filtered::<Entity, With<Node>>()
                .iter(&world)
                .collect();
            for entity in &entities {
                let measure = world.get::<Text>(*entity).map(|_| {
                    NodeMeasure::Fixed(FixedMeasure {
                        size: Vec2::new(100.0, 16.0),
                    })
                });
                surface.upsert_node(
                    &context,
                    *entity,
                    world.get::<Node>(*entity).unwrap(),
                    measure,
                );
            }
            for entity in &entities {
                if let Some(children) = world.get::<Children>(*entity) {
                    surface.update_children(*entity, children.iter());
                }
            }
            let mut buffers =
                SystemState::<Query<&mut bevy::text::ComputedTextBlock>>::new(&mut world);
            surface.compute_layout(
                root,
                UVec2::new(390, 844),
                &mut buffers.get_mut(&mut world).unwrap(),
                &mut bevy::text::FontCx::default(),
            );
            let (layout, _) = surface.get_layout(scroll, true).unwrap();
            let (outer, _) = surface.get_layout(root, true).unwrap();
            println!("cue={show_cue} strip={outer:?} scroll={layout:?}");
            assert!(
                layout.content_size.height <= layout.size.height + 0.5,
                "fully shown measured fixture must not request overflow details (cue={show_cue})"
            );
        }
    }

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
