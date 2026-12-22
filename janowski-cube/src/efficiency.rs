// SPDX-License-Identifier: MIT
//! The cube efficiency: how live the cube is in a position.
//!
//! Janowski gives no formula for it — "finding accurate values for x is a
//! difficult, almost impossible, task" — only a typical range of one half to
//! three quarters. The values here are the ones GNU Backgammon applies to an
//! evaluation with no lookahead, which is the kind of evaluation this crate
//! is fed: 0.76 for positions with contact (its ChangeLog of 2023-12-20
//! records raising it from 0.68 for shallow evaluations, roughly halving
//! their cube error), and for races a value that grows with the length of the
//! race. The race line and the bear-off value were measured from that
//! program's output, where they are exact to four decimals.
//!
//! Efficiency is an input to the cube mathematics, not part of it: a caller
//! with a better estimate for its own evaluations passes that instead.

use crate::CubeError;

/// Points on one side of the board, the bar included as the last.
pub const BOARD_POINTS: usize = 25;
const BAR: usize = BOARD_POINTS - 1;
const HOME_POINTS: usize = 6;
const CHECKERS_PER_SIDE: u32 = 15;

const CONTACT_EFFICIENCY: f64 = 0.76;
const BEAR_OFF_EFFICIENCY: f64 = 0.6;
const RACE_EFFICIENCY_AT_ZERO_PIPS: f64 = 0.6;
const RACE_EFFICIENCY_PER_PIP: f64 = 0.0025;
const RACE_EFFICIENCY_MAX: f64 = 0.8;

/// A cube efficiency: 0 is a dead cube, 1 a fully live one.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct CubeEfficiency(f64);

impl CubeEfficiency {
    pub fn new(value: f64) -> Result<Self, CubeError> {
        if !(0.0..=1.0).contains(&value) {
            return Err(CubeError::BadEfficiency { value });
        }
        Ok(Self(value))
    }

    pub fn value(&self) -> f64 {
        self.0
    }

    /// The efficiency for a position of this class, evaluated without
    /// lookahead.
    pub fn for_class(class: PositionClass) -> Self {
        Self(match class {
            PositionClass::Contact => CONTACT_EFFICIENCY,
            PositionClass::BearOff => BEAR_OFF_EFFICIENCY,
            PositionClass::Race { mover_pips } => (RACE_EFFICIENCY_AT_ZERO_PIPS
                + RACE_EFFICIENCY_PER_PIP * f64::from(mover_pips))
            .min(RACE_EFFICIENCY_MAX),
        })
    }
}

/// What kind of position this is, as far as the cube's liveliness goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionClass {
    /// The two sides can still hit each other.
    Contact,
    /// No contact, and at least one checker still outside a home board.
    Race { mover_pips: u32 },
    /// No contact, and every checker of both sides in its home board.
    BearOff,
}

/// Classify a position.
///
/// Each side is given from its own point of view, the way a GnuBG position
/// key holds it: index 0 is that side's ace point, index 23 its 24-point and
/// index 24 its checkers on the bar.
pub fn classify(
    mover: &[u8; BOARD_POINTS],
    opponent: &[u8; BOARD_POINTS],
) -> Result<PositionClass, CubeError> {
    for side in [mover, opponent] {
        if side.iter().map(|count| u32::from(*count)).sum::<u32>() > CHECKERS_PER_SIDE {
            return Err(CubeError::BadBoard { reason: "a side has more than fifteen checkers" });
        }
    }
    let (Some(mover_back), Some(opponent_back)) = (rearmost(mover), rearmost(opponent)) else {
        return Err(CubeError::BadBoard { reason: "a side has no checkers left: the game is over" });
    };

    // A checker on my point n sits on the opponent's point 25 - n. The sides
    // are past each other when my rearmost checker is in front of theirs,
    // which is when the two point numbers add up to less than 25. A checker
    // on the bar counts as point 25 and is always in contact.
    if mover_back + opponent_back + 2 > BAR {
        return Ok(PositionClass::Contact);
    }
    if mover_back < HOME_POINTS && opponent_back < HOME_POINTS {
        return Ok(PositionClass::BearOff);
    }
    Ok(PositionClass::Race { mover_pips: pips(mover) })
}

