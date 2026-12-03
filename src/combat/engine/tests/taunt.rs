use super::super::*;
use crate::combat::actions::{DescriptorContext, generate_action_descriptors};
use crate::combat::effects::{
    Duration, EffectCheckpoint, EffectDefinition, EffectId, RemovalReason, TAUNT_HIT_PENALTY_ID,
};
use crate::combat::systems::CombatTurn;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

fn fighter(carisma: u32) -> FighterState {
    FighterState::new(Attributes {
        carisma,
        ..Attributes::default()
    })
}
fn resolve(
    actor: &mut FighterState,
    target: &mut FighterState,
    action: CombatAction,
    owner: &mut ActiveEffects,
    side: CombatSide,
    positions: &mut DuelPositions,
    rng: &mut ChaCha8Rng,
) -> Result<ActionResolution, ActionError> {
    resolve_action_positioned(
        actor,
        target,
        action,
        DuelContext {
            positions,
            effects: owner,
        },
        side,
        rng,
    )
}
fn outcome(event: CombatEvent) -> (CombatSide, CombatSide, i32, i32, i32) {
    match event {
        CombatEvent::Taunted {
            source,
            target,
            hit_penalty,
            chance_percent,
            roll,
        }
        | CombatEvent::TauntBackfired {
            source,
            target,
            hit_penalty,
            chance_percent,
            roll,
        } => (source, target, hit_penalty, chance_percent, roll),
        _ => panic!("not a taunt event: {event:?}"),
    }
}

#[test]
fn taunt_fixed_paired_seeds_probability_caps_and_one_sample() {
    for (carisma, expected) in [
        (0, 5),
        (1, 8),
        (10, 35),
        (18, 59),
        (19, 60),
        (20, 60),
        (100, 60),
        (u32::MAX, 60),
    ] {
        let attrs = fighter(carisma).attributes;
        assert_eq!(taunt_percent(&attrs), expected);
        assert_eq!(
            attrs.carisma, carisma,
            "local safe input must not mutate base attributes"
        );
    }
    let mut counts = [[0; 2]; 6];
    for (case, (side, gap)) in [CombatSide::Player, CombatSide::Enemy]
        .into_iter()
        .flat_map(|side| [140., 250., 360.].map(|gap| (side, gap)))
        .enumerate()
    {
        for (build, charisma) in [1, 20].into_iter().enumerate() {
            for seed in 0..100 {
                let (mut actor, mut target) = (fighter(charisma), fighter(1));
                let before = (actor, target);
                let mut owner = ActiveEffects::default();
                let mut positions = DuelPositions::starting();
                positions.retreat(CombatSide::Player, (gap - 140.) / 2.);
                positions.retreat(CombatSide::Enemy, (gap - 140.) / 2.);
                assert_eq!(positions.separation(), gap);
                let original_positions = positions;
                let mut rng = ChaCha8Rng::seed_from_u64(seed);
                let mut expected = rng.clone();
                let rolled: i32 = expected.random_range(0..100);
                // Existing review next_roll is u32 at these same bounds;
                // independently pin its prediction without new telemetry.
                assert_eq!(rolled as u32, rng.clone().random_range(0..100u32));
                let chance = taunt_percent(&actor.attributes);
                let success = rolled < chance;
                let result = resolve(
                    &mut actor,
                    &mut target,
                    CombatAction::Batjocura,
                    &mut owner,
                    side,
                    &mut positions,
                    &mut rng,
                )
                .unwrap();
                assert_eq!(result.combat.len(), 1);
                let recipient = if success { side.opponent() } else { side };
                assert_eq!(
                    outcome(result.combat[0]),
                    (side, recipient, 20, chance, rolled)
                );
                assert_eq!(
                    matches!(result.combat[0], CombatEvent::Taunted { .. }),
                    success
                );
                assert_eq!(rng.get_word_pos(), expected.get_word_pos());
                assert_eq!(rng.random_range(0..100), expected.random_range(0..100));
                assert_eq!(actor.stamina, before.0.stamina - 5);
                assert_eq!(actor.hp, before.0.hp);
                assert_eq!(target, before.1);
                assert_eq!(positions, original_positions);
                let effect = owner.on(recipient).next().unwrap();
                assert_eq!(
                    (effect.source, effect.target, effect.remaining),
                    (side, recipient, Duration::Actions(1))
                );
                assert_eq!(effect.definition, TAUNT_HIT_PENALTY);
                assert_eq!(owner.iter().count(), 1);
                counts[case][build] += usize::from(success);
                if case == 0 {
                    eprintln!(
                        "TAUNT_PROB seed={seed} charisma={charisma} roll={rolled} chance={chance} success={success}"
                    );
                }
            }
        }
        assert!(counts[case][1] > counts[case][0]);
        assert_eq!(counts[case], counts[0]);
    }
    eprintln!(
        "TAUNT_PUBLISHED seeds=0..=99 low_c1/high_c20 counts={counts:?}; identical opponent/all_other_attributes/gear/pools/gaps"
    );
}

