// SPDX-License-Identifier: MIT
//! Match play: Janowski's interpolation carried out on match winning chances.
//!
//! Janowski's paper stops at money play. In a match the cube cannot be
//! redoubled for ever — it dies once it covers the points a side still needs
//! — and a point is not worth the same at every score, so there is no closed
//! formula. What carries over is the shape of the model:
//!
//! ```text
//! MWC(cubeful) = MWC(dead) * (1 - x) + MWC(live) * x
//! ```
//!
//! The dead-cube chance is the six outcomes weighted by what each leaves the
//! match at. The live-cube chance is a straight line through the same four
//! kinds of point as in money play — game lost, the take point of the player
//! on roll, the opponent's take point, game won — with the take points found
//! by recursion: a player who takes a double owns a cube they can turn back
//! at the opponent's take point one level up, so
//!
//! ```text
//! TP(live, n) = TP(effective, n) * (1 - TP(live, 2n) of the other side)
//! ```
//!
//! and the recursion ends at the level where the cube is dead for the taker.

use crate::met::{MatchScore, Side};
use crate::piecewise::interpolate;
use crate::{
    action_for, Cube, CubeAction, CubeDecision, CubeEfficiency, CubeError, MatchWinningChances,
    Probabilities,
};

/// What a gammon and a backgammon multiply the cube by.
const WIN_MULTIPLIERS: [u32; 3] = [1, 2, 3];

/// One match score with one set of probabilities: everything the cube
/// mathematics asks of the match equity table.
struct Model<'a> {
    probabilities: &'a Probabilities,
    score: &'a MatchScore,
}

impl Model<'_> {
    /// `side`'s winning chance in the match after `winner` wins `cube` points
    /// with no gammon.
    fn plain(&self, side: Side, winner: Side, cube: u32) -> f64 {
        self.score.after(side, winner, cube)
    }

    /// `side`'s winning chance in the match after `winner` wins the game at
    /// `cube`, with the winner's own share of gammons and backgammons.
    fn with_gammons(&self, side: Side, winner: Side, cube: u32) -> f64 {
        let split = self.probabilities.win_split(winner);
        WIN_MULTIPLIERS
            .iter()
            .zip(split)
            .map(|(multiplier, share)| share * self.score.after(side, winner, cube * multiplier))
            .sum()
    }

    fn win_probability(&self, side: Side) -> f64 {
        match side {
            Side::Mover => self.probabilities.win(),
            Side::Opponent => self.probabilities.lose(),
        }
    }

    /// The cube at `cube` can no longer do anything for `side`: winning the
    /// game at this level already wins them the match.
    fn is_dead_for(&self, side: Side, cube: u32) -> bool {
        cube >= self.score.away(side)
    }

    /// May `side` turn a cube standing at `cube.value()` to any purpose?
    fn can_double(&self, side: Side, cube: &Cube) -> bool {
        !self.score.is_crawford()
            && cube.may_be_turned_by(side)
            && !self.is_dead_for(side, cube.value())
    }

    /// `taker`'s live-cube take point, as their own winning probability, when
    /// they are doubled from `cube` to twice that.
    fn take_point(&self, taker: Side, cube: u32) -> f64 {
        let doubler = taker.other();
        let doubled = cube * 2;
        let pass = self.plain(taker, doubler, cube);
        let lose = self.with_gammons(taker, doubler, doubled);
        let (win, redouble_room) = if self.is_dead_for(taker, doubled) {
            // The taker never redoubles: the game is played out at this
            // level, gammons and all.
            (self.with_gammons(taker, taker, doubled), 1.0)
        } else {
            // The taker cashes the game by redoubling at the doubler's own
            // take point one level up.
            (self.plain(taker, taker, doubled), 1.0 - self.take_point(doubler, doubled))
        };
        if win <= lose {
            // Nothing to gain by taking at any probability.
            return 1.0;
        }
        (((pass - lose) / (win - lose)) * redouble_room).clamp(0.0, 1.0)
    }

    /// The dead-cube match winning chance of the player on roll.
    fn dead(&self, cube: u32) -> f64 {
        let p = self.probabilities.win();
        p * self.with_gammons(Side::Mover, Side::Mover, cube)
            + (1.0 - p) * self.with_gammons(Side::Mover, Side::Opponent, cube)
    }

    /// The live-cube match winning chance of the player on roll.
    fn live(&self, cube: &Cube) -> f64 {
        let value = cube.value();
        let mover_can = self.can_double(Side::Mover, cube);
        let opponent_can = self.can_double(Side::Opponent, cube);
        if !mover_can && !opponent_can {
            return self.dead(value);
        }
        // Either side may double, and the first double ends the cube's life
        // for both: 2-away 2-away with the cube in the middle. There is no
        // later double to make at a take point, which is the whole of what
        // the live cube adds, and GNU Backgammon values not doubling here as
        // the dead cube. So does this.
        if mover_can
            && opponent_can
            && self.is_dead_for(Side::Mover, value * 2)
            && self.is_dead_for(Side::Opponent, value * 2)
        {
            return self.dead(value);
        }
        let mut line = Vec::with_capacity(4);
        line.push((0.0, self.with_gammons(Side::Mover, Side::Opponent, value)));
        if opponent_can {
            line.push((
                self.take_point(Side::Mover, value),
                self.plain(Side::Mover, Side::Opponent, value),
            ));
        }
        if mover_can {
            line.push((
                1.0 - self.take_point(Side::Opponent, value),
                self.plain(Side::Mover, Side::Mover, value),
            ));
        }
        line.push((1.0, self.with_gammons(Side::Mover, Side::Mover, value)));
        interpolate(&line, self.win_probability(Side::Mover))
    }

    fn cubeful(&self, cube: &Cube, efficiency: CubeEfficiency) -> f64 {
        let x = efficiency.value();
        self.dead(cube.value()) * (1.0 - x) + self.live(cube) * x
    }
}