/// Index of the checker furthest from home.
fn rearmost(side: &[u8; BOARD_POINTS]) -> Option<usize> {
    side.iter().rposition(|count| *count > 0)
}

fn pips(side: &[u8; BOARD_POINTS]) -> u32 {
    side.iter().enumerate().map(|(index, count)| (index as u32 + 1) * u32::from(*count)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(checkers: &[(usize, u8)]) -> [u8; BOARD_POINTS] {
        let mut board = [0u8; BOARD_POINTS];
        for (point, count) in checkers {
            board[point - 1] = *count;
        }
        board
    }

    const OPENING: [(usize, u8); 4] = [(6, 5), (8, 3), (13, 5), (24, 2)];

    #[test]
    fn the_opening_position_has_contact() {
        assert_eq!(classify(&side(&OPENING), &side(&OPENING)), Ok(PositionClass::Contact));
    }

    #[test]
    fn checkers_that_have_just_passed_are_a_race() {
        // Mover's rearmost on the 12-point is the opponent's 13-point; the
        // opponent's rearmost on their 12-point is one pip behind it.
        let mover = side(&[(12, 2), (6, 13)]);
        let opponent = side(&[(12, 2), (6, 13)]);
        assert_eq!(classify(&mover, &opponent), Ok(PositionClass::Race { mover_pips: 102 }));
        // One pip further back and they share a point boundary: contact.
        let mover = side(&[(13, 2), (6, 13)]);
        assert_eq!(classify(&mover, &opponent), Ok(PositionClass::Contact));
    }

    #[test]
    fn a_checker_on_the_bar_is_contact() {
        let mover = side(&[(25, 1), (6, 14)]);
        let opponent = side(&[(1, 15)]);
        assert_eq!(classify(&mover, &opponent), Ok(PositionClass::Contact));
    }

    #[test]
    fn both_sides_home_is_a_bear_off() {
        let mover = side(&[(6, 5), (5, 5), (4, 5)]);
        let opponent = side(&[(6, 3), (3, 4)]);
        assert_eq!(classify(&mover, &opponent), Ok(PositionClass::BearOff));
        let straggler = side(&[(7, 1), (6, 4), (5, 5), (4, 5)]);
        assert_eq!(classify(&straggler, &opponent), Ok(PositionClass::Race { mover_pips: 76 }));
    }

    #[test]
    fn a_finished_game_and_an_overfull_board_are_refused() {
        let empty = [0u8; BOARD_POINTS];
        assert!(matches!(classify(&empty, &side(&OPENING)), Err(CubeError::BadBoard { .. })));
        assert!(matches!(
            classify(&side(&[(6, 16)]), &side(&OPENING)),
            Err(CubeError::BadBoard { .. })
        ));
    }

    #[test]
    fn race_efficiency_grows_with_the_race_and_stops_at_eighty_pips() {
        let at = |mover_pips| CubeEfficiency::for_class(PositionClass::Race { mover_pips }).value();
        assert!((at(40) - 0.7).abs() < 1e-12);
        assert!((at(69) - 0.7725).abs() < 1e-12);
        assert!((at(80) - 0.8).abs() < 1e-12);
        assert!((at(140) - 0.8).abs() < 1e-12);
        assert_eq!(CubeEfficiency::for_class(PositionClass::Contact).value(), 0.76);
        assert_eq!(CubeEfficiency::for_class(PositionClass::BearOff).value(), 0.6);
    }

    #[test]
    fn an_efficiency_is_between_zero_and_one() {
        assert!(matches!(CubeEfficiency::new(1.2), Err(CubeError::BadEfficiency { .. })));
        assert!(matches!(CubeEfficiency::new(f64::NAN), Err(CubeError::BadEfficiency { .. })));
    }
}