#[test]
fn taunt_all_fixed_seeds_new_and_renewed_expire_on_next_completed_owner_action() {
    let mut outcomes = [0usize; 2];
    for seed in 0..32 {
        for side in [CombatSide::Player, CombatSide::Enemy] {
            for renew in [false, true] {
                for next in crate::combat::actions::ALL_ACTIONS {
                    let (mut actor, mut target) = (fighter(1), fighter(1));
                    let mut owner = ActiveEffects::default();
                    if renew {
                        owner
                            .apply(TAUNT_HIT_PENALTY, side.opponent(), side)
                            .unwrap();
                    }
                    let old = owner.on(side).next().map(|e| (e.id, e.application_order));
                    let mut positions = DuelPositions::starting();
                    let mut rng = ChaCha8Rng::seed_from_u64(seed);
                    let mut preview = rng.clone();
                    let expected_roll: i32 = preview.random_range(0..100);
                    let recipient = if expected_roll < 8 {
                        side.opponent()
                    } else {
                        side
                    };
                    let first = resolve(
                        &mut actor,
                        &mut target,
                        CombatAction::Batjocura,
                        &mut owner,
                        side,
                        &mut positions,
                        &mut rng,
                    )
                    .unwrap();
                    assert_eq!(outcome(first.combat[0]).1, recipient);
                    outcomes[usize::from(recipient == side)] += 1;
                    let effect = owner
                        .on(recipient)
                        .find(|e| e.definition.id == TAUNT_HIT_PENALTY_ID)
                        .unwrap()
                        .clone();
                    assert_eq!(
                        effect.remaining,
                        Duration::Actions(1),
                        "NEW or renewed backfire survives CURRENT boundary"
                    );
                    if renew && recipient == side {
                        assert_eq!(Some((effect.id, effect.application_order)), old);
                        assert_eq!(effect.source, side);
                    }
                    let (own, foe) = if recipient == side {
                        (&mut actor, &mut target)
                    } else {
                        (&mut target, &mut actor)
                    };
                    let mut preview = rng.clone();
                    let reroll: i32 = preview.random_range(0..100);
                    let refreshed =
                        next == CombatAction::Batjocura && reroll >= taunt_percent(&own.attributes);
                    let second = resolve(
                        own,
                        foe,
                        next,
                        &mut owner,
                        recipient,
                        &mut positions,
                        &mut rng,
                    )
                    .unwrap();
                    let remaining = owner
                        .on(recipient)
                        .find(|e| e.definition.id == TAUNT_HIT_PENALTY_ID);
                    if refreshed {
                        let updated = remaining.unwrap();
                        assert_eq!(
                            (updated.id, updated.application_order, updated.remaining),
                            (effect.id, effect.application_order, Duration::Actions(1))
                        );
                        assert_eq!(updated.source, recipient);
                    } else {
                        assert!(
                            remaining.is_none(),
                            "{seed}/{side:?}/{renew}/{next:?}: must expire on next COMPLETED owner action"
                        );
                        assert_eq!(second.lifecycle.iter().filter(|e|matches!(e,LifecycleEvent::Removed{effect:e,reason:RemovalReason::Expired}if e.id==effect.id)).count(),1);
                    }
                }
            }
        }
    }
    assert!(outcomes.into_iter().all(|n| n > 0));
    eprintln!("TAUNT_EXPIRY seeds=0..=31 both_sides new+renew ALL_ACTIONS outcomes={outcomes:?}");
}

