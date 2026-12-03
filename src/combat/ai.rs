//! Enemy action selection: a pure decision policy over [`FighterState`]
//! snapshots, driven by the same seeded RNG as the resolver so a whole duel
//! stays deterministic for a fixed seed.
//!
//! The policy is a short priority ladder (see [`choose_action`]) followed by
//! a weighted random pick tuned by the per-archetype [`AiProfile`].

use bevy::prelude::*;
use rand::{Rng, RngExt as _};

use crate::character::stats;

use super::engine::{
    CombatAction, FighterState, HEAVY_DAMAGE_MULTIPLIER, HEAVY_STRIKE_COST, NORMAL_STRIKE_COST,
    QUICK_STRIKE_COST, roll, shove_rejection,
};
use super::position::{MIN_SEPARATION, in_melee_reach, step_distance};

/// Per-archetype tuning knob for the enemy decision policy, attached as a
/// component to enemy fighters. The folklore roster issue tunes it per
/// opponent; until then every enemy uses the [`Default`] of 0.5.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct AiProfile {
    /// How eagerly this enemy attacks, in `0.0..=1.0`: raises the
    /// HeavyStrike weight and lowers the Block weight in the weighted pick.
    pub aggression: f32,
}

impl Default for AiProfile {
    fn default() -> Self {
        Self { aggression: 0.5 }
    }
}

/// Narrow social build path; unrelated weights and priority ladder unchanged.
pub const TAUNT_AI_MIN_CARISMA: u32 = 10;

/// Percent chance to Rest (vs Block) in the exhausted-and-hurt branch.
const EXHAUSTED_REST_PERCENT: i32 = 70;
/// Low relative to Normal9, NOT unable to afford Quick7: only stamina8.
const SHOVE_LOW_STAMINA_THRESHOLD: i32 = NORMAL_STRIKE_COST;
/// Baseline weight of the quick strike in the weighted pick; it is always
/// affordable once the forced-Rest branch has passed.
const QUICK_STRIKE_WEIGHT: f32 = 1.0;
/// Weight of the normal strike in the weighted pick while affordable — just
/// under the quick strike's baseline, so the honest default stays a strong
/// but not dominant habit.
const NORMAL_STRIKE_WEIGHT: f32 = 0.9;
/// Scale applied to `1.0 - aggression` for the Block weight.
const BLOCK_WEIGHT_SCALE: f32 = 0.6;

/// Chooses the enemy's action for this turn. Pure and deterministic for a
/// fixed RNG state and inputs.
///
/// Priority ladder, first match wins:
/// 1. Cannot afford any strike (stamina < quick cost): Rest.
/// 2. Cornered, legal shove at stamina8 and outside existing kill range:
///    Imbrancire, without drawing RNG. Restrictions use the caller's Rest fallback.
/// 3. Low stamina (< heavy cost) and hurt (hp < 30% of max): disengage —
///    StepBack when its own agility-scaled step and the remaining retreat
///    space carry it out of the foe's melee reach (#160); Rest in safety
///    when already out of that reach; otherwise (cornered, or too little
///    room for the retreat to matter) 70% Rest, 30% Block in place.
/// 3. Out of the foe: close the gap with its own agility-scaled step, or a
///    leap when one step still leaves the foe out of reach.
/// 4. Foe in kill range (hp within one heavy strike's damage): the
///    strongest affordable strike (Heavy > Normal > Quick).
/// 5. Weighted pick — HeavyStrike weight `aggression` (0 if unaffordable),
///    NormalStrike weight 0.9 (0 if unaffordable), QuickStrike weight 1.0,
///    Block weight `0.6 * (1.0 - aggression)`, Rest weight the
///    missing-stamina fraction (0 at full stamina, so a rested fighter
///    never Rests).
pub fn choose_action(
    me: &FighterState,
    foe: &FighterState,
    profile: &AiProfile,
    rng: &mut impl Rng,
) -> CombatAction {
    choose_action_at_separation(me, foe, profile, MIN_SEPARATION, 0.0, rng)
}

