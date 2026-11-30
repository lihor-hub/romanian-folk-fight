//! Pure turn-based combat resolution: no Bevy ECS types beyond the plain
//! [`Attributes`] data struct, so every branch is unit-testable with a seeded
//! RNG. The ECS glue in [`super::systems`] builds [`FighterState`] snapshots
//! from components, calls [`resolve_action_positioned`], and writes the
//! results back. Duel geometry is the continuous [`DuelPositions`] model
//! from [`super::position`] (#159) — no distance band is stored anywhere.

use rand::{Rng, RngExt as _};

use crate::character::{Attributes, stats};

use super::effects::{
    ActionRestriction, ActiveEffects, EffectError, EffectiveStats, GUARD, GUARD_ID, LifecycleEvent,
    TAUNT_HIT_PENALTY, TAUNT_HIT_PENALTY_PERCENT,
};
use super::position::{
    CombatSide, DuelPositions, MELEE_REACH, STEP_DISTANCE, leap_distance, step_distance,
};

/// Stamina cost of [`CombatAction::QuickStrike`]. #130 balances the three
/// tiers' exact level-one, unequipped expected damage per stamina.
pub const QUICK_STRIKE_COST: i32 = 7;
/// Stamina cost of [`CombatAction::NormalStrike`].
pub const NORMAL_STRIKE_COST: i32 = 9;
/// Stamina cost of [`CombatAction::HeavyStrike`].
pub const HEAVY_STRIKE_COST: i32 = 11;
/// Stamina cost of [`CombatAction::Block`].
pub const BLOCK_COST: i32 = 3;
/// Always-land positional counterplay, deliberately between Quick7 and Normal9.
pub const SHOVE_COST: i32 = 8;
/// Full cost, cheaper than Quick7; rejection is inert, not a turn pass.
pub const TAUNT_COST: i32 = 5;
/// Maximum continuous world-unit separation for a shove.
pub const SHOVE_REACH: f32 = MELEE_REACH;
/// Fixed forced displacement, independent of the actor's agility.
pub const SHOVE_DISTANCE: f32 = STEP_DISTANCE;
/// Stamina restored by [`CombatAction::Rest`], capped at max stamina.
pub const REST_RESTORE: i32 = 20;
/// Base hit chance in percent for [`CombatAction::QuickStrike`].
pub const QUICK_STRIKE_BASE_HIT: i32 = 80;
/// Base hit chance in percent for [`CombatAction::NormalStrike`].
pub const NORMAL_STRIKE_BASE_HIT: i32 = 70;
/// Base hit chance in percent for [`CombatAction::HeavyStrike`].
pub const HEAVY_STRIKE_BASE_HIT: i32 = 60;
/// Damage multiplier of [`CombatAction::HeavyStrike`] over base damage; the
/// AI's kill-range check builds on the same number.
pub const HEAVY_DAMAGE_MULTIPLIER: i32 = 2;
/// Damage of [`CombatAction::QuickStrike`] in percent of base damage.
pub const QUICK_DAMAGE_PERCENT: i32 = 100;
/// Damage of [`CombatAction::NormalStrike`] in percent of base damage: the
/// 1.5x middle ground between the quick and heavy strikes.
pub const NORMAL_DAMAGE_PERCENT: i32 = 150;
/// Damage of [`CombatAction::HeavyStrike`] in percent of base damage —
/// exactly [`HEAVY_DAMAGE_MULTIPLIER`] expressed in the percent form
/// [`resolve_action_at_distance`] feeds `strike()`, so the two constants can
/// never drift apart.
pub const HEAVY_DAMAGE_PERCENT: i32 = 100 * HEAVY_DAMAGE_MULTIPLIER;

/// One of the tactical choices a fighter can make on their turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatAction {
    /// Cheap, accurate strike for `base_damage`.
    QuickStrike,
    /// The honest middle strike: moderately priced, moderately accurate,
    /// for `1.5 * base_damage` (rounded down, min 1).
    NormalStrike,
    /// Expensive, inaccurate strike for `2 * base_damage`.
    HeavyStrike,
    /// Raise a guard until the actor's next turn: incoming damage is halved
    /// (rounded down, min 1) and crits are downgraded to normal hits.
    Block,
    /// Recover [`REST_RESTORE`] stamina, capped at max.
    Rest,
    /// Close [`super::position::step_distance`]`(agilitate)` world units
    /// toward the opponent, scaled by the actor's own `agilitate` (#160).
    StepForward,
    /// Open [`super::position::step_distance`]`(agilitate)` world units
    /// away from the opponent, scaled by the actor's own `agilitate`
    /// (#160); rejected outright when the actor cannot legally retreat
    /// (see [`super::position::DuelPositions::can_retreat`]).
    StepBack,
    /// Bound [`super::position::leap_distance`]`(agilitate)` world units
    /// forward, clamped at [`super::position::MIN_SEPARATION`] — always
    /// strictly more ground than the actor's own step (#160).
    LeapForward,
    /// Always-land, no-damage push; cancels the target's canonical Guard.
    Imbrancire,
    /// Any-position charisma action; penalty lasts one completed owner action.
    Batjocura,
    /// A catalog-backed spell, independent of distance and melee resources.
    Cast(crate::spells::SpellId),
}

impl CombatAction {
    /// Shared semantic gate for descriptors, input writers and the resolver.
    /// Only the acting side's restrictions count; this query never advances it.
    pub fn effect_restriction(
        self,
        effects: &ActiveEffects,
        side: CombatSide,
    ) -> Option<ActionRestriction> {
        let restriction = match self {
            Self::QuickStrike | Self::NormalStrike | Self::HeavyStrike => {
                ActionRestriction::Strikes
            }
            Self::StepForward | Self::StepBack | Self::LeapForward | Self::Imbrancire => {
                ActionRestriction::Movement
            }
            Self::Batjocura => ActionRestriction::Taunts,
            Self::Cast(_) => ActionRestriction::Spells,
            Self::Block | Self::Rest => return None,
        };
        effects
            .is_restricted(side, restriction)
            .then_some(restriction)
    }

    /// Stamina cost of the action — the single cost table shared by the
    /// resolver and the HUD (cost labels and button-enabled states). Rest
    /// costs nothing. Strikes and shove require their full cost;
    /// [`resolve_action`] saturates the block cost at zero instead.
    pub fn stamina_cost(self) -> i32 {
        match self {
            Self::QuickStrike => QUICK_STRIKE_COST,
            Self::NormalStrike => NORMAL_STRIKE_COST,
            Self::HeavyStrike => HEAVY_STRIKE_COST,
            Self::Block => BLOCK_COST,
            Self::Imbrancire => SHOVE_COST,
            Self::Batjocura => TAUNT_COST,
            Self::Rest | Self::StepForward | Self::StepBack | Self::LeapForward | Self::Cast(_) => {
                0
            }
        }
    }
}

/// Unavailable shove commands are inert, unlike legacy strike rejections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShoveRejection {
    OutOfReach,
    OutOfStamina,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TauntRejection {
    OutOfStamina,
    NotLiveDuel,
}

/// Existing formula with a LOCAL cap-safe input copy; no global stat change.
pub fn taunt_percent(attributes: &Attributes) -> i32 {
    let saturation = (stats::TAUNT_PERCENT_CAP - stats::TAUNT_PERCENT_BASE
        + stats::TAUNT_PERCENT_PER_CARISMA
        - 1)
        / stats::TAUNT_PERCENT_PER_CARISMA;
    let mut input = *attributes;
    input.carisma = input.carisma.min(saturation as u32);
    stats::taunt_percent(&input)
}

/// Conservative read-only availability: opponent THEN actor must both permit
/// the canonical application before any roll/spending/ID binding/renewal.
pub fn validate_taunt(
    stamina: i32,
    effects: &ActiveEffects,
    side: CombatSide,
) -> Result<(), ActionError> {
    if let Some(restriction) = CombatAction::Batjocura.effect_restriction(effects, side) {
        return Err(EffectError::ActionRestricted(restriction).into());
    }
    if stamina < TAUNT_COST {
        return Err(ActionError::TauntUnavailable(TauntRejection::OutOfStamina));
    }
    effects.validate_application(TAUNT_HIT_PENALTY, side.opponent())?;
    effects.validate_application(TAUNT_HIT_PENALTY, side)?;
    Ok(())
}

/// Engine failures keep effect-owner diagnostics separate from action legality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionError {
    Effect(EffectError),
    ShoveUnavailable(ShoveRejection),
    TauntUnavailable(TauntRejection),
    CastUnavailable {
        spell: crate::spells::SpellId,
        reason: crate::spells::CastRejection,
    },
}

impl From<EffectError> for ActionError {
    fn from(error: EffectError) -> Self {
        Self::Effect(error)
    }
}

/// Shared ordered reach-before-cost query. Never mutates duel state or RNG.
pub fn shove_rejection(separation: f32, stamina: i32) -> Option<ShoveRejection> {
    if !separation.is_finite() || !(0.0..=SHOVE_REACH).contains(&separation) {
        Some(ShoveRejection::OutOfReach)
    } else if stamina < SHOVE_COST {
        Some(ShoveRejection::OutOfStamina)
    } else {
        None
    }
}

