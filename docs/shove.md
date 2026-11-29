# Îmbrâncire (#169)

## Rules and ownership

`CombatAction::Imbrancire` / descriptor and pictogram ID `imbrancire` is a defensive shove, registered after Block in **Defense**. Its gameplay restriction is **Movement**, independently of its UI category. A target's movement lock is not immunity to forced displacement.

- Cost **8 stamina**, reach **140 world units**, requested displacement **110 world units** away from the actor.
- The resolver makes exactly one `DuelPositions::displace_target` request. Only the target moves; arena clamps/no-crossing remain authoritative. Both partial and zero displacement are accepted.
- Always lands: no hit/critical roll, combat RNG draw, HP damage, target stamina damage, or invented wall penalty.
- Restriction → reach → stamina validation occurs before mutation. Rejected shove attempts do not spend, advance the turn/effect owner, write messages, or start presentation. `ActionError` retains the original effect error; legacy unaffordable strikes still pass their turn.
- Acceptance spends8, emits `Shoved { source, target, from, to }` with actual snapshots, cancels only the target's canonical Guard through the effect owner (`Cancelled`), then advances the actor's action boundary once. At a wall, zero displacement still spends/cancels/advances. Other target effects/durations are untouched.

AI uses shove only when legal/close, its **own** retreat space is exhausted, stamina is **8** (below Normal9 but not below Quick7), and the target is outside the existing kill range. This deterministic branch follows below-Quick Rest and precedes the existing hurt fallback. Weights and the selected-restriction → one-Rest fallback remain unchanged.

Presentation consumes authoritative snapshots: actor Attack, target existing StepBack/FootworkStep, Whoosh and neutral particles. The typed Shoved announcer pool cycles without a combat RNG draw using its existing last index; every other pool retains its original random selection/draw path. It adds no gameplay positions, displacement timer, damage number, hit-stop, flash, shake, new art or persistence schema. The pictogram is a byte-identical step-forward alias. The log reports actual distance, including fractions, and explicitly reports a wall stopping displacement.

## Desktop fit

The nine 44px rows retain their registry-derived nominal **542px** panel height, fonts, headers, group gaps, embroidered padding and **85%** cap. One inner `Scrollable`/`Overflow::scroll_y` viewport reuses the existing wheel/touch and keyboard-focus scroll systems. Panel padding is not treated as visible scrolling content.

The fit reads live overlapping status bottoms plus8px, and the stage bottom minus16px. It subtracts horizontally overlapping log/fighter rectangles with8px clearance and chooses the largest remaining vertical interval; exact ties prefer the lower interval/existing bottom anchor. Fighter obstacles conservatively union authoritative destination/rest and current rendered footprints using the existing world→screen projection. These are read-only layout measurements, not another position authority. Panel placement does not depend on its own prior placement.

At800px, when room is available, the natural542px panel remains bottom-anchored16px. At600px it scrolls; a left-wall fighter can require placement **above** that fighter rather than below every obstacle. CPU production-layout tests exercise center, both walls, both shove-direction endpoint/current-transform fixtures, a current-left footprint union, grown live left effects, all nine actual keyboard targets and wheel scrolling at600/800. They check actual `CalculatedClip` containment,44px targets, order and stage/status/log/fighter nonoverlap. CPU layout is not raster acceptance.

**Limits:** a free interval must accommodate at least one44px row plus the existing48px total panel inset. Very short/narrow desktop stages may have no usable interval; no negative size, hidden action registry, modal, new responsive fallback or blanket tiny-window support is claimed. Existing phone disclosure remains separate. #143 visual acceptance is not implied.

## Verification split

Pure rules and real native ECS prove exact spending/HP invariance, both sides/clamps, effect-owner boundaries, atomic rejection, RNG and normal/reduced motion timing. The existing accessible browser journey preserves its original normal captures/assertions and strict #130/#162 proofs first. Only its final phone proof performs three real Rest actions/ordinary enemy replies, uses the real Settings keyboard reduced-motion toggle, and captures before/after in that same reduced-motion session.

That final browser proof reads existing actual root TransformX and staged worldX, not fighter-region pixel proxies. It is a **reduced-motion endpoint/held reply** proof, not a normal450ms browser tween proof. The bridge does not expose HP/stamina or timer elapsed resources: exact pools and canonical450/500ms held timers are native evidence; the browser supplies cost text8, owner/RNG/turn/busy/motion facts and legible pool PNGs for human review. No new telemetry/setter or AdvanceTime semantics are introduced. New PNGs are not automatically accepted baselines; actual normal baseline deltas must be reported for review.

The stale broad duel test's two chooser adapters now supply real separation and correct-side retreat geometry, matching production. Its original500 seeds,500-round bound and both win/loss guarantees remain intact; the repair changes no production AI. Before/after seed2 diagnostics and the separate two-call diff accompany the review packet, distinct from #130's merged cost tuning.
