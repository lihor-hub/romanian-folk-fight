# Batjocură (#170)

Batjocură is the tenth registered combat action, in the existing **Special**
category. Its full cost is **5 stamina**, below Quick's7; it is legal at any
position in a live duel. It neither moves fighters nor deals damage, cancels
Guard, stuns, changes maxima, or alters saved data.

## One authoritative transaction

The resolver checks actor restrictions first, then rejects non-live fighters
(HP <=0), then checks affordability and **both** possible applications:
opponent first, actor second. `ActiveEffects::validate_application` is read-only
and is also used by `apply`. Immunity, definition/binding errors and exhausted
application order on **either** possible recipient make the whole action
unavailable before spending or sampling—even if the other branch could succeed.
That conservative rule intentionally applies to future immunity definitions.

A valid action samples the existing `random_range(0..100)` once. The chance is
the existing `min(5 + 3*carisma,60)` hook, not an opposed charisma check. A local
input copy caps charisma at the mathematically derived saturation point19 so
huge effective u32 values cannot overflow that hook's legacy integer math.
Neither global stats nor base/effective attributes are rewritten.

Success applies the penalty to the opponent; failure applies it to the actor.
Both pay5 and complete one ordinary actor boundary. The events `Taunted` and
`TauntBackfired` identify the acting `source`, actual affected `target`, positive
`hit_penalty`20pp, probability and sampled roll. On backfire source == target.

All rejected taunts are inert: owner state/bindings/order, RNG, pools, positions,
turn, messages, factual/diagnostic logs and presentation are unchanged. Existing
insufficient-stamina/out-of-reach **strike** turn-passing behavior is unchanged.

## Canonical next-completed-owner-action effect

`taunt-hit-penalty` is a reserved canonical `Refresh`, `Actions(1)`, `FightLocal`
effect with `Stat::HitChance` flat **−20 percentage points**. Apply that delta
**after** the old40..95 strike clamp, then clamp0..100. Thus40→20,70→50 and95→75;
no-effect chances remain unchanged. The penalty does not alter charisma chance.

The existing owner watermark protects both **new and renewed backfire during
its current taunt**. The next accepted completed action of that affected fighter
uses/consumes the effect, including Block, Rest, Shove, movement and Taunt. A
backfire on that next Taunt refreshes it again and survives that boundary.
Opponent actions, idle/pause, and rejected taunts/shoves/restricted actions do not
expire it. Unrelated target effects/Guard do not tick or cancel; the actor still
has its ordinary boundary.

The summary is **Batjocorit · 1 acțiune**, with the existing `debuff` font-fallback
minus **−** (literal ASCII `-` in the adapter). `curable:true` is metadata only:
there is no new cure control or feature. Restrictions use the semantic `Taunts`
class, not a UI category or stun.

The trusted catalog contains Guard and this effect, but the production
persistence allow-list stays empty. FightLocal capture/restore and forged
same-ID persistent/alternate definitions are rejected. No save/schema feature
is introduced; ingress retains its existing empty-capacity rejection precedence.

## AI and presentation

A fighter with effective charisma >=10 and enough stamina for Taunt but no
resource-affordable strike (currently stamina5/6) deterministically chooses it
before the below-Quick Rest branch. Restricted/unavailable application falls
back to exactly one Rest without a reroll or extra chooser RNG. Other weights,
kill priorities and Shove behavior are unchanged.

Two appended announcer pools cycle using the existing last-index state, as
Shoved already does. All13 historical random pools retain their policy and
indices; Shoved retains its actual index8 and cycle. New keys append at14/15.
Native probability checks compare a clone advanced by the **same sample**, not
an assumed raw-word delta; announcer composition adds no combat RNG sample.

Reuse Whoosh audio, the existing actor Attack gesture **without** lunge/footwork,
and neutral existing particles at the actual affected fighter. Neither outcome
has Hurt, damage numbers, hit-stop, flash, shake or displacement.

The action pictogram `batjocura.png` is a **byte-identical borrowed Block icon**,
truthfully credited/generated/manifested; it is not unique taunt art, Guard
semantics, or human-approved new art. There is no `debuff.png`: that proposed
pre-edit asset assumption was corrected before implementation. The label,
Special membership, cost/chance and canonical negative summary convey meaning.

## Generic layout and verification boundaries

The existing registry, grouping, layout/fitter, scroll and focus recovery render
all10 actions/5 categories. No hidden action, new production layout branch or
font shrink is used. Nominal desktop content is610px:
`10*46 + 5*14 + 4*8 + 48`; only a genuinely sufficient safe interval may show that
whole height. Smaller safe intervals retain scrolling and44px true-clipped
keyboard targets; unsupported sub44px/collapsed intervals are not called usable.

The registered accessible scenario retains normal→130→162→169 assertions and
captures strictly FIRST, with only explicit10/5/target-count registration pins
updated. Its LAST phone continuation releases169's real pending enemy reply,
holds the existing clock after quiescence, and uses real keyboard Special and
Batjocură at unchanged seed20/Voinicul. Either actual outcome must yield the
canonical correct-recipient negative summary. FIRST accepted core state is
frozen across UI-layout readiness, eight held frames and captures; raw chronology
is recorded before gates and flushed on errors. No new bridge field, state/RNG
reset, harness, workflow or AdvanceTime repair is introduced.

Native tests own exact pools/expiry/one-sample and after-normal-intro production
Combat/Arena/Announcer evidence. Browser facts own actual/staged motion, existing
RNG/owner/turn/summary and geometry; PNGs require independent human inspection.
Neither native CPU glyph/clip evidence nor non-strict screenshot success accepts
a raster baseline or grants overall #143/HUD visual approval. Known baseline
mismatches remain explicit; no rebaseline is part of this change.