/// Snapshot of one fighter for the pure resolver, constructed from the ECS
/// `Health`/`Stamina`/`Attributes` components. Temporary state is owned by
/// the duel's [`ActiveEffects`], never copied into fighter snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FighterState {
    /// Current hit points; [`resolve_action`] floors it at 0.
    pub hp: i32,
    /// Current stamina; never driven below 0.
    pub stamina: i32,
    pub mana: i32,
    /// Base-derived capacity; effective magic never resizes the pool.
    pub max_mana: i32,
    pub base_magie: u32,
    pub known_spells: crate::spells::KnownSpells,
    /// The fighter's attributes, source of every derived stat.
    pub attributes: Attributes,
    /// Flat damage added to every strike's base damage — the equipped
    /// weapon's damage, aggregated from `Equipment` by the ECS layer.
    pub damage_bonus: i32,
    /// Flat reduction of every incoming hit (applied after the block
    /// halving, floored at 1) — the equipped armor, aggregated from
    /// `Equipment` by the ECS layer.
    pub armor: i32,
}

impl FighterState {
    /// A fighter at full pools (per the #8 formulas), unequipped and not
    /// blocking.
    pub fn new(attributes: Attributes) -> Self {
        Self {
            hp: stats::max_hp(&attributes),
            stamina: stats::max_stamina(&attributes),
            mana: stats::max_mana(&attributes),
            max_mana: stats::max_mana(&attributes),
            base_magie: attributes.magie,
            known_spells: crate::spells::KnownSpells::default(),
            attributes,
            damage_bonus: 0,
            armor: 0,
        }
    }

    pub fn cast_context(
        &self,
        effective_magic: u32,
        live: bool,
        restricted: bool,
    ) -> crate::spells::CastContext {
        crate::spells::CastContext {
            live,
            base_magic: self.base_magie,
            effective_magic,
            mana: crate::spells::Mana {
                current: self.mana,
                max: self.max_mana,
            },
            known: self.known_spells,
            restricted,
        }
    }

    /// Max stamina derived from the attributes; the Rest cap.
    pub fn max_stamina(&self) -> i32 {
        stats::max_stamina(&self.attributes)
    }
}

/// Separate channels preserve the existing combat-log/animation stream while
/// exposing ordered lifecycle changes to later adapters.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionResolution {
    pub combat: Vec<CombatEvent>,
    pub lifecycle: Vec<LifecycleEvent>,
}

/// Borrow both authoritative duel stores together for one resolution.
pub struct DuelContext<'a> {
    pub positions: &'a mut DuelPositions,
    pub effects: &'a mut ActiveEffects,
}

/// What happened during one action resolution. The HUD log, announcer, and
/// FX issues all consume these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CombatEvent {
    /// A strike was attempted but missed.
    Missed,
    /// A melee strike could not reach at the current distance.
    OutOfReach,
    /// A normal hit landed for `dmg`.
    Hit { dmg: i32 },
    /// A critical hit landed for `dmg` (already doubled).
    Crit { dmg: i32 },
    /// The target was guarding: the (possibly crit-downgraded) hit was
    /// halved to `dmg`.
    Blocked { dmg: i32 },
    /// The actor raised a guard.
    Guarded,
    /// The actor rested and recovered `amount` stamina.
    Rested { amount: i32 },
    /// Positive actual recovery only; does not change legacy Rested literals.
    ManaRecovered { amount: i32 },
    Cast {
        spell: crate::spells::SpellId,
        source: CombatSide,
        target: CombatSide,
        mana_paid: i32,
        dmg: i32,
        guarded: bool,
    },
    /// Structured rejection ONLY; consumers must not narrate or present it.
    OutOfMana {
        spell: crate::spells::SpellId,
        reason: crate::spells::CastRejection,
    },
    /// The actor moved. Carries full before/after position snapshots (a
    /// wall pair-slide can shift the standing opponent too), so consumers
    /// never need a second positional store to animate or describe the
    /// move.
    Moved {
        /// Both fighters' authoritative positions before the movement.
        from: DuelPositions,
        /// Both fighters' authoritative positions after the movement.
        to: DuelPositions,
    },
    /// One authoritative forced displacement, including partial/zero at a wall.
    Shoved {
        source: CombatSide,
        target: CombatSide,
        from: DuelPositions,
        to: DuelPositions,
    },
    /// Actual affected target is the opponent; penalty is positive pp.
    Taunted {
        source: CombatSide,
        target: CombatSide,
        hit_penalty: i32,
        chance_percent: i32,
        roll: i32,
    },
    /// Actual affected target is the ACTOR, not its intended opponent.
    TauntBackfired {
        source: CombatSide,
        target: CombatSide,
        hit_penalty: i32,
        chance_percent: i32,
        roll: i32,
    },
    /// A strike was rejected because the actor lacked the stamina; no state
    /// changed.
    OutOfStamina,
    /// The target's hp reached 0 with this action.
    Defeated,
}

/// Whether the player opens the round: the fighter with higher `agilitate`
/// acts first, and ties go to the player.
pub fn player_acts_first(player: &Attributes, enemy: &Attributes) -> bool {
    player.agilitate >= enemy.agilitate
}

/// Resolves one action of `actor` against `target` at the starting
/// toe-to-toe placement, discarding the positions afterwards — the
/// convenience for a player's pure damage-math paths that never move.
/// Enemy actions must use [`resolve_action_positioned`] with their explicit
/// side and the same owner. Deterministic for a given RNG state.
///
/// The actor's guard from a previous [`CombatAction::Block`] lapses when they
/// execute their next action — a strike rejected for lack of stamina is a
/// true no-op and leaves the guard up.
pub fn resolve_action(
    actor: &mut FighterState,
    target: &mut FighterState,
    action: CombatAction,
    effects: &mut ActiveEffects,
    rng: &mut impl Rng,
) -> Result<ActionResolution, ActionError> {
    let mut positions = DuelPositions::starting();
    resolve_action_positioned(
        actor,
        target,
        action,
        DuelContext {
            positions: &mut positions,
            effects,
        },
        CombatSide::Player,
        rng,
    )
}

/// Resolves one action while reading/writing the authoritative duel
/// positions. `actor_side` names which of the two [`DuelPositions`] xs the
/// actor owns; everything else about resolution is side-symmetric.
///
/// All accepted actions except insufficient-stamina strikes count as lifecycle
/// boundaries: misses, out-of-reach strikes, zero-gain Rest and clamped movement
/// included. The actor's old Guard expires at resolution end; incoming hits do
/// not consume the target's Guard. Block's renewal skips that boundary.
///
/// Legacy strikes reject stamina before reach and still pass the ECS turn.
/// Shove checks restriction, reach, then stamina; any rejection is fully inert.
/// Effect errors also reject before pools, positions or RNG. Combat and lifecycle event
/// channels stay separate.
pub fn resolve_action_positioned(
    actor: &mut FighterState,
    target: &mut FighterState,
    action: CombatAction,
    context: DuelContext<'_>,
    actor_side: CombatSide,
    rng: &mut impl Rng,
) -> Result<ActionResolution, ActionError> {
    let DuelContext { positions, effects } = context;
    if let CombatAction::Cast(spell) = action {
        let effective_magic = effects
            .effective_stats(
                actor_side,
                EffectiveStats {
                    attributes: actor.attributes,
                    damage_bonus: actor.damage_bonus,
                    armor: actor.armor,
                },
            )
            .attributes
            .magie;
        crate::spells::validate_cast(
            spell,
            actor.cast_context(
                effective_magic,
                actor.hp > 0
                    && target.hp > 0
                    && super::position::ARENA_BOUNDS.contains(positions.player_x)
                    && super::position::ARENA_BOUNDS.contains(positions.enemy_x)
                    && positions.enemy_x - positions.player_x >= super::position::MIN_SEPARATION,
                effects.is_restricted(actor_side, ActionRestriction::Spells),
            ),
        )
        .map_err(|reason| ActionError::CastUnavailable { spell, reason })?;
    }
    if let Some(restriction) = action.effect_restriction(effects, actor_side) {
        return Err(EffectError::ActionRestricted(restriction).into());
    }
    if action == CombatAction::Imbrancire
        && let Some(reason) = shove_rejection(positions.separation(), actor.stamina)
    {
        return Err(ActionError::ShoveUnavailable(reason));
    }
    if action == CombatAction::Batjocura {
        if actor.hp <= 0 || target.hp <= 0 {
            return Err(ActionError::TauntUnavailable(TauntRejection::NotLiveDuel));
        }
        validate_taunt(actor.stamina, effects, actor_side)?;
    }
    // A rejected strike passes the ECS turn, but is not an effect boundary.
    // Match the legacy stamina-before-reach check without consuming RNG.
    if matches!(
        action,
        CombatAction::QuickStrike | CombatAction::NormalStrike | CombatAction::HeavyStrike
    ) && actor.stamina < action.stamina_cost()
    {
        return Ok(ActionResolution {
            combat: vec![CombatEvent::OutOfStamina],
            lifecycle: Vec::new(),
        });
    }
    let boundary = effects.action_boundary(actor_side);
    // Guard application is the only fallible mutation: reject before changing
    // pools, positions or RNG. Valid gameplay uses the canonical definition.
    let mut lifecycle = if action == CombatAction::Block {
        effects.apply(GUARD, actor_side, actor_side)?
    } else {
        Vec::new()
    };
    let project = |fighter: &FighterState, side| {
        let stats = effects.effective_stats(
            side,
            EffectiveStats {
                attributes: fighter.attributes,
                damage_bonus: fighter.damage_bonus,
                armor: fighter.armor,
            },
        );
        FighterState {
            attributes: stats.attributes,
            damage_bonus: stats.damage_bonus,
            armor: stats.armor,
            ..*fighter
        }
    };
    let mut projected_actor = project(actor, actor_side);
    let mut projected_target = project(target, actor_side.opponent());
    let resolution = resolve_projected_action(
        &mut projected_actor,
        &mut projected_target,
        action,
        DuelContext { positions, effects },
        actor_side,
        rng,
    )?;
    lifecycle.extend(resolution.lifecycle);
    let combat = resolution.combat;
    actor.hp = projected_actor.hp;
    actor.stamina = projected_actor.stamina;
    actor.mana = projected_actor.mana;
    target.hp = projected_target.hp;
    target.stamina = projected_target.stamina;
    target.mana = projected_target.mana;
    if action == CombatAction::Imbrancire {
        lifecycle.extend(effects.cancel_guard(actor_side.opponent()));
    }
    lifecycle.extend(effects.advance(boundary));
    Ok(ActionResolution { combat, lifecycle })
}

