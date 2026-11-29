//! #162 evidence through the existing review bridge, not another runner.
//! Reads actual UI text/font/glyph/clip facts; only the static fixture mutates
//! the owner, atomically, in a paused quiescent review duel.
use super::TargetRect;
use crate::combat::effect_adapters::fixtures::{FIGHT_BUFF, FIGHT_DEBUFF};
use crate::combat::effect_ui::{
    EffectOwnerHeading, EffectSummaryRow, EffectSummaryText, PhoneEffectStrip, SummaryPlacement,
};
use crate::combat::effects::GUARD;
use crate::combat::pause::PauseAction;
use crate::combat::systems::{CombatEffects, CombatPresentation};
use crate::combat::{CombatRng, CombatSide, CombatTurn};
use crate::core::{GameState, logical_node_rect};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::text::TextLayoutInfo;
use rand::RngExt as _;

#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub(super) struct EffectPanelFact {
    pub side: String,
    pub rect: TargetRect,
}
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub(super) struct EffectLayout {
    pub mobile: bool,
    pub stage: TargetRect,
    pub window: TargetRect,
    pub palette: TargetRect,
    pub panels: Vec<EffectPanelFact>,
    pub logs: Vec<TargetRect>,
    pub fighters: [TargetRect; 2],
}
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
struct RowFact {
    instance: u64,
    side: String,
    rect: TargetRect,
    fully_visible: bool,
    action_like: bool,
}
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
struct TextFact {
    instance: Option<u64>,
    side: String,
    kind: &'static str,
    text: String,
    font_px: f32,
    glyph_count: usize,
    alpha: f32,
    rect: TargetRect,
    fully_visible: bool,
}
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub(super) struct EffectEvidenceSnapshot {
    // State-only diagnostic, not definitions/presentation or a save payload.
    owner_checkpoint: String,
    rng_word_pos: String,
    next_roll: u32,
    turn: String,
    presentation_busy: bool,
    layout: EffectLayout,
    rows: Vec<RowFact>,
    texts: Vec<TextFact>,
    phone_strip: Option<TargetRect>,
    strip_ready: bool,
    needs_details: bool,
}

type EvidenceTexts<'w, 's> = Query<
    'w,
    's,
    (
        &'static Text,
        &'static TextFont,
        &'static TextColor,
        &'static UiGlobalTransform,
        &'static ComputedNode,
        Option<&'static CalculatedClip>,
        Option<&'static InheritedVisibility>,
        Option<&'static TextLayoutInfo>,
        Option<&'static EffectSummaryText>,
        Option<&'static EffectOwnerHeading>,
    ),
    Or<(With<EffectSummaryText>, With<EffectOwnerHeading>)>,
>;
type EvidenceRows<'w, 's> = Query<
    'w,
    's,
    (
        &'static EffectSummaryRow,
        &'static UiGlobalTransform,
        &'static ComputedNode,
        Option<&'static CalculatedClip>,
        Option<&'static InheritedVisibility>,
        Has<Button>,
        Has<PauseAction>,
    ),
>;

#[derive(SystemParam)]
pub(super) struct EffectEvidence<'w, 's> {
    owner: Option<Res<'w, CombatEffects>>,
    rng: Option<Res<'w, CombatRng>>,
    turn: Option<Res<'w, CombatTurn>>,
    presentation: Option<Res<'w, CombatPresentation>>,
    rows: EvidenceRows<'w, 's>,
    texts: EvidenceTexts<'w, 's>,
    strip: Query<
        'w,
        's,
        (
            &'static PhoneEffectStrip,
            &'static UiGlobalTransform,
            &'static ComputedNode,
        ),
    >,
}

fn rendered_rect(
    transform: &UiGlobalTransform,
    node: &ComputedNode,
    clip: Option<&CalculatedClip>,
    visibility: Option<&InheritedVisibility>,
) -> (TargetRect, bool) {
    let rect = logical_node_rect(transform, node);
    let unclipped = clip.is_none_or(|clip| {
        let scale = node.inverse_scale_factor();
        let clip = Rect::from_corners(clip.clip.min * scale, clip.clip.max * scale).inflate(0.5);
        clip.contains(rect.min) && clip.contains(rect.max)
    });
    (
        TargetRect::from_rect(rect),
        !rect.is_empty() && visibility.is_some_and(|visibility| visibility.get()) && unclipped,
    )
}