#[test]
fn taunt_other_actions_and_rejected_own_shove_or_restrictions_do_not_expire_penalty() {
    for seed in 0..32 {
        for side in [CombatSide::Player, CombatSide::Enemy] {
            for action in [
                CombatAction::Imbrancire,
                CombatAction::StepBack,
                CombatAction::QuickStrike,
            ] {
                let (mut actor, mut target) = (fighter(1), fighter(1));
                let mut owner = ActiveEffects::default();
                owner
                    .apply(TAUNT_HIT_PENALTY, side.opponent(), side)
                    .unwrap();
                if action == CombatAction::Imbrancire {
                    actor.stamina = 7;
                } else {
                    owner
                        .apply(
                            EffectDefinition {
                                id: EffectId("taunt-retained-lock"),
                                restrictions: if action == CombatAction::StepBack {
                                    &[ActionRestriction::Movement]
                                } else {
                                    &[ActionRestriction::Strikes]
                                },
                                ..GUARD
                            },
                            side.opponent(),
                            side,
                        )
                        .unwrap();
                }
                let mut positions = DuelPositions::starting();
                let before = (actor, target, positions, owner.checkpoint());
                let mut rng = ChaCha8Rng::seed_from_u64(seed);
                let old_rng = rng.clone();
                assert!(
                    resolve(
                        &mut actor,
                        &mut target,
                        action,
                        &mut owner,
                        side,
                        &mut positions,
                        &mut rng
                    )
                    .is_err()
                );
                assert_eq!((actor, target, positions, owner.checkpoint()), before);
                assert_eq!(rng, old_rng);
                let affected = owner.on(side).cloned().collect::<Vec<_>>();
                resolve(
                    &mut target,
                    &mut actor,
                    CombatAction::Rest,
                    &mut owner,
                    side.opponent(),
                    &mut positions,
                    &mut rng,
                )
                .unwrap();
                assert_eq!(
                    owner.on(side).cloned().collect::<Vec<_>>(),
                    affected,
                    "opponent completed action cannot tick affected owner"
                );
            }
        }
    }
}