#[derive(Clone, Copy)]
struct StrikeConditions<'a> {
    in_reach: bool,
    guarding: bool,
    effects: &'a ActiveEffects,
    actor_side: CombatSide,
}

fn resolve_projected_action(
    actor: &mut FighterState,
    target: &mut FighterState,
    action: CombatAction,
    context: DuelContext<'_>,
    actor_side: CombatSide,
    rng: &mut impl Rng,
) -> Result<ActionResolution, ActionError> {
    let DuelContext { positions, effects } = context;
    let conditions = StrikeConditions {
        in_reach: positions.in_melee_reach(),
        guarding: effects.contains(actor_side.opponent(), GUARD_ID),
        effects,
        actor_side,
    };
    let mut lifecycle = Vec::new();
    let combat = match action {
        CombatAction::Cast(spell) => {
            // Shared read-only preflight completed before the owner boundary.
            // One accepted cast owns exactly one debit and HP write; consumers
            // receive no duplicate Hit/Crit event.
            let definition = spell.definition();
            let dmg = definition.damage(actor.attributes.magie, target.armor, conditions.guarding);
            actor.mana -= definition.mana_cost;
            target.hp = target.hp.saturating_sub(dmg).max(0);
            let mut events = vec![CombatEvent::Cast {
                spell,
                source: actor_side,
                target: actor_side.opponent(),
                mana_paid: definition.mana_cost,
                dmg,
                guarded: conditions.guarding,
            }];
            if target.hp == 0 {
                events.push(CombatEvent::Defeated);
            }
            events
        }
        CombatAction::Batjocura => {
            let chance_percent = taunt_percent(&actor.attributes);
            let rolled = rng.random_range(0..100);
            let success = rolled < chance_percent;
            let recipient = if success {
                actor_side.opponent()
            } else {
                actor_side
            };
            // Exclusive owner unchanged since both-recipient preflight.
            lifecycle.extend(effects.apply(TAUNT_HIT_PENALTY, actor_side, recipient)?);
            actor.stamina -= TAUNT_COST;
            let event = if success {
                CombatEvent::Taunted {
                    source: actor_side,
                    target: recipient,
                    hit_penalty: TAUNT_HIT_PENALTY_PERCENT,
                    chance_percent,
                    roll: rolled,
                }
            } else {
                CombatEvent::TauntBackfired {
                    source: actor_side,
                    target: recipient,
                    hit_penalty: TAUNT_HIT_PENALTY_PERCENT,
                    chance_percent,
                    roll: rolled,
                }
            };
            vec![event]
        }
        CombatAction::QuickStrike => strike(
            actor,
            target,
            action.stamina_cost(),
            QUICK_STRIKE_BASE_HIT,
            QUICK_DAMAGE_PERCENT,
            conditions,
            rng,
        ),
        CombatAction::NormalStrike => strike(
            actor,
            target,
            action.stamina_cost(),
            NORMAL_STRIKE_BASE_HIT,
            NORMAL_DAMAGE_PERCENT,
            conditions,
            rng,
        ),
        CombatAction::HeavyStrike => strike(
            actor,
            target,
            action.stamina_cost(),
            HEAVY_STRIKE_BASE_HIT,
            HEAVY_DAMAGE_PERCENT,
            conditions,
            rng,
        ),
        CombatAction::Imbrancire => {
            let from = *positions;
            let target_side = actor_side.opponent();
            let delta = match target_side {
                CombatSide::Player => -SHOVE_DISTANCE,
                CombatSide::Enemy => SHOVE_DISTANCE,
            };
            positions.displace_target(target_side, delta);
            actor.stamina -= SHOVE_COST;
            vec![CombatEvent::Shoved {
                source: actor_side,
                target: target_side,
                from,
                to: *positions,
            }]
        }
        CombatAction::Block => {
            // Blocking is always available; the cost saturates at 0 so a
            // spent fighter is never left without a defensive option.
            actor.stamina = (actor.stamina - action.stamina_cost()).max(0);
            vec![CombatEvent::Guarded]
        }
        CombatAction::Rest => {
            let amount = REST_RESTORE.min(actor.max_stamina() - actor.stamina);
            actor.stamina += amount;
            let mut events = vec![CombatEvent::Rested { amount }];
            let mut mana = crate::spells::Mana {
                current: actor.mana,
                max: actor.max_mana,
            };
            let recovered = mana.recover(crate::spells::MANA_REST_RESTORE);
            actor.mana = mana.current;
            if recovered > 0 {
                events.push(CombatEvent::ManaRecovered { amount: recovered });
            }
            events
        }
        CombatAction::StepForward => {
            let distance = step_distance(actor.attributes.agilitate);
            move_fighter(positions, |positions| {
                positions.advance(actor_side, distance)
            })
        }
        CombatAction::StepBack => {
            let distance = step_distance(actor.attributes.agilitate);
            move_fighter(positions, |positions| {
                positions.retreat(actor_side, distance)
            })
        }
        CombatAction::LeapForward => {
            let distance = leap_distance(actor.attributes.agilitate);
            move_fighter(positions, |positions| {
                positions.advance(actor_side, distance)
            })
        }
    };
    Ok(ActionResolution { combat, lifecycle })
}

/// Resolves one strike: pay `cost` stamina (or reject the strike as a
/// no-op), roll to hit against `base_hit`, roll to crit, then apply the
/// target's guard before dealing damage.
fn strike(
    actor: &mut FighterState,
    target: &mut FighterState,
    cost: i32,
    base_hit: i32,
    damage_percent: i32,
    conditions: StrikeConditions<'_>,
    rng: &mut impl Rng,
) -> Vec<CombatEvent> {
    if actor.stamina < cost {
        return vec![CombatEvent::OutOfStamina];
    }
    if !conditions.in_reach {
        return vec![CombatEvent::OutOfReach];
    }
    actor.stamina -= cost;

    let hit_chance = conditions.effects.modified_hit_percent(
        conditions.actor_side,
        stats::hit_percent(&actor.attributes, &target.attributes, base_hit),
    );
    if !roll(rng, hit_chance) {
        return vec![CombatEvent::Missed];
    }

    // Order of operations (#18): hit roll, crit roll, block halving, armor
    // subtraction, floor at 1. The weapon's flat bonus is part of the
    // strike's base damage, so the damage percent and crits scale it too.
    // The percent form (100/150/200) divides after multiplying and floors
    // at 1, so the quick (100%) and heavy (200%) strikes produce exactly the
    // integers the pre-percent multipliers did.
    let base = (damage_percent * (stats::base_damage(&actor.attributes) + actor.damage_bonus)
        / 100)
        .max(1);
    let crit = roll(rng, stats::crit_percent(&actor.attributes));
    let pre_armor = if conditions.guarding {
        // A guard downgrades crits to normal hits, then halves the damage
        // (rounded down).
        base / 2
    } else if crit {
        2 * base
    } else {
        base
    };
    let dmg = (pre_armor - target.armor).max(1);
    let event = if conditions.guarding {
        CombatEvent::Blocked { dmg }
    } else if crit {
        CombatEvent::Crit { dmg }
    } else {
        CombatEvent::Hit { dmg }
    };

    target.hp = (target.hp - dmg).max(0);
    let mut events = vec![event];
    if target.hp == 0 {
        events.push(CombatEvent::Defeated);
    }
    events
}

/// Applies one movement to the authoritative positions and reports the
/// before/after snapshots. Movement never costs stamina and, like every
/// other executed action, lapses the actor's guard.
fn move_fighter(
    positions: &mut DuelPositions,
    movement: impl FnOnce(&mut DuelPositions),
) -> Vec<CombatEvent> {
    let from = *positions;
    movement(positions);
    vec![CombatEvent::Moved {
        from,
        to: *positions,
    }]
}

/// One `0..100` roll against a percent chance; shared with the combat AI so
/// every percent roll in the module follows the same convention.
pub(super) fn roll(rng: &mut impl Rng, percent: i32) -> bool {
    rng.random_range(0..100) < percent
}

#[cfg(test)]
mod tests {
    mod fire_spell;
    mod shove;
    mod taunt;
    use super::*;
    use crate::character::stats::{CRIT_PERCENT_CAP, HIT_PERCENT_MAX, HIT_PERCENT_MIN};
    use crate::combat::position::{ARENA_BOUNDS, MAX_SEPARATION, MIN_SEPARATION, STEP_DISTANCE};
    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    /// Positions at the old `FAR` band's equivalent separation: the enemy
    /// retreated twice from the opening placement — the enemy (opening 220
    /// units from its own wall) reaches exactly `MAX_SEPARATION` without
    /// wall-pinning, unlike the player (opening only 120 units from its
    /// wall, #160's real corner pressure).
    fn far_positions() -> DuelPositions {
        let mut positions = DuelPositions::starting();
        positions.retreat(CombatSide::Enemy, STEP_DISTANCE);
        positions.retreat(CombatSide::Enemy, STEP_DISTANCE);
        assert_eq!(positions.separation(), MAX_SEPARATION);
        positions
    }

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