pub(crate) fn decision(
    probabilities: &Probabilities,
    cube: &Cube,
    score: &MatchScore,
    efficiency: CubeEfficiency,
) -> Result<CubeDecision, CubeError> {
    if score.is_crawford() && cube.value() != 1 {
        return Err(CubeError::TurnedCubeInCrawfordGame { value: cube.value() });
    }
    let model = Model { probabilities, score };
    let value = cube.value();

    let chances = MatchWinningChances {
        cubeless: model.dead(value),
        no_double: model.cubeful(cube, efficiency),
        double_take: model.cubeful(&cube.doubled_and_taken(), efficiency),
        double_pass: model.plain(Side::Mover, Side::Mover, value),
    };

    // Onto the money scale: winning the cube as it stands is +1, losing it -1.
    let lose = model.plain(Side::Mover, Side::Opponent, value);
    let span = chances.double_pass - lose;
    let normalise = |chance: f64| 2.0 * (chance - lose) / span - 1.0;
    let (no_double, double_take, double_pass) = (
        normalise(chances.no_double),
        normalise(chances.double_take),
        normalise(chances.double_pass),
    );

    let action = if !cube.may_be_turned_by(Side::Mover) {
        CubeAction::NotAvailable
    } else if score.is_crawford() || model.is_dead_for(Side::Mover, value) {
        CubeAction::DeadCube
    } else {
        action_for(no_double, double_take, double_pass)
    };

    Ok(CubeDecision {
        cubeless: normalise(chances.cubeless),
        no_double,
        double_take,
        double_pass,
        action,
        match_winning_chances: Some(chances),
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        cube_decision, Cube, CubeAction, CubeEfficiency, CubeError, CubeOwner, Game, MatchScore,
        Probabilities,
    };

    fn decide(away: (u32, u32), crawford: bool, cube: Cube) -> Result<crate::CubeDecision, CubeError> {
        let probabilities = Probabilities::new(0.6, 0.15, 0.01, 0.1, 0.005).expect("probabilities");
        let score = MatchScore::new(away.0, away.1, crawford).expect("a score");
        let efficiency = CubeEfficiency::new(0.76).expect("an efficiency");
        cube_decision(&probabilities, &cube, &Game::Match(score), efficiency)
    }

    #[test]
    fn the_crawford_game_has_a_dead_cube() {
        let decision = decide((1, 4), true, Cube::centered()).expect("a decision");
        assert_eq!(decision.action, CubeAction::DeadCube);
        assert!((decision.no_double - decision.cubeless).abs() < 1e-12);
    }

    #[test]
    fn a_turned_cube_in_the_crawford_game_is_refused() {
        let cube = Cube::new(2, CubeOwner::Mover).expect("a cube");
        assert!(matches!(decide((1, 4), true, cube), Err(CubeError::TurnedCubeInCrawfordGame { .. })));
    }

    #[test]
    fn a_cube_that_already_wins_the_match_is_dead() {
        let cube = Cube::new(4, CubeOwner::Mover).expect("a cube");
        let decision = decide((3, 7), false, cube).expect("a decision");
        assert_eq!(decision.action, CubeAction::DeadCube);
    }

    #[test]
    fn the_opponents_cube_cannot_be_turned() {
        let cube = Cube::new(2, CubeOwner::Opponent).expect("a cube");
        let decision = decide((7, 7), false, cube).expect("a decision");
        assert_eq!(decision.action, CubeAction::NotAvailable);
    }

    #[test]
    fn passing_a_double_is_minus_one_on_the_money_scale() {
        let decision = decide((7, 5), false, Cube::centered()).expect("a decision");
        assert!((decision.double_pass - 1.0).abs() < 1e-12);
        let chances = decision.match_winning_chances.expect("match play reports chances");
        assert!(chances.no_double > 0.0 && chances.no_double < 1.0);
    }

    #[test]
    fn the_trailer_doubles_at_once_after_the_crawford_game() {
        // Needing more than one point against a leader one away, the trailer
        // has nothing to lose by doubling.
        let decision = decide((3, 1), false, Cube::centered()).expect("a decision");
        assert!(decision.action.is_double(), "{:?}", decision.action);
    }
}