impl EffectEvidence<'_, '_> {
    pub(super) fn capture(&self, layout: EffectLayout) -> Option<EffectEvidenceSnapshot> {
        let owner = self.owner.as_deref()?;
        let rng = self.rng.as_deref()?;
        let turn = self.turn.as_deref()?;
        let placement = if layout.mobile {
            SummaryPlacement::Phone
        } else {
            SummaryPlacement::Desktop
        };
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter(|(row, ..)| row.placement == placement)
            .map(
                |(row, transform, node, clip, visibility, button, pause_action)| {
                    let (rect, fully_visible) = rendered_rect(transform, node, clip, visibility);
                    RowFact {
                        instance: row.instance.0,
                        side: format!("{:?}", row.side),
                        rect,
                        fully_visible,
                        action_like: button || pause_action,
                    }
                },
            )
            .collect();
        rows.sort_by_key(|row| row.instance);
        let texts = self
            .texts
            .iter()
            .filter_map(
                |(
                    text,
                    font,
                    color,
                    transform,
                    node,
                    clip,
                    visibility,
                    glyphs,
                    summary,
                    heading,
                )| {
                    let (instance, side, located, kind) = if let Some(summary) = summary {
                        (
                            Some(summary.row.instance.0),
                            summary.row.side,
                            summary.row.placement,
                            if summary.shape {
                                "shape"
                            } else {
                                "label-duration"
                            },
                        )
                    } else if let Some(heading) = heading {
                        (None, heading.side, heading.placement, "owner")
                    } else {
                        return None;
                    };
                    if located != placement {
                        return None;
                    }
                    let (rect, fully_visible) = rendered_rect(transform, node, clip, visibility);
                    Some(TextFact {
                        instance,
                        side: format!("{side:?}"),
                        kind,
                        text: text.0.clone(),
                        font_px: match font.font_size {
                            FontSize::Px(px) => px,
                            _ => 0.0,
                        },
                        glyph_count: glyphs.map_or(0, |glyphs| glyphs.glyphs.len()),
                        alpha: color.0.to_srgba().alpha,
                        rect,
                        fully_visible,
                    })
                },
            )
            .collect();
        let strip = self.strip.single().ok();
        Some(EffectEvidenceSnapshot {
            owner_checkpoint: format!("{:?}", owner.0.checkpoint()),
            rng_word_pos: rng.0.get_word_pos().to_string(),
            next_roll: rng.0.clone().random_range(0..100u32),
            turn: format!("{turn:?}"),
            presentation_busy: self
                .presentation
                .as_deref()
                .is_some_and(CombatPresentation::is_busy),
            layout,
            rows,
            texts,
            phone_strip: strip.and_then(|(state, transform, node)| {
                state
                    .ready
                    .then(|| TargetRect::from_rect(logical_node_rect(transform, node)))
            }),
            strip_ready: strip.is_some_and(|(state, ..)| state.ready),
            needs_details: strip.is_some_and(|(state, ..)| state.needs_details),
        })
    }
}

/// No definition/modifier input. IDs, semantics and presentation come only from
/// source fixtures; cloning is private atomic construction, never another clock.
pub(super) fn seed_fixture(world: &mut World) {
    let quiescent = world
        .get_resource::<State<GameState>>()
        .is_some_and(|state| *state.get() == GameState::Fight)
        && world
            .get_resource::<CombatTurn>()
            .is_some_and(|turn| turn.side == CombatSide::Player && !turn.over)
        && world
            .get_resource::<CombatPresentation>()
            .is_some_and(|state| !state.is_busy())
        && world
            .get_resource::<Time<Virtual>>()
            .is_some_and(|time| time.is_paused());
    let Some(owner) = world.get_resource::<CombatEffects>() else {
        return;
    };
    if !quiescent || owner.0.iter().next().is_some() {
        warn!("review: effect fixture requires an empty quiescent paused duel");
        return;
    }
    let mut candidate = owner.0.clone();
    for (definition, source, target) in [
        (GUARD, CombatSide::Player, CombatSide::Player),
        (FIGHT_DEBUFF, CombatSide::Enemy, CombatSide::Player),
        (FIGHT_BUFF, CombatSide::Enemy, CombatSide::Enemy),
    ] {
        if let Err(error) = candidate.apply(definition, source, target) {
            warn!("review: invalid source effect fixture: {error:?}");
            return;
        }
    }
    world.resource_mut::<CombatEffects>().0 = candidate;
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    #[test]
    fn static_fixture_requires_paused_quiescence_is_atomic_and_never_advances_rng_or_turn() {
        let mut world = World::new();
        world.insert_resource(State::new(GameState::Fight));
        world.insert_resource(CombatEffects::default());
        world.insert_resource(CombatTurn {
            side: CombatSide::Player,
            over: false,
        });
        world.insert_resource(CombatPresentation::default());
        world.insert_resource(Time::<Virtual>::default());
        world.insert_resource(CombatRng(ChaCha8Rng::seed_from_u64(71)));
        seed_fixture(&mut world);
        assert!(world.resource::<CombatEffects>().0.iter().next().is_none());
        world.resource_mut::<Time<Virtual>>().pause();
        let rng = world.resource::<CombatRng>().0.clone();
        let turn = *world.resource::<CombatTurn>();
        seed_fixture(&mut world);
        let owner = world.resource::<CombatEffects>().0.clone();
        assert_eq!(owner.iter().count(), 3);
        assert_eq!(world.resource::<CombatRng>().0, rng);
        assert_eq!(*world.resource::<CombatTurn>(), turn);
        seed_fixture(&mut world);
        assert_eq!(
            world.resource::<CombatEffects>().0,
            owner,
            "a second request cannot renew or stack the fixture"
        );
    }
}