    fn roll(rng: &mut ChaCha8Rng) -> i32 {
        rng.random_range(0..100)
    }

    /// Finds a seed whose successive `0..100` rolls satisfy `pred`, so test
    /// outcomes are forced regardless of the exact (clamped) percentages.
    fn rng_where(pred: impl Fn(&mut ChaCha8Rng) -> bool) -> ChaCha8Rng {
        for seed in 0..100_000u64 {
            let mut probe = ChaCha8Rng::seed_from_u64(seed);
            if pred(&mut probe) {
                return ChaCha8Rng::seed_from_u64(seed);
            }
        }
        panic!("no seed under 100000 produced the wanted rolls");
    }

    /// First roll hits even at the minimum hit chance; second roll never
    /// crits even at the crit cap.
    fn rng_hit_no_crit() -> ChaCha8Rng {
        rng_where(|r| roll(r) < HIT_PERCENT_MIN && roll(r) >= CRIT_PERCENT_CAP)
    }

    /// First roll hits even at the minimum hit chance; second roll crits
    /// even at the minimum crit chance (5 + 2 * noroc, noroc >= 0).
    fn rng_hit_crit() -> ChaCha8Rng {
        rng_where(|r| roll(r) < HIT_PERCENT_MIN && roll(r) < 5)
    }

    /// First roll misses even at the maximum hit chance.
    fn rng_miss() -> ChaCha8Rng {
        rng_where(|r| roll(r) >= HIT_PERCENT_MAX)
    }

    /// #130: exact expectation from actual resolver branches, not a sampled
    /// win rate or a duplicate implementation of damage/rounding rules.
    #[test]
    fn level_one_strike_efficiency_is_within_fifteen_percent() {
        use crate::creation::HeroPreset;

        let strikes = [
            (CombatAction::QuickStrike, QUICK_STRIKE_BASE_HIT),
            (CombatAction::NormalStrike, NORMAL_STRIKE_BASE_HIT),
            (CombatAction::HeavyStrike, HEAVY_STRIKE_BASE_HIT),
        ];
        let mut fixtures = Vec::new();
        for attacker in HeroPreset::ALL {
            for defender in HeroPreset::ALL {
                fixtures.push((
                    attacker.name(),
                    defender.name(),
                    attacker.attributes(),
                    defender.attributes(),
                ));
            }
        }
        // Unallocated, not a completed level-one build: the odd base damage
        // catches integer truncation before crit doubling (3/4/6, not 3/4.5/6).
        fixtures.push((
            "unallocated rounding control",
            "unallocated rounding control",
            Attributes::default(),
            Attributes::default(),
        ));
        let mut measurements = Vec::new();
        for (attacker, defender, actor_attrs, target_attrs) in fixtures {
            let mut numerators = [0i64; 3];
            let mut costs = [0i64; 3];
            let mut damage = [0; 3];
            let mut chances = [0; 3];
            for (index, (action, base_hit)) in strikes.into_iter().enumerate() {
                let mut branch_damage = [0; 3];
                for (branch, mut rng) in [rng_hit_no_crit(), rng_hit_crit(), rng_miss()]
                    .into_iter()
                    .enumerate()
                {
                    let mut actor = FighterState::new(actor_attrs);
                    let mut target = FighterState::new(target_attrs);
                    let initial_actor = actor;
                    let initial_target = target;
                    let mut effects = ActiveEffects::default();
                    let mut positions = DuelPositions::starting();
                    assert!(positions.in_melee_reach());
                    let resolution = resolve_action_positioned(
                        &mut actor,
                        &mut target,
                        action,
                        DuelContext {
                            positions: &mut positions,
                            effects: &mut effects,
                        },
                        CombatSide::Player,
                        &mut rng,
                    )
                    .unwrap();
                    let dmg = match resolution.combat.as_slice() {
                        [CombatEvent::Hit { dmg }] if branch == 0 => *dmg,
                        [CombatEvent::Crit { dmg }] if branch == 1 => *dmg,
                        [CombatEvent::Missed] if branch == 2 => 0,
                        other => panic!(
                            "{attacker}/{defender}/{action:?}: unexpected branch {branch}: {other:?}"
                        ),
                    };
                    assert_eq!(initial_target.hp - target.hp, dmg);
                    assert!(target.hp > 0, "fixture must not truncate damage at zero HP");
                    assert_eq!(actor.hp, initial_actor.hp);
                    assert_eq!(target.stamina, initial_target.stamina);
                    assert_eq!(actor.attributes, actor_attrs);
                    assert_eq!(target.attributes, target_attrs);
                    assert_eq!(positions, DuelPositions::starting());
                    assert!(resolution.lifecycle.is_empty());
                    let spent = initial_actor.stamina - actor.stamina;
                    assert_eq!(spent, action.stamina_cost());
                    assert!(spent > 0, "misses also pay the same positive cost");
                    costs[index] = i64::from(spent);
                    branch_damage[branch] = dmg;
                }
                assert_eq!(branch_damage[1], 2 * branch_damage[0]);
                assert_eq!(branch_damage[2], 0);
                let hit = stats::hit_percent(&actor_attrs, &target_attrs, base_hit);
                let crit = stats::crit_percent(&actor_attrs);
                // Denominator10000 is common to every tier. Crit is rolled
                // only after a hit; miss damage is zero but stamina is spent.
                numerators[index] = i64::from(hit)
                    * (i64::from(100 - crit) * i64::from(branch_damage[0])
                        + i64::from(crit) * i64::from(branch_damage[1]));
                damage[index] = branch_damage[0];
                chances[index] = hit;
            }
            if actor_attrs == HeroPreset::Voinicul.attributes() && target_attrs == actor_attrs {
                assert_eq!(damage, [6, 9, 12]);
                assert_eq!(chances, [80, 70, 60]);
                assert_eq!(numerators, [52_320, 68_670, 78_480]);
                assert!(costs[0] < costs[1] && costs[1] < costs[2]);
                assert!(damage[0] < damage[1] && damage[1] < damage[2]);
                assert!(chances[0] > chances[1] && chances[1] > chances[2]);
            }
            println!(
                "STRIKE_EV {}",
                serde_json::json!({
                    "attacker": attacker, "defender": defender,
                    "hit_damage": damage, "hit_percent": chances,
                    "crit_percent": stats::crit_percent(&actor_attrs),
                    "ev_numerators_denominator_10000": numerators, "costs": costs,
                })
            );
            measurements.push((attacker, defender, numerators, costs));
        }
        assert_eq!(measurements.len(), 17);
        for (attacker, defender, numerators, costs) in measurements {
            for left in 0..3 {
                for right in 0..3 {
                    assert!(
                        100 * numerators[left] * costs[right]
                            <= 115 * numerators[right] * costs[left],
                        "{attacker} vs {defender}: max/min EV per stamina must be <=1.15; numerators={numerators:?}, costs={costs:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn quick_strike_hit_deals_base_damage_and_costs_seven_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 6 }]);
        assert_eq!(target.hp, 94, "base_damage(putere 4) = 6");
        assert_eq!(actor.stamina, 48, "quick strike costs 7");
    }

    #[test]
    fn movement_actions_change_positions_and_clamp_at_the_edges() {
        let mut effects = ActiveEffects::default();
        // agilitate 1: the STEP_DISTANCE/LEAP_DISTANCE baseline. The player
        // opens only 120 world units from the left wall, so its second
        // retreat pins there short of MAX_SEPARATION — true wall pinning
        // (#160), replacing the old pair slide.
        let mut actor = FighterState::new(attrs(4, 1, 5, 1));
        let mut target = fighter();
        let mut positions = DuelPositions::starting();

        let events = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::StepBack,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Moved {
                from: DuelPositions::starting(),
                to: positions,
            }]
        );
        assert_eq!(positions.separation(), MIN_SEPARATION + STEP_DISTANCE);
        assert_eq!(positions.enemy_x, 110.0, "only the actor moved");
        assert!(positions.can_retreat(CombatSide::Player), "not pinned yet");

        resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::StepBack,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap();
        assert_eq!(
            positions.player_x, ARENA_BOUNDS.min_x,
            "pinned at the left wall short of the 360 cap"
        );
        assert_eq!(positions.separation(), 260.0);
        assert!(!positions.can_retreat(CombatSide::Player));

        let before = positions;
        let events = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::StepBack,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Moved {
                from: before,
                to: before,
            }],
            "retreating while wall-pinned clamps in place"
        );

        resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::LeapForward,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap();
        assert_eq!(positions.separation(), MIN_SEPARATION);
        assert!(positions.in_melee_reach());
    }

