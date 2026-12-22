// SPDX-License-Identifier: MIT
//! Cubeful equities and cube decisions from cubeless probabilities.
//!
//! A backgammon network that outputs the five outcome probabilities says how
//! a position ends if it is played out without the doubling cube. This crate
//! turns those five numbers into what the position is worth WITH the cube —
//! the no-double, double/take and double/pass equities — for money play and
//! for any match score, and says what the cube action is.
//!
//! The mathematics is Rick Janowski's ("Take-Points in Money Games", 1993):
//! the cubeful value lies between the dead-cube value, where the cube is never
//! turned again, and the live-cube value, where every double is made exactly
//! at the opponent's take point, and a single number — the cube efficiency
//! `x` — says how far towards the live end a position sits:
//!
//! ```text
//! E(cubeful) = E(dead) * (1 - x) + E(live) * x
//! ```
//!
//! Janowski wrote about money play only. For match play this crate uses the
//! generalisation GNU Backgammon's manual describes: the same interpolation
//! carried out on match winning chances, with the live-cube take points found
//! by recursion over the cube levels a match still allows.
//!
//! Nothing here is an engine's own cube play. The result is "these
//! probabilities, with Janowski cube mathematics", and it is exactly as good
//! as the probabilities it is given.
//!
//! Everything is seen from the player on roll.

#[cfg(feature = "bep")]
pub mod bep;
pub mod efficiency;
mod kazaross_xg2;
mod match_play;
pub mod met;
mod money;
mod piecewise;

use std::fmt;

pub use efficiency::{classify, CubeEfficiency, PositionClass};
pub use met::{MatchScore, Side};

/// The five cubeless outcome probabilities, from the player on roll.
///
/// Nested, as backgammon engines report them: `win_gammon` counts every
/// gammon INCLUDING backgammons, and `win` counts every win.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probabilities {
    win: f64,
    win_gammon: f64,
    win_backgammon: f64,
    lose_gammon: f64,
    lose_backgammon: f64,
}

impl Probabilities {
    /// Refuses anything that is not a probability. A network's five outputs
    /// are produced independently, so they can break the nesting by a hair —
    /// more gammons than wins in a position that is almost lost. That is
    /// repaired here, the way every engine repairs its own outputs, by
    /// capping each narrower outcome at the wider one that contains it; the
    /// accessors return the repaired values.
    pub fn new(
        win: f64,
        win_gammon: f64,
        win_backgammon: f64,
        lose_gammon: f64,
        lose_backgammon: f64,
    ) -> Result<Self, CubeError> {
        let named = [
            ("win", win),
            ("win_gammon", win_gammon),
            ("win_backgammon", win_backgammon),
            ("lose_gammon", lose_gammon),
            ("lose_backgammon", lose_backgammon),
        ];
        for (name, value) in named {
            if !(0.0..=1.0).contains(&value) {
                return Err(CubeError::NotAProbability { name, value });
            }
        }
        let win_gammon = win_gammon.min(win);
        let win_backgammon = win_backgammon.min(win_gammon);
        let lose_gammon = lose_gammon.min(1.0 - win);
        let lose_backgammon = lose_backgammon.min(lose_gammon);
        Ok(Self { win, win_gammon, win_backgammon, lose_gammon, lose_backgammon })
    }

    pub fn win(&self) -> f64 {
        self.win
    }
    pub fn win_gammon(&self) -> f64 {
        self.win_gammon
    }
    pub fn win_backgammon(&self) -> f64 {
        self.win_backgammon
    }
    pub fn lose(&self) -> f64 {
        1.0 - self.win
    }
    pub fn lose_gammon(&self) -> f64 {
        self.lose_gammon
    }
    pub fn lose_backgammon(&self) -> f64 {
        self.lose_backgammon
    }

    /// The cubeless money equity: every game played to the end for one point,
    /// gammons double, backgammons triple.
    pub fn cubeless_equity(&self) -> f64 {
        2.0 * self.win - 1.0 + (self.win_gammon - self.lose_gammon)
            + (self.win_backgammon - self.lose_backgammon)
    }

    /// How `side`'s wins divide into plain wins, gammons and backgammons.
    /// A side that never wins is given plain wins: the split of nothing has
    /// no value, and it is multiplied by a zero probability wherever it is
    /// used.
    pub(crate) fn win_split(&self, side: Side) -> [f64; 3] {
        let (all, gammon, backgammon) = match side {
            Side::Mover => (self.win, self.win_gammon, self.win_backgammon),
            Side::Opponent => (self.lose(), self.lose_gammon, self.lose_backgammon),
        };
        if all <= 0.0 {
            return [1.0, 0.0, 0.0];
        }
        [(all - gammon) / all, (gammon - backgammon) / all, backgammon / all]
    }
}