#[test]
fn taunt_hit_modifier_is_flat_owner_projection_and_descriptor_matches() {
    let mut owner = ActiveEffects::default();
    for base in [40, 70, 95] {
        assert_eq!(owner.modified_hit_percent(CombatSide::Player, base), base);
    }
    owner
        .apply(TAUNT_HIT_PENALTY, CombatSide::Enemy, CombatSide::Player)
        .unwrap();
    for (base, expected) in [(40, 20), (70, 50), (95, 75)] {
        assert_eq!(
            owner.modified_hit_percent(CombatSide::Player, base),
            expected
        );
    }
    let attrs = fighter(1).attributes;
    let ctx = DescriptorContext {
        turn: CombatTurn {
            side: CombatSide::Player,
            over: false,
        },
        separation: 140.,
        player_wall_pinned: false,
        player_stamina: 50,
        player_mana: crate::spells::Mana::default(),
        player_known: crate::spells::KnownSpells::default(),
        player_attributes: attrs,
        enemy_attributes: attrs,
        presentation_busy: false,
        effects: Some(&owner),
    };
    let ds = generate_action_descriptors(&ctx);
    assert_eq!(
        ds.iter()
            .find(|d| d.intent == CombatAction::NormalStrike)
            .unwrap()
            .hit_chance,
        Some(50)
    );
    assert_eq!(
        ds.iter()
            .find(|d| d.intent == CombatAction::Batjocura)
            .unwrap()
            .hit_chance,
        Some(8),
        "hit penalty must not modify charisma chance"
    );
    for seed in 0..32 {
        let (mut actor, mut target) = (fighter(1), fighter(1));
        let mut owner = owner.clone();
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let mut preview = rng.clone();
        let hit = preview.random_range(0..100) < 50;
        let result = resolve(
            &mut actor,
            &mut target,
            CombatAction::NormalStrike,
            &mut owner,
            CombatSide::Player,
            &mut DuelPositions::starting(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(!matches!(result.combat[0], CombatEvent::Missed), hit);
        assert!(!owner.contains(CombatSide::Player, TAUNT_HIT_PENALTY_ID));
    }
}

#[test]
fn taunt_rejections_are_complete_pure_noops_and_both_immunities_disable_descriptor() {
    for case in 0..10 {
        let (mut actor, mut target) = (fighter(20), fighter(1));
        let mut owner = ActiveEffects::default();
        let side = CombatSide::Player;
        match case {
            0..=4 => actor.stamina = case,
            5 => actor.hp = 0,
            6 => target.hp = 0,
            7 => {
                owner
                    .apply(
                        EffectDefinition {
                            id: EffectId("no-taunts"),
                            restrictions: &[ActionRestriction::Taunts],
                            ..GUARD
                        },
                        side,
                        side,
                    )
                    .unwrap();
            }
            8 | 9 => {
                owner
                    .apply(
                        EffectDefinition {
                            id: EffectId("taunt-immunity"),
                            grants_immunity: &[TAUNT_HIT_PENALTY_ID],
                            ..GUARD
                        },
                        side,
                        if case == 8 { side.opponent() } else { side },
                    )
                    .unwrap();
            }
            _ => unreachable!(),
        }
        let mut positions = DuelPositions::starting();
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let before = (actor, target, owner.checkpoint(), positions, rng.clone());
        let error = resolve(
            &mut actor,
            &mut target,
            CombatAction::Batjocura,
            &mut owner,
            side,
            &mut positions,
            &mut rng,
        )
        .unwrap_err();
        assert_eq!(
            (actor, target, owner.checkpoint(), positions),
            (before.0, before.1, before.2, before.3)
        );
        assert_eq!(rng.get_word_pos(), before.4.get_word_pos());
        assert_eq!(
            rng.random_range(0..100),
            before.4.clone().random_range(0..100)
        );
        match case {
            0..=4 => assert_eq!(
                error,
                ActionError::TauntUnavailable(TauntRejection::OutOfStamina)
            ),
            5 | 6 => assert_eq!(
                error,
                ActionError::TauntUnavailable(TauntRejection::NotLiveDuel)
            ),
            7 => assert_eq!(
                error,
                ActionError::Effect(EffectError::ActionRestricted(ActionRestriction::Taunts))
            ),
            _ => {}
        }
        if case >= 8 {
            assert!(matches!(
                error,
                ActionError::Effect(EffectError::Immune { .. })
            ));
            let reason = crate::combat::actions::action_disabled_reason(
                &CombatTurn { side, over: false },
                360.,
                false,
                50,
                false,
                CombatAction::Batjocura,
                Some(&owner),
            );
            assert!(
                reason.is_some(),
                "either potential recipient immunity disables availability"
            );
        }
    }
    // Construct a legitimate near-exhausted owner, then exhaust its ID space.
    let mut owner = ActiveEffects::restore(
        &EffectCheckpoint {
            sequence: u64::MAX - 1,
            instances: vec![],
        },
        &[],
    )
    .unwrap();
    owner
        .apply(GUARD, CombatSide::Player, CombatSide::Player)
        .unwrap();
    let before = owner.checkpoint();
    let mut rng = ChaCha8Rng::seed_from_u64(9);
    let original = rng.clone();
    assert_eq!(
        resolve(
            &mut fighter(20),
            &mut fighter(1),
            CombatAction::Batjocura,
            &mut owner,
            CombatSide::Player,
            &mut DuelPositions::starting(),
            &mut rng
        ),
        Err(ActionError::Effect(EffectError::OrderExhausted))
    );
    assert_eq!(owner.checkpoint(), before);
    assert_eq!(rng.get_word_pos(), original.get_word_pos());
}