    /// #160's acceptance criterion: two fighters with different agility
    /// cover different distances with the same movement action, and the
    /// same fighter's leap always attempts strictly more ground than its
    /// step.
    #[test]
    fn fighters_with_different_agilitate_cover_different_ground_with_the_same_action() {
        let step_of = |agilitate: u32| {
            let mut effects = ActiveEffects::default();
            let mut actor = FighterState::new(attrs(4, agilitate, 5, 1));
            let mut target = fighter();
            // The enemy side retreats: 220 units of room to its own wall,
            // so neither agility's step is wall-clamped.
            let mut positions = DuelPositions::starting();
            resolve_action_positioned(
                &mut actor,
                &mut target,
                CombatAction::StepBack,
                DuelContext {
                    positions: &mut positions,
                    effects: &mut effects,
                },
                CombatSide::Enemy,
                &mut rng_hit_no_crit(),
            )
            .unwrap();
            positions.separation() - MIN_SEPARATION
        };
        assert_eq!(step_of(0), step_distance(0));
        assert_eq!(step_of(5), step_distance(5));
        assert!(
            step_of(5) > step_of(0),
            "the same StepBack covers more ground for the more agile fighter"
        );
        for agilitate in [0, 1, 5, 10] {
            assert!(
                leap_distance(agilitate) > step_distance(agilitate),
                "agilitate {agilitate}: LeapForward always attempts strictly more \
                 ground than StepForward before boundary clamping"
            );
        }
    }