/// Who may turn the cube next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CubeOwner {
    Centered,
    Mover,
    Opponent,
}

/// The doubling cube as it stands before the player on roll acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cube {
    value: u32,
    owner: CubeOwner,
}

/// The highest cube this crate works with. A real cube stops at 64; the
/// headroom is for the double/take branch of a decision on a 64-cube.
const MAX_CUBE_VALUE: u32 = 1 << 12;

impl Cube {
    pub fn new(value: u32, owner: CubeOwner) -> Result<Self, CubeError> {
        if !value.is_power_of_two() || value > MAX_CUBE_VALUE {
            return Err(CubeError::BadCubeValue { value });
        }
        Ok(Self { value, owner })
    }

    pub fn centered() -> Self {
        Self { value: 1, owner: CubeOwner::Centered }
    }

    pub fn value(&self) -> u32 {
        self.value
    }

    pub fn owner(&self) -> CubeOwner {
        self.owner
    }

    /// The cube after the player on roll doubles and the opponent takes.
    pub(crate) fn doubled_and_taken(&self) -> Cube {
        Cube { value: self.value * 2, owner: CubeOwner::Opponent }
    }

    pub(crate) fn may_be_turned_by(&self, side: Side) -> bool {
        matches!(
            (self.owner, side),
            (CubeOwner::Centered, _)
                | (CubeOwner::Mover, Side::Mover)
                | (CubeOwner::Opponent, Side::Opponent)
        )
    }
}

/// What is being played for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    /// Money play. Under the Jacoby rule gammons and backgammons count only
    /// once the cube has been turned.
    Money { jacoby: bool },
    Match(MatchScore),
}

/// What the opponent does if doubled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    Take,
    Pass,
}

/// The cube action for the player on roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CubeAction {
    /// The player on roll may not double: the opponent holds the cube.
    NotAvailable,
    /// The cube is within reach of the player on roll but turning it can
    /// gain nothing: this is the Crawford game, or the cube already covers
    /// every point they need.
    DeadCube,
    NoDouble,
    /// Playing on for a gammon is worth more than cashing.
    TooGoodToDouble(Response),
    Double(Response),
}

impl CubeAction {
    pub fn is_double(&self) -> bool {
        matches!(self, CubeAction::Double(_))
    }

    pub fn is_too_good(&self) -> bool {
        matches!(self, CubeAction::TooGoodToDouble(_))
    }
}

/// A cube decision. The three equities are from the player on roll, in money
/// units of the cube as it stands: double/pass is +1 by definition, and match
/// play is normalised onto the same scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubeDecision {
    /// The value with the cube taken out of play where it stands: every game
    /// played to the end at the present stake. In money play this is the
    /// cubeless equity; in match play it is the same six outcomes weighed by
    /// the score.
    pub cubeless: f64,
    pub no_double: f64,
    pub double_take: f64,
    pub double_pass: f64,
    pub action: CubeAction,
    /// The match winning chances behind the three equities; `None` in money
    /// play.
    pub match_winning_chances: Option<MatchWinningChances>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchWinningChances {
    pub cubeless: f64,
    pub no_double: f64,
    pub double_take: f64,
    pub double_pass: f64,
}