/// Chooses an action while accounting for the duel's current spacing:
/// `separation` is the derived world-unit gap between the two fighters and
/// `retreat_space` how much ground this fighter can still legally open by
/// retreating (`DuelPositions::retreat_space` for its own side, #160 — 0.0
/// models a cornered fighter, which is also what [`choose_action`]'s
/// spacing-free close-range form assumes).
pub fn choose_action_at_separation(
    me: &FighterState,
    foe: &FighterState,
    profile: &AiProfile,
    separation: f32,
    retreat_space: f32,
    rng: &mut impl Rng,
) -> CombatAction {
    // Trained casters prefer the first affordable known spell, before the old
    // stamina/social/movement ladder. Selection itself draws no RNG. Semantic
    // restrictions are handled by the caller's single-Rest fallback.
    if let Some(spell) = me.known_spells.ids().find(|spell| {
        crate::spells::validate_cast(
            *spell,
            me.cast_context(me.attributes.magie, me.hp > 0 && foe.hp > 0, false),
        )
        .is_ok()
    }) {
        return CombatAction::Cast(spell);
    }
    // Deterministic, resource-only affordability: no reach or weighted reroll.
    if me.attributes.carisma >= TAUNT_AI_MIN_CARISMA
        && me.stamina >= CombatAction::Batjocura.stamina_cost()
        && [
            CombatAction::QuickStrike,
            CombatAction::NormalStrike,
            CombatAction::HeavyStrike,
        ]
        .into_iter()
        .all(|action| me.stamina < action.stamina_cost())
    {
        return CombatAction::Batjocura;
    }
    // 1. Cannot pay for any strike: recover.
    if me.stamina < QUICK_STRIKE_COST {
        return CombatAction::Rest;
    }
    // Cornered low stamina is not “cannot afford Quick”: at8 Quick7 is
    // affordable. Preserve the old kill ladder and all weights elsewhere.
    if me.stamina < SHOVE_LOW_STAMINA_THRESHOLD
        && retreat_space <= 0.0
        && shove_rejection(separation, me.stamina).is_none()
        && foe.hp > HEAVY_DAMAGE_MULTIPLIER * stats::base_damage(&me.attributes)
    {
        return CombatAction::Imbrancire;
    }
    // 2. Running dry while badly hurt: reason over the foe's reach and the
    //    room left behind (#160). Inside the foe's reach with enough of its
    //    own step and retreat space to actually escape, disengage; already
    //    safely out of reach, recover instead of walking back in; cornered
    //    (or with too little room for retreating to change anything),
    //    mostly recover, sometimes turtle.
    if me.stamina < HEAVY_STRIKE_COST && 10 * me.hp < 3 * stats::max_hp(&me.attributes) {
        if !in_melee_reach(separation) {
            return CombatAction::Rest;
        }
        let achievable_retreat = step_distance(me.attributes.agilitate).min(retreat_space);
        if !in_melee_reach(separation + achievable_retreat) {
            return CombatAction::StepBack;
        }
        return if roll(rng, EXHAUSTED_REST_PERCENT) {
            CombatAction::Rest
        } else {
            CombatAction::Block
        };
    }
    // 3. Out of reach: close the gap instead of wasting a melee strike —
    //    reasoned over *this fighter's own* world-unit reach (#160:
    //    `agilitate` scales how far its own step covers), leaping only when
    //    a single one of its own steps would still leave the foe out of
    //    reach, otherwise the measured step suffices.
    if !in_melee_reach(separation) {
        let my_step = step_distance(me.attributes.agilitate);
        return if !in_melee_reach(separation - my_step) {
            CombatAction::LeapForward
        } else {
            CombatAction::StepForward
        };
    }
    // 4. Foe in kill range: go for the strongest strike we can pay for.
    if foe.hp <= HEAVY_DAMAGE_MULTIPLIER * stats::base_damage(&me.attributes) {
        return if me.stamina >= HEAVY_STRIKE_COST {
            CombatAction::HeavyStrike
        } else if me.stamina >= NORMAL_STRIKE_COST {
            CombatAction::NormalStrike
        } else {
            CombatAction::QuickStrike
        };
    }
    // 5. Weighted pick, tuned by aggression and fatigue.
    let aggression = profile.aggression.clamp(0.0, 1.0);
    let heavy_weight = if me.stamina >= HEAVY_STRIKE_COST {
        aggression
    } else {
        0.0
    };
    let normal_weight = if me.stamina >= NORMAL_STRIKE_COST {
        NORMAL_STRIKE_WEIGHT
    } else {
        0.0
    };
    let missing_stamina_fraction = (me.max_stamina() - me.stamina) as f32 / me.max_stamina() as f32;
    let weighted = [
        (CombatAction::HeavyStrike, heavy_weight),
        (CombatAction::NormalStrike, normal_weight),
        (CombatAction::QuickStrike, QUICK_STRIKE_WEIGHT),
        (CombatAction::Block, BLOCK_WEIGHT_SCALE * (1.0 - aggression)),
        (CombatAction::Rest, missing_stamina_fraction),
    ];
    let total: f32 = weighted.iter().map(|(_, weight)| weight).sum();
    let mut remaining = rng.random_range(0.0..total);
    for (action, weight) in weighted {
        // A zero-weight action can never match: `remaining` stays >= 0 past
        // every failed comparison, so `remaining < 0.0` is unreachable here.
        if remaining < weight {
            return action;
        }
        remaining -= weight;
    }
    // Float-rounding fallback; the quick strike is always affordable here.
    CombatAction::QuickStrike
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::Attributes;
    use crate::combat::effects::ActiveEffects;
    use crate::combat::engine::{CombatEvent, DuelContext, resolve_action_positioned};
    use crate::combat::position::{CombatSide, DuelPositions};
    use rand::SeedableRng;

    #[test]
    fn high_charisma_fighter_chooses_taunt_only_in_narrow_affordable_state() {
        for seed in 0..32 {
            for separation in [140., 250., 360.] {
                for stamina in 0..=11 {
                    for charisma in [1, 9, 10, 20] {
                        let mut me = FighterState::new(Attributes {
                            carisma: charisma,
                            ..Attributes::default()
                        });
                        me.stamina = stamina;
                        let foe = FighterState::new(Attributes::default());
                        let mut rng = ChaCha8Rng::seed_from_u64(seed);
                        let before = rng.clone();
                        let choice = choose_action_at_separation(
                            &me,
                            &foe,
                            &AiProfile::default(),
                            separation,
                            220.,
                            &mut rng,
                        );
                        let eligible = charisma >= 10 && (5..7).contains(&stamina);
                        assert_eq!(
                            choice == CombatAction::Batjocura,
                            eligible,
                            "{seed}/{separation}/{stamina}/{charisma}"
                        );
                        if eligible {
                            assert_eq!(
                                rng.get_word_pos(),
                                before.get_word_pos(),
                                "deterministic selection adds no RNG"
                            );
                        }
                        if stamina < 7 && !eligible {
                            assert_eq!(choice, CombatAction::Rest);
                        }
                    }
                }
            }
        }
    }
    use rand_chacha::ChaCha8Rng;

    fn attrs(putere: u32, agilitate: u32, vitalitate: u32, noroc: u32) -> Attributes {
        Attributes {
            putere,
            agilitate,
            vitalitate,
            noroc,
            ..Attributes::default()
        }
    }

    /// Standard test fighter: putere 4 (base damage 6), vitalitate 5
    /// (100 hp, 55 stamina).
    fn fighter() -> FighterState {
        FighterState::new(attrs(4, 2, 5, 1))
    }

    fn rng(seed: u64) -> ChaCha8Rng {
        ChaCha8Rng::seed_from_u64(seed)
    }

    fn profile(aggression: f32) -> AiProfile {
        AiProfile { aggression }
    }

    #[test]
    fn cornered_fighter_chooses_shove_only_in_approved_low_stamina_region() {
        for hp in [29, 100] {
            for seed in [0, 17, 169] {
                let mut me = fighter();
                me.hp = hp;
                me.stamina = 8;
                let mut random = rng(seed);
                let before = random.clone();
                assert_eq!(
                    choose_action_at_separation(
                        &me,
                        &fighter(),
                        &profile(1.0),
                        MIN_SEPARATION,
                        0.0,
                        &mut random
                    ),
                    CombatAction::Imbrancire
                );
                assert_eq!(random, before, "the shove branch must draw nothing");
            }
        }
        for (stamina, separation, retreat, foe_hp) in [
            (6, 140.0, 0.0, 100),
            (7, 140.0, 0.0, 100),
            (9, 140.0, 0.0, 100),
            (55, 140.0, 0.0, 100),
            (8, 140.001, 0.0, 100),
            (8, 140.0, 0.01, 100),
            (8, 140.0, 0.0, 12),
        ] {
            let mut me = fighter();
            me.stamina = stamina;
            let mut foe = fighter();
            foe.hp = foe_hp;
            let selected = choose_action_at_separation(
                &me,
                &foe,
                &profile(0.5),
                separation,
                retreat,
                &mut rng(169),
            );
            assert_ne!(
                selected,
                CombatAction::Imbrancire,
                "{stamina}/{separation}/{retreat}/{foe_hp}"
            );
            if stamina < QUICK_STRIKE_COST {
                assert_eq!(selected, CombatAction::Rest);
            }
            if foe_hp == 12 {
                assert_eq!(
                    selected,
                    CombatAction::QuickStrike,
                    "old kill ladder unchanged"
                );
            }
        }
    }

    #[test]
    fn cornered_fighter_chooses_shove_only_for_actual_physical_corner() {
        let mut me = fighter();
        me.stamina = 8;
        for positions in [
            DuelPositions::starting(),
            DuelPositions {
                player_x: -150.0,
                enemy_x: -10.0,
            },
            DuelPositions {
                player_x: 190.0,
                enemy_x: 330.0,
            },
            DuelPositions {
                player_x: -30.0,
                enemy_x: 330.0,
            },
        ] {
            for side in [CombatSide::Player, CombatSide::Enemy] {
                let selected = choose_action_at_separation(
                    &me,
                    &fighter(),
                    &profile(0.5),
                    positions.separation(),
                    positions.retreat_space(side),
                    &mut rng(169),
                );
                assert_eq!(
                    selected == CombatAction::Imbrancire,
                    positions.is_wall_pinned(side) && positions.in_melee_reach(),
                    "actual geometry {positions:?}/{side:?}"
                );
            }
        }
    }

    #[test]
    fn ai_profile_defaults_to_balanced_aggression() {
        assert_eq!(AiProfile::default(), AiProfile { aggression: 0.5 });
    }

    #[test]
    fn rests_when_it_cannot_afford_any_strike() {
        for stamina in 0..QUICK_STRIKE_COST {
            for seed in 0..20 {
                let mut me = fighter();
                me.stamina = stamina;
                let action = choose_action(&me, &fighter(), &profile(1.0), &mut rng(seed));
                assert_eq!(
                    action,
                    CombatAction::Rest,
                    "stamina {stamina}, seed {seed}: below quick cost the only move is Rest"
                );
            }
        }
    }

    #[test]
    fn exhausted_and_hurt_mostly_rests_and_sometimes_blocks() {
        // Stamina below the heavy cost, hp 29 of 100 (< 30% of max).
        let mut me = fighter();
        me.stamina = 10;
        me.hp = 29;
        let foe = fighter();
        let mut rng = rng(7);
        let mut rests = 0;
        let mut blocks = 0;
        for _ in 0..1_000 {
            match choose_action(&me, &foe, &profile(0.5), &mut rng) {
                CombatAction::Rest => rests += 1,
                CombatAction::Block => blocks += 1,
                other => panic!("exhausted-and-hurt branch only rests or blocks, got {other:?}"),
            }
        }
        assert!(blocks > 0, "the 30% Block arm must occur over 1000 samples");
        assert!(
            rests > blocks,
            "Rest (70%) must dominate Block (30%): {rests} rests vs {blocks} blocks"
        );
    }

    #[test]
    fn kill_range_prefers_the_strongest_affordable_strike() {
        // base_damage(putere 4) = 6, so a foe at 12 hp is in kill range.
        let mut foe = fighter();
        foe.hp = HEAVY_DAMAGE_MULTIPLIER * stats::base_damage(&fighter().attributes);
        for seed in 0..20 {
            let action = choose_action(&fighter(), &foe, &profile(0.0), &mut rng(seed));
            assert_eq!(
                action,
                CombatAction::HeavyStrike,
                "seed {seed}: with full stamina the heavy strike finishes the foe"
            );

            let mut tired = fighter();
            tired.stamina = HEAVY_STRIKE_COST - 1;
            let action = choose_action(&tired, &foe, &profile(1.0), &mut rng(seed));
            assert_eq!(
                action,
                CombatAction::NormalStrike,
                "seed {seed}: without the heavy's stamina the normal strike still finishes"
            );

            let mut spent = fighter();
            spent.stamina = NORMAL_STRIKE_COST - 1;
            let action = choose_action(&spent, &foe, &profile(1.0), &mut rng(seed));
            assert_eq!(
                action,
                CombatAction::QuickStrike,
                "seed {seed}: below the normal's cost the quick strike still finishes"
            );
        }
    }

    /// #130: middle tier is a real policy choice even with the power tier
    /// affordable, not merely the kill-range affordability fallback.
    #[test]
    fn normal_is_chosen_with_heavy_affordable_outside_kill_range() {
        let me = fighter();
        let foe = fighter();
        assert!(me.stamina >= HEAVY_STRIKE_COST);
        assert!(foe.hp > HEAVY_DAMAGE_MULTIPLIER * stats::base_damage(&me.attributes));
        let mut counts = [0; 3];
        for seed in 0..256 {
            match choose_action_at_separation(
                &me,
                &foe,
                &profile(0.5),
                DuelPositions::starting().separation(),
                DuelPositions::starting().retreat_space(CombatSide::Enemy),
                &mut rng(seed),
            ) {
                CombatAction::QuickStrike => counts[0] += 1,
                CombatAction::NormalStrike => counts[1] += 1,
                CombatAction::HeavyStrike => counts[2] += 1,
                _ => {}
            }
        }
        println!("STRIKE_AI seeds=0..256 quick_normal_heavy={counts:?}");
        assert!(
            counts.into_iter().all(|count| count > 0),
            "all tiers must occur: {counts:?}"
        );
    }

    #[test]
    fn out_of_reach_enemy_advances_before_attacking() {
        // One of `fighter()`'s own steps out of reach: a measured step
        // suffices. Two of its own steps out: only a leap closes it — the
        // old NEAR/FAR movement policy, now expressed over the derived
        // world-unit separation and the mover's own agility-scaled step
        // (#160).
        let my_step = step_distance(fighter().attributes.agilitate);
        let one_step_out = MIN_SEPARATION + my_step;
        let two_steps_out = MIN_SEPARATION + 2.0 * my_step;
        for seed in 0..20 {
            let action = choose_action_at_separation(
                &fighter(),
                &fighter(),
                &profile(1.0),
                one_step_out,
                0.0,
                &mut rng(seed),
            );
            assert_eq!(action, CombatAction::StepForward, "seed {seed}: near gap");

            let action = choose_action_at_separation(
                &fighter(),
                &fighter(),
                &profile(1.0),
                two_steps_out,
                0.0,
                &mut rng(seed),
            );
            assert_eq!(action, CombatAction::LeapForward, "seed {seed}: far gap");
        }
    }

    /// #160's acceptance criterion: the AI reasons about *its own*
    /// world-unit reach, not a fixed step. At the same separation, a more
    /// agile fighter's single step already closes the gap while a less
    /// agile fighter's does not and must leap instead.
    #[test]
    fn a_more_agile_fighter_closes_a_larger_gap_with_a_single_step() {
        let agile = FighterState::new(attrs(4, 6, 5, 1));
        let sluggish = FighterState::new(attrs(4, 0, 5, 1));
        let gap = MIN_SEPARATION + step_distance(6);
        for seed in 0..20 {
            assert_eq!(
                choose_action_at_separation(
                    &agile,
                    &fighter(),
                    &profile(1.0),
                    gap,
                    0.0,
                    &mut rng(seed)
                ),
                CombatAction::StepForward,
                "seed {seed}: the agile fighter's own step closes this gap"
            );
            assert_eq!(
                choose_action_at_separation(
                    &sluggish,
                    &fighter(),
                    &profile(1.0),
                    gap,
                    0.0,
                    &mut rng(seed)
                ),
                CombatAction::LeapForward,
                "seed {seed}: the sluggish fighter's own step falls short, needing a leap"
            );
        }
    }

    /// #160: the AI reasons about the foe's reach and its own remaining
    /// retreat space. Hurt and exhausted inside the foe's reach, it
    /// disengages when its own step and the room behind actually clear that
    /// reach; with too little room to escape (cornered), it turtles in
    /// place instead of wasting the turn on a retreat that leaves it
    /// hittable; already out of reach, it recovers rather than advancing
    /// back into danger.
    #[test]
    fn a_hurt_exhausted_fighter_disengages_only_when_retreat_space_clears_the_foes_reach() {
        // fighter(): agilitate 2, so its own step covers 120 world units;
        // max hp 100, heavy cost above 10.
        let mut me = fighter();
        me.stamina = 10;
        me.hp = 29;
        let foe = fighter();
        let my_step = step_distance(me.attributes.agilitate);
        for seed in 0..20 {
            assert_eq!(
                choose_action_at_separation(
                    &me,
                    &foe,
                    &profile(0.5),
                    MIN_SEPARATION,
                    my_step,
                    &mut rng(seed)
                ),
                CombatAction::StepBack,
                "seed {seed}: room for a full step clears the foe's reach — disengage"
            );
            let cornered = choose_action_at_separation(
                &me,
                &foe,
                &profile(0.5),
                MIN_SEPARATION,
                // Pinned: no room at all, so no retreat clears the foe's
                // reach. (With MELEE_REACH equal to MIN_SEPARATION any
                // positive room escapes today; the escape check still
                // guards a future reach wider than the minimum gap.)
                0.0,
                &mut rng(seed),
            );
            assert!(
                matches!(cornered, CombatAction::Rest | CombatAction::Block),
                "seed {seed}: cornered, it turtles in place, got {cornered:?}"
            );
            assert_eq!(
                choose_action_at_separation(
                    &me,
                    &foe,
                    &profile(0.5),
                    MIN_SEPARATION + my_step,
                    my_step,
                    &mut rng(seed)
                ),
                CombatAction::Rest,
                "seed {seed}: already out of the foe's reach, it recovers in safety"
            );
        }
    }

    #[test]
    fn never_strikes_unaffordably_nor_rests_at_full_over_1000_seeded_samples() {
        let mut rng = rng(42);
        for sample in 0..1_000 {
            let mut me = fighter();
            me.stamina = rng.random_range(0..=me.max_stamina());
            me.hp = rng.random_range(1..=me.hp);
            let mut foe = fighter();
            foe.hp = rng.random_range(1..=foe.hp);
            let aggression = rng.random_range(0..=10) as f32 / 10.0;
            let action = choose_action(&me, &foe, &profile(aggression), &mut rng);
            match action {
                CombatAction::QuickStrike => assert!(
                    me.stamina >= QUICK_STRIKE_COST,
                    "sample {sample}: quick strike with stamina {}",
                    me.stamina
                ),
                CombatAction::NormalStrike => assert!(
                    me.stamina >= NORMAL_STRIKE_COST,
                    "sample {sample}: normal strike with stamina {}",
                    me.stamina
                ),
                CombatAction::HeavyStrike => assert!(
                    me.stamina >= HEAVY_STRIKE_COST,
                    "sample {sample}: heavy strike with stamina {}",
                    me.stamina
                ),
                CombatAction::Rest => assert!(
                    me.stamina < me.max_stamina(),
                    "sample {sample}: rested at full stamina"
                ),
                CombatAction::Imbrancire => assert!(
                    super::super::engine::shove_rejection(MIN_SEPARATION, me.stamina).is_none()
                ),
                CombatAction::Batjocura => {
                    panic!("sample {sample}: baseline-charisma legacy policy chose taunt")
                }
                CombatAction::Cast(_) => {
                    panic!("sample {sample}: untrained legacy policy chose spell")
                }
                CombatAction::Block => {}
                CombatAction::StepForward | CombatAction::StepBack | CombatAction::LeapForward => {
                    panic!("sample {sample}: close-range policy chose movement")
                }
            }
        }
    }

    #[test]
    fn higher_aggression_means_more_heavies_and_fewer_blocks() {
        // Full pools and a healthy foe, so every choice takes the weighted
        // branch. Same seed for both aggression levels.
        let count = |aggression: f32| {
            let mut rng = rng(99);
            let (mut heavies, mut blocks) = (0, 0);
            for _ in 0..1_000 {
                match choose_action(&fighter(), &fighter(), &profile(aggression), &mut rng) {
                    CombatAction::HeavyStrike => heavies += 1,
                    CombatAction::Block => blocks += 1,
                    _ => {}
                }
            }
            (heavies, blocks)
        };
        let (heavies_max, blocks_max) = count(1.0);
        let (heavies_min, blocks_min) = count(0.0);
        assert!(
            heavies_max > heavies_min,
            "aggression 1.0 must out-heavy 0.0: {heavies_max} vs {heavies_min}"
        );
        assert!(
            blocks_min > blocks_max,
            "aggression 0.0 must out-block 1.0: {blocks_min} vs {blocks_max}"
        );
        assert_eq!(heavies_min, 0, "aggression 0.0 zeroes the heavy weight");
        assert_eq!(blocks_max, 0, "aggression 1.0 zeroes the block weight");
    }

    #[test]
    fn choice_is_deterministic_for_a_fixed_seed_and_inputs() {
        let run = || {
            let mut rng = rng(1234);
            (0..100)
                .map(|_| choose_action(&fighter(), &fighter(), &profile(0.5), &mut rng))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run(), "same seed and inputs, same choices");
    }

    /// The sanity playtest for the acceptance criteria: with both sides
    /// driven by the policy, duels against the placeholder Strigoi are
    /// winnable and losable across seeds.
    #[test]
    fn duels_against_the_strigoi_are_winnable_and_losable() {
        // The arena's standard player build vs the Strigoi (2/2/2/1).
        let player = FighterState::new(attrs(4, 2, 4, 3));
        let strigoi = FighterState::new(attrs(2, 2, 2, 1));
        let (mut wins, mut losses) = (0, 0);
        for seed in 0..500 {
            let mut rng = rng(seed);
            let mut effects = ActiveEffects::default();
            let mut positions = DuelPositions::starting();
            let (mut a, mut b) = (player, strigoi);
            for round in 0..500 {
                let word_before = rng.get_word_pos();
                let action = choose_action_at_separation(
                    &a,
                    &b,
                    &AiProfile::default(),
                    positions.separation(),
                    positions.retreat_space(CombatSide::Player),
                    &mut rng,
                );
                if seed == 2 {
                    println!(
                        "GEOMETRY_SPACING_TRACE seed={seed} round={round} side=Player actual_gap={} actual_retreat={} positions={positions:?} actor={a:?} target={b:?} action={action:?} rng_before={word_before} rng_after_selection={}",
                        positions.separation(),
                        positions.retreat_space(CombatSide::Player),
                        rng.get_word_pos()
                    );
                }
                let resolution = resolve_action_positioned(
                    &mut a,
                    &mut b,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    CombatSide::Player,
                    &mut rng,
                )
                .unwrap();
                if seed == 2 {
                    println!(
                        "GEOMETRY_SPACING_RESOLVED side=Player round={round} resolution={resolution:?} positions={positions:?} player={a:?} enemy={b:?} owner={:?} rng_word={} next_roll={}",
                        effects.checkpoint(),
                        rng.get_word_pos(),
                        rng.clone().random_range(0..100)
                    );
                }
                if resolution.combat.contains(&CombatEvent::Defeated) {
                    break;
                }
                let word_before = rng.get_word_pos();
                let action = choose_action_at_separation(
                    &b,
                    &a,
                    &AiProfile::default(),
                    positions.separation(),
                    positions.retreat_space(CombatSide::Enemy),
                    &mut rng,
                );
                if seed == 2 {
                    println!(
                        "GEOMETRY_SPACING_TRACE seed={seed} round={round} side=Enemy actual_gap={} actual_retreat={} positions={positions:?} actor={b:?} target={a:?} action={action:?} rng_before={word_before} rng_after_selection={}",
                        positions.separation(),
                        positions.retreat_space(CombatSide::Enemy),
                        rng.get_word_pos()
                    );
                }
                let resolution = resolve_action_positioned(
                    &mut b,
                    &mut a,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    CombatSide::Enemy,
                    &mut rng,
                )
                .unwrap();
                if seed == 2 {
                    println!(
                        "GEOMETRY_SPACING_RESOLVED side=Enemy round={round} resolution={resolution:?} positions={positions:?} player={a:?} enemy={b:?} owner={:?} rng_word={} next_roll={}",
                        effects.checkpoint(),
                        rng.get_word_pos(),
                        rng.clone().random_range(0..100)
                    );
                }
                if resolution.combat.contains(&CombatEvent::Defeated) {
                    break;
                }
            }
            match (b.hp, a.hp) {
                (0, _) => wins += 1,
                (_, 0) => losses += 1,
                _ => panic!("seed {seed}: duel did not finish in 500 rounds"),
            }
        }
        println!("GEOMETRY_DUEL_SUMMARY seeds=0..500 round_bound=500 wins={wins} losses={losses}");
        assert!(wins > 0, "the fight must remain winnable");
        assert!(losses > 0, "the fight must remain losable");
    }
}