    #[test]
    fn far_melee_strikes_are_reach_gated_without_spending_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let mut positions = far_positions();
        let events = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::OutOfReach]);
        assert_eq!(target, fighter(), "target untouched out of reach");
        assert_eq!(actor.stamina, 55, "reach-gated strike spends no stamina");
        assert_eq!(positions, far_positions(), "a failed strike never moves");
    }

    #[test]
    fn leap_forward_can_make_a_later_strike_connect() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let mut positions = far_positions();
        resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::LeapForward,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap();
        assert!(positions.in_melee_reach());
        let events = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 6 }]);
        assert_eq!(target.hp, 94);
    }

    #[test]
    fn normal_strike_hit_deals_one_and_a_half_damage_and_costs_nine_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::NormalStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 9 }]);
        assert_eq!(target.hp, 91, "base_damage(putere 4) 6 * 150 / 100 = 9");
        assert_eq!(actor.stamina, 46, "normal strike costs 9");
    }

    #[test]
    fn normal_strike_damage_rounds_down_and_crits_double_it() {
        let mut effects = ActiveEffects::default();
        // putere 3 -> base damage 5 -> 5 * 150 / 100 = 7 (rounded down).
        let mut actor = FighterState::new(attrs(3, 2, 5, 1));
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::NormalStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 7 }]);
        assert_eq!(target.hp, 93);

        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::NormalStrike,
            &mut effects,
            &mut rng_hit_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Crit { dmg: 18 }],
            "crit doubles the already-scaled 9"
        );
        assert_eq!(target.hp, 82);
    }

    #[test]
    fn normal_strike_is_reach_gated_like_every_melee_strike() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let mut positions = far_positions();
        let events = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::NormalStrike,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::OutOfReach]);
        assert_eq!(actor.stamina, 55, "reach-gated strike spends no stamina");
    }

    #[test]
    fn heavy_strike_hit_deals_double_damage_and_costs_eleven_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::HeavyStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 12 }]);
        assert_eq!(target.hp, 88, "2 * base_damage(putere 4) = 12");
        assert_eq!(actor.stamina, 44, "heavy strike costs 11");
    }

    #[test]
    fn missed_strike_spends_stamina_but_leaves_the_target_untouched() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_miss(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Missed]);
        assert_eq!(target, fighter(), "target untouched on a miss");
        assert_eq!(actor.stamina, 48, "stamina is spent even on a miss");
    }

    #[test]
    fn crit_doubles_quick_strike_damage() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Crit { dmg: 12 }]);
        assert_eq!(target.hp, 88);
    }

    #[test]
    fn crit_doubles_heavy_strike_damage() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::HeavyStrike,
            &mut effects,
            &mut rng_hit_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Crit { dmg: 24 }]);
        assert_eq!(target.hp, 76);
    }

    #[test]
    fn block_raises_the_guard_and_costs_three_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::Block,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Guarded]);
        assert!(effects.contains(CombatSide::Player, GUARD_ID));
        assert_eq!(actor.stamina, 52, "block costs 3");
        assert_eq!(target, fighter(), "block never touches the target");
    }

    #[test]
    fn block_with_low_stamina_floors_at_zero() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.stamina = 2;
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::Block,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Guarded]);
        assert!(effects.contains(CombatSide::Player, GUARD_ID));
        assert_eq!(actor.stamina, 0, "stamina floors at 0, never negative");
    }

    #[test]
    fn blocked_hit_is_halved_rounded_down() {
        let mut effects = ActiveEffects::default();
        // putere 3 -> base damage 5 -> blocked to 5 / 2 = 2.
        let mut actor = FighterState::new(attrs(3, 2, 5, 1));
        let mut target = fighter();
        effects
            .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Blocked { dmg: 2 }]);
        assert_eq!(target.hp, 98);
        assert!(
            effects.contains(CombatSide::Enemy, GUARD_ID),
            "guard holds until the blocker's own turn"
        );
    }

    #[test]
    fn blocked_hit_deals_at_least_one_damage() {
        let mut effects = ActiveEffects::default();
        // putere 0 -> base damage 2 -> blocked to (2 / 2).max(1) = 1.
        let mut actor = FighterState::new(attrs(0, 2, 5, 1));
        let mut target = fighter();
        effects
            .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Blocked { dmg: 1 }]);
        assert_eq!(target.hp, 99);
    }

    #[test]
    fn block_downgrades_a_crit_to_a_normal_blocked_hit() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        effects
            .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Blocked { dmg: 3 }],
            "crit is downgraded, then base damage 6 is halved to 3"
        );
        assert_eq!(target.hp, 97);
    }

    #[test]
    fn the_guard_lapses_when_the_blocker_takes_their_next_turn() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        effects
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        let mut target = fighter();
        resolve_action(
            &mut actor,
            &mut target,
            CombatAction::Rest,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap();
        assert!(
            !effects.contains(CombatSide::Player, GUARD_ID),
            "guard lapses on the actor's next action"
        );
    }

    #[test]
    fn rest_restores_twenty_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.stamina = 20;
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::Rest,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Rested { amount: 20 }]);
        assert_eq!(actor.stamina, 40);
    }

    #[test]
    fn rest_never_exceeds_max_stamina() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.stamina = 45; // max is 55
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::Rest,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Rested { amount: 10 }]);
        assert_eq!(actor.stamina, 55, "capped at max_stamina(vitalitate 5)");
    }

    #[test]
    fn rest_at_full_stamina_restores_nothing() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::Rest,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Rested { amount: 0 }]);
        assert_eq!(actor.stamina, 55);
    }

    #[test]
    fn strikes_without_enough_stamina_are_rejected_as_no_ops() {
        let mut effects = ActiveEffects::default();
        for (action, stamina) in [
            (CombatAction::QuickStrike, QUICK_STRIKE_COST - 1),
            (CombatAction::NormalStrike, NORMAL_STRIKE_COST - 1),
            (CombatAction::HeavyStrike, HEAVY_STRIKE_COST - 1),
        ] {
            let mut actor = fighter();
            actor.stamina = stamina;
            let mut target = fighter();
            let events = resolve_action(
                &mut actor,
                &mut target,
                action,
                &mut effects,
                &mut rng_hit_no_crit(),
            )
            .unwrap()
            .combat;
            assert_eq!(events, vec![CombatEvent::OutOfStamina], "{action:?}");
            assert_eq!(actor.stamina, stamina, "no stamina spent for {action:?}");
            assert_eq!(target, fighter(), "target untouched for {action:?}");
        }
    }

    /// Cost-boundary fixtures explicitly preserve stamina-before-reach
    /// precedence; no setup hits or adjusted seeds manufacture exhaustion.
    #[test]
    fn strike_cost_boundaries_preserve_resolution_and_rejection_precedence() {
        for action in [
            CombatAction::QuickStrike,
            CombatAction::NormalStrike,
            CombatAction::HeavyStrike,
        ] {
            for offset in [-1, 0, 1] {
                for in_reach in [false, true] {
                    let mut actor = fighter();
                    actor.stamina = action.stamina_cost() + offset;
                    let before = actor;
                    let mut target = fighter();
                    let mut effects = ActiveEffects::default();
                    let mut positions = if in_reach {
                        DuelPositions::starting()
                    } else {
                        far_positions()
                    };
                    let before_positions = positions;
                    let mut rng = rng_hit_no_crit();
                    let before_rng = rng.get_word_pos();
                    let events = resolve_action_positioned(
                        &mut actor,
                        &mut target,
                        action,
                        DuelContext {
                            positions: &mut positions,
                            effects: &mut effects,
                        },
                        CombatSide::Player,
                        &mut rng,
                    )
                    .unwrap()
                    .combat;
                    if offset < 0 || !in_reach {
                        assert_eq!(
                            events,
                            vec![if offset < 0 {
                                CombatEvent::OutOfStamina
                            } else {
                                CombatEvent::OutOfReach
                            }]
                        );
                        assert_eq!(actor, before);
                        assert_eq!(target, fighter());
                        assert_eq!(rng.get_word_pos(), before_rng);
                    } else {
                        assert!(matches!(events.as_slice(), [CombatEvent::Hit { .. }]));
                        assert_eq!(actor.stamina, offset);
                        assert!(target.hp < fighter().hp);
                        assert!(rng.get_word_pos() > before_rng);
                    }
                    assert_eq!(positions, before_positions);
                }
            }
        }
    }

    #[test]
    fn a_rejected_strike_keeps_the_guard_up() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        effects
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        actor.stamina = QUICK_STRIKE_COST - 1;
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::OutOfStamina]);
        assert!(
            effects.contains(CombatSide::Player, GUARD_ID),
            "a rejected strike is a true no-op: the guard stays up"
        );
    }

    #[test]
    fn a_strike_with_exactly_enough_stamina_lands_and_leaves_zero() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.stamina = QUICK_STRIKE_COST;
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 6 }]);
        assert_eq!(actor.stamina, 0);
    }

    #[test]
    fn a_lethal_hit_emits_defeated_and_floors_hp_at_zero() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        target.hp = 5; // incoming 6 damage
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Hit { dmg: 6 }, CombatEvent::Defeated]
        );
        assert_eq!(target.hp, 0, "hp floors at 0");
    }

    #[test]
    fn a_blocked_hit_can_still_defeat() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        effects
            .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        target.hp = 3; // incoming blocked damage is 3
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Blocked { dmg: 3 }, CombatEvent::Defeated]
        );
        assert_eq!(target.hp, 0);
    }

    #[test]
    fn weapon_bonus_adds_to_quick_strike_damage() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.damage_bonus = 10; // e.g. a Paloș
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 16 }]);
        assert_eq!(target.hp, 84, "base_damage 6 + weapon 10");
    }

    #[test]
    fn heavy_strikes_double_the_armed_base_damage() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.damage_bonus = 10;
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::HeavyStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 32 }]);
        assert_eq!(target.hp, 68, "2 * (base_damage 6 + weapon 10)");
    }

    #[test]
    fn crits_double_the_armed_damage() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.damage_bonus = 10;
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Crit { dmg: 32 }]);
        assert_eq!(target.hp, 68, "2 * (base_damage 6 + weapon 10)");
    }

    #[test]
    fn armor_subtracts_from_normal_hits() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        target.armor = 4;
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(events, vec![CombatEvent::Hit { dmg: 2 }]);
        assert_eq!(target.hp, 98, "base_damage 6 - armor 4");
    }

    #[test]
    fn armor_subtracts_after_the_crit_doubling() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        let mut target = fighter();
        target.armor = 4;
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Crit { dmg: 8 }],
            "2 * 6 - 4, not 2 * (6 - 4)"
        );
        assert_eq!(target.hp, 92);
    }

    #[test]
    fn armor_subtracts_after_the_block_halving() {
        let mut effects = ActiveEffects::default();
        let mut actor = fighter();
        actor.damage_bonus = 10; // armed base 16
        let mut target = fighter();
        effects
            .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        target.armor = 3;
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap()
        .combat;
        assert_eq!(
            events,
            vec![CombatEvent::Blocked { dmg: 5 }],
            "16 / 2 - 3 = 5, not (16 - 3) / 2 = 6"
        );
        assert_eq!(target.hp, 95);
    }

    #[test]
    fn armored_damage_floors_at_one() {
        // Plain hit, blocked hit, and crit against overwhelming armor all
        // still chip one hp.
        for (rng, blocking, expected_event) in [
            (rng_hit_no_crit(), false, CombatEvent::Hit { dmg: 1 }),
            (rng_hit_no_crit(), true, CombatEvent::Blocked { dmg: 1 }),
            (rng_hit_crit(), false, CombatEvent::Crit { dmg: 1 }),
        ] {
            let mut rng = rng;
            let mut actor = fighter();
            let mut target = fighter();
            let mut effects = ActiveEffects::default();
            if blocking {
                effects
                    .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
                    .unwrap();
            }
            target.armor = 100;
            let events = resolve_action(
                &mut actor,
                &mut target,
                CombatAction::QuickStrike,
                &mut effects,
                &mut rng,
            )
            .unwrap()
            .combat;
            assert_eq!(events, vec![expected_event]);
            assert_eq!(target.hp, 99, "{expected_event:?} floors at 1 damage");
        }
    }

    /// Regression pin for the equipment issue (#18): fighters without gear
    /// must reproduce the exact numbers of this scripted duel. Values
    /// recaptured for #128 (the hit roll moved from the agility differential
    /// to atac/apărare, so the same seed now lands the fourth strike); the
    /// pin still guards what it always did — that gear-free fighters go
    /// through no equipment code path.
    #[test]
    fn unarmed_fighters_reproduce_pre_equipment_numbers() {
        let mut effects = ActiveEffects::default();
        let mut a = fighter();
        let mut b = FighterState::new(attrs(2, 3, 4, 6));
        assert_eq!(
            (a.damage_bonus, a.armor),
            (0, 0),
            "new fighters carry no gear"
        );
        let mut rng = ChaCha8Rng::seed_from_u64(12);
        let script = [
            CombatAction::QuickStrike,
            CombatAction::HeavyStrike,
            CombatAction::Block,
            CombatAction::QuickStrike,
            CombatAction::Rest,
            CombatAction::HeavyStrike,
        ];
        let events: Vec<Vec<CombatEvent>> = script
            .iter()
            .map(|&action| {
                resolve_action(&mut a, &mut b, action, &mut effects, &mut rng)
                    .unwrap()
                    .combat
            })
            .collect();
        // #130: same scripted events/HP/RNG, intentional cost-only +4 stamina.
        assert_eq!((a.hp, a.stamina), (100, 36));
        assert_eq!((b.hp, b.stamina), (72, 50));
        assert_eq!(
            events.concat(),
            vec![
                CombatEvent::Crit { dmg: 12 },
                CombatEvent::Missed,
                CombatEvent::Guarded,
                CombatEvent::Hit { dmg: 6 },
                CombatEvent::Rested { amount: 20 },
                CombatEvent::Missed,
            ]
        );
    }

    #[test]
    fn resolution_is_deterministic_for_a_fixed_seed() {
        let script = [
            CombatAction::QuickStrike,
            CombatAction::HeavyStrike,
            CombatAction::Block,
            CombatAction::QuickStrike,
            CombatAction::Rest,
            CombatAction::HeavyStrike,
        ];
        let run = || {
            let mut effects = ActiveEffects::default();
            let mut a = fighter();
            let mut b = FighterState::new(attrs(2, 3, 4, 6));
            let mut rng = ChaCha8Rng::seed_from_u64(12);
            let events: Vec<Vec<CombatEvent>> = script
                .iter()
                .map(|&action| {
                    resolve_action(&mut a, &mut b, action, &mut effects, &mut rng)
                        .unwrap()
                        .combat
                })
                .collect();
            (a, b, events)
        };
        assert_eq!(run(), run(), "same seed, same duel");
    }

    /// #128's viable-first-fight guarantee: every level-one creation preset
    /// — unequipped, so this holds even for the starter-item-less custom
    /// path's point budget — beats the ladder's first opponent under a fixed
    /// seed with the same simple policy the review autoplay uses (quick
    /// strike, rest when out of stamina) against the real enemy AI. #149 may
    /// retune the balance constants, but it must keep this test green.
    #[test]
    fn every_level_one_preset_survives_the_first_ladder_fight_with_a_fixed_seed() {
        use crate::combat::ai::{self, AiProfile};
        use crate::creation::HeroPreset;
        use crate::roster::LADDER;

        const SURVIVABILITY_SEED: u64 = 128;
        const MAX_TURNS: usize = 80;

        let first = &LADDER[0];
        for preset in HeroPreset::ALL {
            let mut effects = ActiveEffects::default();
            let mut player = FighterState::new(preset.attributes());
            let mut enemy = FighterState::new(first.attrs);
            let profile = AiProfile {
                aggression: first.aggression,
            };
            let mut rng = ChaCha8Rng::seed_from_u64(SURVIVABILITY_SEED);
            let mut positions = DuelPositions::starting();
            let mut won = false;
            for turn in 0..MAX_TURNS {
                let action = if player.stamina < QUICK_STRIKE_COST {
                    CombatAction::Rest
                } else {
                    CombatAction::QuickStrike
                };
                let events = resolve_action_positioned(
                    &mut player,
                    &mut enemy,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    CombatSide::Player,
                    &mut rng,
                )
                .unwrap()
                .combat;
                println!(
                    "STRIKE_TURN preset={} round={} side=Player action={action:?} events={events:?} player={player:?} enemy={enemy:?} rng_word={}",
                    preset.name(),
                    turn + 1,
                    rng.get_word_pos()
                );
                if events.contains(&CombatEvent::Defeated) {
                    println!(
                        "STRIKE_SEED preset={} seed={SURVIVABILITY_SEED} rounds={} player_hp={} player_stamina={}",
                        preset.name(),
                        turn + 1,
                        player.hp,
                        player.stamina
                    );
                    won = true;
                    break;
                }
                let action = ai::choose_action_at_separation(
                    &enemy,
                    &player,
                    &profile,
                    positions.separation(),
                    positions.retreat_space(CombatSide::Enemy),
                    &mut rng,
                );
                let events = resolve_action_positioned(
                    &mut enemy,
                    &mut player,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    CombatSide::Enemy,
                    &mut rng,
                )
                .unwrap()
                .combat;
                println!(
                    "STRIKE_TURN preset={} round={} side=Enemy action={action:?} events={events:?} player={player:?} enemy={enemy:?} rng_word={}",
                    preset.name(),
                    turn + 1,
                    rng.get_word_pos()
                );
                assert!(
                    !events.contains(&CombatEvent::Defeated),
                    "{}: a fresh level-one hero must not fall to {}",
                    preset.name(),
                    first.name
                );
            }
            assert!(
                won,
                "{}: must beat {} within {MAX_TURNS} turns (enemy hp {}, player hp {})",
                preset.name(),
                first.name,
                enemy.hp,
                player.hp
            );
            assert!(player.hp > 0, "{}: survives the win", preset.name());
        }
    }

    #[test]
    fn effect_restricted_movement_is_rejected_without_advancing_or_spending() {
        use crate::combat::effects::{ActionRestriction, Duration, EffectDefinition, EffectId};

        for action in [
            CombatAction::StepBack,
            CombatAction::StepForward,
            CombatAction::LeapForward,
        ] {
            let mut effects = ActiveEffects::default();
            effects
                .apply(GUARD, CombatSide::Player, CombatSide::Player)
                .unwrap();
            effects
                .apply(
                    EffectDefinition {
                        id: EffectId("fixture-movement-lock"),
                        duration: Duration::Actions(2),
                        restrictions: &[ActionRestriction::Movement],
                        ..GUARD
                    },
                    CombatSide::Enemy,
                    CombatSide::Player,
                )
                .unwrap();
            let mut actor = fighter();
            let mut target = fighter();
            let mut positions = far_positions();
            let mut rng = ChaCha8Rng::seed_from_u64(162);
            let before = (actor, target, positions, effects.clone());
            let word_position = rng.get_word_pos();
            let result = resolve_action_positioned(
                &mut actor,
                &mut target,
                action,
                DuelContext {
                    positions: &mut positions,
                    effects: &mut effects,
                },
                CombatSide::Player,
                &mut rng,
            );
            assert!(
                result.is_err(),
                "{action:?} must reject an active movement restriction"
            );
            assert_eq!(
                (actor, target, positions, effects),
                before,
                "restriction rejection cannot mutate the duel or advance Guard/effect duration"
            );
            assert_eq!(rng.get_word_pos(), word_position);
        }
    }

    #[test]
    fn effect_restriction_gate_covers_only_its_action_class_and_acting_side() {
        use crate::combat::effects::{ActionRestriction, Duration, EffectDefinition, EffectId};
        use CombatAction::*;
        let actions = [
            QuickStrike,
            NormalStrike,
            HeavyStrike,
            Block,
            Rest,
            StepForward,
            StepBack,
            LeapForward,
            Batjocura,
        ];
        for side in [CombatSide::Player, CombatSide::Enemy] {
            for restricted_side in [CombatSide::Player, CombatSide::Enemy] {
                for restriction in [
                    ActionRestriction::Movement,
                    ActionRestriction::Strikes,
                    ActionRestriction::Taunts,
                ] {
                    for action in actions {
                        let mut effects = ActiveEffects::default();
                        effects.apply(GUARD, side, side).unwrap();
                        let definition = EffectDefinition {
                            id: EffectId("fixture-action-lock"),
                            duration: Duration::Actions(2),
                            restrictions: match restriction {
                                ActionRestriction::Movement => &[ActionRestriction::Movement],
                                ActionRestriction::Strikes => &[ActionRestriction::Strikes],
                                ActionRestriction::Taunts => &[ActionRestriction::Taunts],
                                ActionRestriction::Spells => &[ActionRestriction::Spells],
                            },
                            ..GUARD
                        };
                        effects
                            .apply(definition, restricted_side, restricted_side)
                            .unwrap();
                        let mut actor = fighter();
                        let mut target = fighter();
                        let mut positions = far_positions();
                        let mut rng = ChaCha8Rng::seed_from_u64(162);
                        let expected_next = rng.clone().random_range(0..100u32);
                        let word_position = rng.get_word_pos();
                        let before = (actor, target, positions, effects.clone());
                        let restricted = side == restricted_side
                            && match restriction {
                                ActionRestriction::Movement => {
                                    matches!(action, StepForward | StepBack | LeapForward)
                                }
                                ActionRestriction::Strikes => {
                                    matches!(action, QuickStrike | NormalStrike | HeavyStrike)
                                }
                                ActionRestriction::Taunts => matches!(action, Batjocura),
                                ActionRestriction::Spells => matches!(action, Cast(_)),
                            };
                        let result = resolve_action_positioned(
                            &mut actor,
                            &mut target,
                            action,
                            DuelContext {
                                positions: &mut positions,
                                effects: &mut effects,
                            },
                            side,
                            &mut rng,
                        );
                        if restricted {
                            assert_eq!(
                                result,
                                Err(ActionError::Effect(EffectError::ActionRestricted(
                                    restriction
                                ))),
                                "{side:?}/{restricted_side:?}/{restriction:?}/{action:?}"
                            );
                            assert_eq!((actor, target, positions, effects), before);
                            assert_eq!(rng.get_word_pos(), word_position);
                            assert_eq!(rng.random_range(0..100u32), expected_next);
                        } else {
                            assert!(
                                result.is_ok(),
                                "an unrelated effect must not reject {side:?}/{restricted_side:?}/{restriction:?}/{action:?}"
                            );
                            if side != restricted_side {
                                assert_eq!(
                                    effects
                                        .on(restricted_side)
                                        .find(|effect| effect.definition.id == definition.id)
                                        .unwrap()
                                        .remaining,
                                    Duration::Actions(2),
                                    "opponent boundaries do not tick the restricted side"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn guard_immunity_rejection_preserves_duel_state_and_rng() {
        use crate::combat::effects::{Duration, EffectDefinition, EffectId};

        let mut effects = ActiveEffects::default();
        effects
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        effects
            .apply(
                EffectDefinition {
                    id: EffectId("fixture-guard-immunity"),
                    duration: Duration::Actions(2),
                    grants_immunity: &[GUARD_ID],
                    ..GUARD
                },
                CombatSide::Enemy,
                CombatSide::Player,
            )
            .unwrap();
        let mut actor = fighter();
        actor.hp = 23;
        actor.stamina = 17;
        actor.damage_bonus = 3;
        let mut target = fighter();
        target.hp = 19;
        target.stamina = 8;
        target.armor = 2;
        let mut positions = far_positions();
        let mut rng = ChaCha8Rng::seed_from_u64(161);
        let before = (actor, target, positions, effects.clone());
        let mut untouched_rng = rng.clone();
        let word_position = rng.get_word_pos();

        let result = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::Block,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            CombatSide::Player,
            &mut rng,
        );
        assert_eq!(
            result,
            Err(ActionError::Effect(EffectError::Immune {
                effect: GUARD_ID,
                granted_by: super::super::effects::InstanceId(2)
            }))
        );
        assert_eq!(
            (actor, target, positions, effects),
            before,
            "rejection cannot spend pools, move fighters, refresh Guard or advance durations"
        );
        assert_eq!(
            rng.get_word_pos(),
            word_position,
            "rejection consumes no RNG words"
        );
        assert_eq!(rng.random_range(0..100), untouched_rng.random_range(0..100));
    }

    /// Frozen before the #161 ownership migration: includes existing Guard
    /// on both sides, rejected stamina/reach attempts, renewal and movement.
    #[test]
    fn legacy_guard_seeded_trace_contract() {
        let mut effects = ActiveEffects::default();
        use std::fmt::Write as _;
        let mut player = fighter();
        let mut enemy = fighter();
        player.stamina = 3;
        player.armor = 3;
        enemy.armor = 2;
        effects
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        effects
            .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        let mut positions = DuelPositions::starting();
        let mut rng = ChaCha8Rng::seed_from_u64(161);
        let mut trace = String::new();
        for (index, action) in [
            CombatAction::QuickStrike,
            CombatAction::QuickStrike,
            CombatAction::Block,
            CombatAction::HeavyStrike,
            CombatAction::Rest,
            CombatAction::Block,
            CombatAction::StepBack,
            CombatAction::LeapForward,
            CombatAction::NormalStrike,
            CombatAction::Rest,
            CombatAction::Block,
            CombatAction::StepBack,
            CombatAction::NormalStrike,
            CombatAction::HeavyStrike,
            CombatAction::HeavyStrike,
            CombatAction::Block,
        ]
        .into_iter()
        .enumerate()
        {
            if index == 2 {
                player.stamina = 0;
            }
            if index == 12 {
                positions = far_positions();
                player.stamina = 9;
            }
            if index == 14 {
                player.stamina = 0;
            }
            let side = if index % 2 == 0 {
                CombatSide::Player
            } else {
                CombatSide::Enemy
            };
            let events = if side == CombatSide::Player {
                resolve_action_positioned(
                    &mut player,
                    &mut enemy,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    side,
                    &mut rng,
                )
                .unwrap()
                .combat
            } else {
                resolve_action_positioned(
                    &mut enemy,
                    &mut player,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    side,
                    &mut rng,
                )
                .unwrap()
                .combat
            };
            writeln!(
                trace,
                "{index}:{side:?}:{action:?}:{events:?}|p={}/{}/{}|e={}/{}/{}|x={},{}",
                player.hp,
                player.stamina,
                effects.contains(CombatSide::Player, GUARD_ID),
                enemy.hp,
                enemy.stamina,
                effects.contains(CombatSide::Enemy, GUARD_ID),
                positions.player_x,
                positions.enemy_x
            )
            .unwrap();
        }
        writeln!(trace, "next-roll={}", rng.random_range(0..100)).unwrap();
        const BEFORE_EFFECTS: &str = r#"0:Player:QuickStrike:[OutOfStamina]|p=100/3/true|e=100/55/true|x=-30,110
1:Enemy:QuickStrike:[Blocked { dmg: 1 }]|p=99/3/true|e=100/50/false|x=-30,110
2:Player:Block:[Guarded]|p=99/0/true|e=100/50/false|x=-30,110
3:Enemy:HeavyStrike:[Missed]|p=99/0/true|e=100/35/false|x=-30,110
4:Player:Rest:[Rested { amount: 20 }]|p=99/20/false|e=100/35/false|x=-30,110
5:Enemy:Block:[Guarded]|p=99/20/false|e=100/32/true|x=-30,110
6:Player:StepBack:[Moved { from: DuelPositions { player_x: -30.0, enemy_x: 110.0 }, to: DuelPositions { player_x: -150.0, enemy_x: 110.0 } }]|p=99/20/false|e=100/32/true|x=-150,110
7:Enemy:LeapForward:[Moved { from: DuelPositions { player_x: -150.0, enemy_x: 110.0 }, to: DuelPositions { player_x: -150.0, enemy_x: -10.0 } }]|p=99/20/false|e=100/32/false|x=-150,-10
8:Player:NormalStrike:[Hit { dmg: 7 }]|p=99/11/false|e=93/32/false|x=-150,-10
9:Enemy:Rest:[Rested { amount: 20 }]|p=99/11/false|e=93/52/false|x=-150,-10
10:Player:Block:[Guarded]|p=99/8/true|e=93/52/false|x=-150,-10
11:Enemy:StepBack:[Moved { from: DuelPositions { player_x: -150.0, enemy_x: -10.0 }, to: DuelPositions { player_x: -150.0, enemy_x: 110.0 } }]|p=99/8/true|e=93/52/false|x=-150,110
12:Player:NormalStrike:[OutOfReach]|p=99/9/false|e=93/52/false|x=-30,330
13:Enemy:HeavyStrike:[OutOfReach]|p=99/9/false|e=93/52/false|x=-30,330
14:Player:HeavyStrike:[OutOfStamina]|p=99/0/false|e=93/52/false|x=-30,330
15:Enemy:Block:[Guarded]|p=99/0/false|e=93/49/true|x=-30,330
next-roll=85
"#;
        // Preserve the pre-#161 literal above byte-for-byte. #130 changes
        // ONLY Quick5→7 and Heavy15→11: the enemy pays2more on line1,
        // then4less on line3. No later affordability/Rest-cap branch changes.
        // Explicit historical epoch mapping, never derived from `trace`.
        assert_eq!(
            [QUICK_STRIKE_COST, NORMAL_STRIKE_COST, HEAVY_STRIKE_COST],
            [7, 9, 11]
        );
        let mut expected = BEFORE_EFFECTS.to_owned();
        for (old, new, count) in [
            ("|e=100/50/", "|e=100/48/", 2),
            ("|e=100/35/", "|e=100/37/", 2),
            ("|e=100/32/", "|e=100/34/", 3),
            ("|e=93/32/", "|e=93/34/", 1),
            ("|e=93/52/", "|e=93/54/", 6),
            ("|e=93/49/", "|e=93/51/", 1),
        ] {
            assert_eq!(BEFORE_EFFECTS.matches(old).count(), count);
            assert!(!BEFORE_EFFECTS.contains(new));
            assert_eq!(expected.matches(old).count(), count);
            expected = expected.replace(old, new);
            assert!(!expected.contains(old));
            assert_eq!(expected.matches(new).count(), count);
        }
        // Full bytes still pin ALL HP/events/Guard/positions and next-roll85,
        // as well as every explicit new pool value. No fields are filtered.
        assert_eq!(trace.as_bytes(), expected.as_bytes());
    }

    #[test]
    fn legacy_guard_clamped_movement_and_zero_rest_still_cancel() {
        let mut effects = ActiveEffects::default();
        for action in [CombatAction::StepBack, CombatAction::Rest] {
            let mut actor = fighter();
            let mut target = fighter();
            effects
                .apply(GUARD, CombatSide::Player, CombatSide::Player)
                .unwrap();
            let mut positions = DuelPositions::starting();
            positions.player_x = ARENA_BOUNDS.min_x;
            let mut rng = ChaCha8Rng::seed_from_u64(161);
            let mut untouched_rng = rng.clone();
            resolve_action_positioned(
                &mut actor,
                &mut target,
                action,
                DuelContext {
                    positions: &mut positions,
                    effects: &mut effects,
                },
                CombatSide::Player,
                &mut rng,
            )
            .unwrap();
            assert!(
                !effects.contains(CombatSide::Player, GUARD_ID),
                "{action:?} still counts even without movement/recovery"
            );
            assert_eq!(rng.random_range(0..100), untouched_rng.random_range(0..100));
        }
    }

    #[test]
    fn effective_modifiers_affect_resolution_without_rewriting_base_stats() {
        use crate::combat::effects::{Duration, EffectDefinition, EffectId, Stat, StatModifier};
        let mut effects = ActiveEffects::default();
        effects
            .apply(
                EffectDefinition {
                    id: EffectId("fixture-damage"),
                    duration: Duration::Actions(2),
                    modifiers: &[StatModifier {
                        stat: Stat::DamageBonus,
                        amount: 4,
                    }],
                    ..GUARD
                },
                CombatSide::Player,
                CombatSide::Player,
            )
            .unwrap();
        effects
            .apply(
                EffectDefinition {
                    id: EffectId("fixture-armor"),
                    duration: Duration::Actions(2),
                    modifiers: &[StatModifier {
                        stat: Stat::Armor,
                        amount: 2,
                    }],
                    ..GUARD
                },
                CombatSide::Enemy,
                CombatSide::Enemy,
            )
            .unwrap();
        let mut actor = fighter();
        let mut target = fighter();
        let events = resolve_action(
            &mut actor,
            &mut target,
            CombatAction::NormalStrike,
            &mut effects,
            &mut rng_hit_no_crit(),
        )
        .unwrap();
        assert_eq!(events.combat, vec![CombatEvent::Hit { dmg: 13 }]);
        assert_eq!(target.hp, 87);
        assert_eq!(actor.damage_bonus, 0);
        assert_eq!(target.armor, 0);
        assert_eq!(actor.attributes, fighter().attributes);
        assert_eq!(
            effects.on(CombatSide::Player).next().unwrap().remaining,
            Duration::Actions(1)
        );
        assert_eq!(
            effects.on(CombatSide::Enemy).next().unwrap().remaining,
            Duration::Actions(2)
        );
    }

    #[test]
    fn simultaneous_effects_and_guard_have_byte_identical_seeded_traces() {
        use crate::combat::effects::{
            Duration, EffectDefinition, EffectId, StackPolicy, Stat, StatModifier,
        };
        use std::fmt::Write as _;

        fn trace(seed: u64) -> Vec<u8> {
            let buff = EffectDefinition {
                id: EffectId("fixture-buff"),
                duration: Duration::Actions(2),
                modifiers: &[StatModifier {
                    stat: Stat::DamageBonus,
                    amount: 2,
                }],
                curable: true,
                ..GUARD
            };
            let debuff = EffectDefinition {
                id: EffectId("fixture-debuff"),
                duration: Duration::Actions(3),
                stack: StackPolicy::Stack { max: 2 },
                modifiers: &[StatModifier {
                    stat: Stat::Armor,
                    amount: -1,
                }],
                curable: true,
                ..GUARD
            };
            let mut effects = ActiveEffects::default();
            effects
                .apply(buff, CombatSide::Player, CombatSide::Player)
                .unwrap();
            effects
                .apply(GUARD, CombatSide::Player, CombatSide::Player)
                .unwrap();
            effects
                .apply(debuff, CombatSide::Enemy, CombatSide::Player)
                .unwrap();
            effects
                .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
                .unwrap();
            let mut player = fighter();
            let mut enemy = fighter();
            let mut positions = DuelPositions::starting();
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            let mut trace = format!("start={effects:?}\n");
            for (index, action) in [
                CombatAction::Block,
                CombatAction::QuickStrike,
                CombatAction::NormalStrike,
                CombatAction::Block,
                CombatAction::Rest,
                CombatAction::HeavyStrike,
            ]
            .into_iter()
            .enumerate()
            {
                let side = if index % 2 == 0 {
                    CombatSide::Player
                } else {
                    CombatSide::Enemy
                };
                let (actor, target) = if side == CombatSide::Player {
                    (&mut player, &mut enemy)
                } else {
                    (&mut enemy, &mut player)
                };
                let resolution = resolve_action_positioned(
                    actor,
                    target,
                    action,
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    side,
                    &mut rng,
                )
                .unwrap();
                assert_eq!(
                    player.attributes,
                    fighter().attributes,
                    "projections never rewrite base attributes"
                );
                let next_roll = rng.clone().random_range(0..100);
                writeln!(trace, "{index}:{side:?}:{resolution:?}|p={player:?}|e={enemy:?}|effects={effects:?}|next={next_roll}").unwrap();
            }
            trace.into_bytes()
        }
        let actual = trace(161);
        assert_eq!(
            actual,
            trace(161),
            "same seed and starting effects must produce byte-identical state/event/RNG traces"
        );
        assert_ne!(
            actual,
            trace(162),
            "the trace includes actual RNG state, not a constant fixture"
        );
        println!("{}", String::from_utf8(actual).unwrap());
    }

    #[test]
    fn higher_agilitate_acts_first_and_ties_go_to_the_player() {
        let cases = [
            (3, 2, true, "faster player opens"),
            (2, 3, false, "faster enemy opens"),
            (2, 2, true, "tie goes to the player"),
        ];
        for (player_agi, enemy_agi, expected, why) in cases {
            assert_eq!(
                player_acts_first(&attrs(1, player_agi, 1, 1), &attrs(1, enemy_agi, 1, 1)),
                expected,
                "{why}"
            );
        }
    }
}