impl CubeDecision {
    /// What the position is worth to the player on roll when the cube is
    /// handled correctly from here on — the cubeful equity of the position.
    pub fn cubeful_equity(&self) -> f64 {
        match self.action {
            CubeAction::Double(Response::Take) => self.double_take,
            CubeAction::Double(Response::Pass) => self.double_pass,
            CubeAction::NotAvailable
            | CubeAction::DeadCube
            | CubeAction::NoDouble
            | CubeAction::TooGoodToDouble(_) => self.no_double,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CubeError {
    NotAProbability { name: &'static str, value: f64 },
    BadCubeValue { value: u32 },
    BadEfficiency { value: f64 },
    ScoreOutsideTable { away: u32 },
    CrawfordWithoutLeader { mover_away: u32, opponent_away: u32 },
    TurnedCubeInCrawfordGame { value: u32 },
    BadBoard { reason: &'static str },
}

impl fmt::Display for CubeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CubeError::NotAProbability { name, value } => {
                write!(f, "{name} is {value}, which is not a probability")
            }
            CubeError::BadCubeValue { value } => {
                write!(f, "cube value {value} is not a power of two up to {MAX_CUBE_VALUE}")
            }
            CubeError::BadEfficiency { value } => {
                write!(f, "cube efficiency {value} is not between 0 and 1")
            }
            CubeError::ScoreOutsideTable { away } => write!(
                f,
                "a side needing {away} points is outside the match equity table (1 to {})",
                met::TABLE_LENGTH
            ),
            CubeError::CrawfordWithoutLeader { mover_away, opponent_away } => write!(
                f,
                "{mover_away}-away {opponent_away}-away cannot be the Crawford game: neither side needs one point"
            ),
            CubeError::TurnedCubeInCrawfordGame { value } => {
                write!(f, "the cube is on {value} in the Crawford game, where it cannot be turned")
            }
            CubeError::BadBoard { reason } => write!(f, "not a backgammon position: {reason}"),
        }
    }
}

impl std::error::Error for CubeError {}

/// The cube decision for the player on roll.
pub fn cube_decision(
    probabilities: &Probabilities,
    cube: &Cube,
    game: &Game,
    efficiency: CubeEfficiency,
) -> Result<CubeDecision, CubeError> {
    match game {
        Game::Money { jacoby } => Ok(money::decision(probabilities, cube, *jacoby, efficiency)),
        Game::Match(score) => match_play::decision(probabilities, cube, score, efficiency),
    }
}

/// Shared by money and match play: the action that three equities imply, for
/// a player who is allowed to double and has something to gain by it.
pub(crate) fn action_for(no_double: f64, double_take: f64, double_pass: f64) -> CubeAction {
    let response = if double_take <= double_pass { Response::Take } else { Response::Pass };
    if no_double > double_pass {
        // Cashing is worth less than playing on, whatever the opponent
        // would do with a double.
        CubeAction::TooGoodToDouble(response)
    } else if double_take >= no_double {
        CubeAction::Double(response)
    } else {
        CubeAction::NoDouble
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_outside_zero_to_one_is_refused() {
        assert!(matches!(
            Probabilities::new(1.2, 0.0, 0.0, 0.0, 0.0),
            Err(CubeError::NotAProbability { name: "win", .. })
        ));
        assert!(matches!(
            Probabilities::new(0.5, f64::NAN, 0.0, 0.0, 0.0),
            Err(CubeError::NotAProbability { name: "win_gammon", .. })
        ));
    }

    #[test]
    fn broken_nesting_is_capped_at_the_wider_outcome() {
        let p = Probabilities::new(0.02, 0.05, 0.06, 0.99, 0.5).unwrap();
        assert_eq!(p.win_gammon(), 0.02);
        assert_eq!(p.win_backgammon(), 0.02);
        assert_eq!(p.lose_gammon(), 0.98);
        assert_eq!(p.lose_backgammon(), 0.5);
    }

    #[test]
    fn the_split_of_wins_sums_to_one() {
        let p = Probabilities::new(0.6, 0.2, 0.05, 0.1, 0.01).unwrap();
        for side in [Side::Mover, Side::Opponent] {
            let split = p.win_split(side);
            assert!((split.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        }
        assert_eq!(Probabilities::new(0.0, 0.0, 0.0, 0.3, 0.0).unwrap().win_split(Side::Mover), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_cube_value_must_be_a_power_of_two() {
        assert!(matches!(Cube::new(3, CubeOwner::Centered), Err(CubeError::BadCubeValue { value: 3 })));
        assert!(matches!(Cube::new(0, CubeOwner::Centered), Err(CubeError::BadCubeValue { value: 0 })));
        assert!(Cube::new(64, CubeOwner::Mover).is_ok());
    }

    #[test]
    fn the_action_follows_the_three_equities() {
        assert_eq!(action_for(0.4, 0.3, 1.0), CubeAction::NoDouble);
        assert_eq!(action_for(0.6, 0.8, 1.0), CubeAction::Double(Response::Take));
        assert_eq!(action_for(0.9, 1.2, 1.0), CubeAction::Double(Response::Pass));
        assert_eq!(action_for(1.3, 1.6, 1.0), CubeAction::TooGoodToDouble(Response::Pass));
        assert_eq!(action_for(1.1, 0.9, 1.0), CubeAction::TooGoodToDouble(Response::Take));
    }
}
