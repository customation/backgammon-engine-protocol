# janowski-cube

Cubeful backgammon equities and cube decisions from five cubeless
probabilities.

A network that outputs win, gammon and backgammon probabilities says how a
position ends when it is played out without the doubling cube. This crate
turns those five numbers into the no-double, double/take and double/pass
equities and the cube action, for money play (with or without the Jacoby
rule) and for any match score up to 25 points.

```rust
use janowski_cube::{classify, cube_decision, Cube, CubeEfficiency, Game, MatchScore, Probabilities};

let probabilities = Probabilities::new(0.72, 0.18, 0.01, 0.04, 0.0)?;
let class = classify(&mover_checkers, &opponent_checkers)?;
let game = Game::Match(MatchScore::new(5, 3, false)?);   // 5-away 3-away
let decision = cube_decision(&probabilities, &Cube::centered(), &game, CubeEfficiency::for_class(class))?;
// decision.no_double, decision.double_take, decision.double_pass, decision.action
```

The result is "these probabilities, with Janowski cube mathematics". It is
not an engine's own cube play and is exactly as good as the probabilities
it is given.

## The model

Rick Janowski, *Take-Points in Money Games* (1993): the cubeful value of a
position lies between its dead-cube value, where the cube is never turned
again, and its live-cube value, where every double lands exactly on the
opponent's take point. One number, the cube efficiency `x`, places a
position between the two:

```
E(cubeful) = E(dead) × (1 − x) + E(live) × x
```

With `W` and `L` the average value of the games won and lost, the live
take point is `(L − 0.5) / (W + L + 0.5)`, and the live-cube equity is the
straight line through (0, −L), the take point at −1, the opponent's take
point at +1, and (1, +W).

Janowski wrote about money play. For match play the same interpolation is
carried out on match winning chances, as GNU Backgammon's manual
describes: the dead-cube chance is the six outcomes weighed by the match
equity table, and the live-cube take points come from a recursion over the
cube levels the score still allows,

```
TP(live, n) = TP(effective, n) × (1 − TP(live, 2n) of the other side)
```

ending where the cube is dead for the side taking it.

The cube efficiency is an input. `CubeEfficiency::for_class` supplies the
values GNU Backgammon uses for an evaluation with no lookahead: 0.76 with
contact, 0.6 in a bear-off, and in a race 0.6 plus 0.0025 per pip of the
player on roll, up to 0.8.

The match equity table is Kazaross-XG2.

## How it is checked

GNU Backgammon is the referee. Its 0-ply cubeful evaluation is this same
step — five network probabilities in, cubeful numbers out — so for the
same probabilities, cube, score and table the two must agree.
`tests/gnubg_referee.rs` holds them against each other on 12,076 recorded
evaluations over 232 positions: money play with and without Jacoby, every
score to 7-away 7-away and a spread out to 25-away, the Crawford game,
post-Crawford, and cubes from 1 to 16 on either side. The values agree to
single precision (worst difference 4.3e-7, which is gnubg's own float
rounding) and every cube action is the same.

Two things follow gnubg's behaviour rather than a derivation, and say so
where they are written: under the Jacoby rule a centred cube is worth at
most a plain win, and at 2-away 2-away with a centred cube not doubling is
valued as a dead cube.

## For BEP engines

With the `bep` feature the crate also fills the Backgammon Engine
Protocol's payloads from a decoded position id, a decoded match id and the
network's probabilities: `bep::position_evaluation`, `bep::cube_evaluation`
and `bep::equity_after_move`, the last of which is what a play is worth
when the opponent is left on roll with the cube as it was.
`tests/gnubg_moves_referee.rs` checks that one against 2,770 plays gnubg
ranked at 0-ply.

## Provenance

Written from Janowski's paper and the "Cubeful equities" chapter of the
GNU Backgammon manual, and tested against GNU Backgammon's output. No
part of it is translated from GNU Backgammon's source or any other
engine's. The fixtures under `tests/data` are a program's output, not its
code.

Not modelled: beavers, and matches longer than the table.

MIT. The match equity table in `data/` is © 2011 Neil Kazaross and carries
its own notice.
