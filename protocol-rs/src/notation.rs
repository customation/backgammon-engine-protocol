// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Customation AS
//! Move notation as a board operation.
//!
//! `analyzeMove` names the played move in text, and text is not an identity:
//! `8/5 6/5` and `6/5 8/5` are one play, as are `24/18` and `24/20 20/18`,
//! `bar/20*` and `bar/20`, `6/off(2)` and `6/off 6/off`. What does identify a
//! play is the position it leads to. [`apply`] turns notation into that
//! position, so an engine finds the played move among its candidates by
//! comparing boards rather than strings.
//!
//! Accepted, case-insensitively: parts separated by spaces; each part a
//! source (`bar` or a point 1-24), one or more `/`-separated destinations (a
//! point or `off`), an optional `*` after any destination, and an optional
//! `(n)` repeat count.

use crate::gnubg_ids::Board;

pub const BAR: &str = "bar";
pub const OFF: &str = "off";

const POINTS: usize = 24;
const MOVER_BAR: usize = 25;
const OPPONENT_BAR: usize = 0;
const HIT_MARK: char = '*';

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotationError {
    /// A part that is not `source/destination[...]`.
    Unreadable { part: String },
    /// The move lifts a checker from a place the mover has none.
    NoCheckerAt { part: String, from: String },
    /// The move lands on a point the opponent holds.
    Blocked { part: String, point: usize },
}

impl std::fmt::Display for NotationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotationError::Unreadable { part } => write!(f, "cannot read move part {part:?}"),
            NotationError::NoCheckerAt { part, from } => {
                write!(f, "move part {part:?} lifts a checker from {from}, where there is none")
            }
            NotationError::Blocked { part, point } => {
                write!(f, "move part {part:?} lands on point {point}, which the opponent holds")
            }
        }
    }
}

impl std::error::Error for NotationError {}

/// Where one step of a checker starts or ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Bar,
    Point(usize),
    Off,
}

fn place(text: &str) -> Option<Place> {
    let text = text.trim_end_matches(HIT_MARK);
    if text.eq_ignore_ascii_case(BAR) {
        Some(Place::Bar)
    } else if text.eq_ignore_ascii_case(OFF) {
        Some(Place::Off)
    } else {
        match text.parse::<usize>() {
            Ok(point) if (1..=POINTS).contains(&point) => Some(Place::Point(point)),
            _ => None,
        }
    }
}

/// One part as (steps, repeat count).
fn steps(part: &str) -> Option<(Vec<(Place, Place)>, usize)> {
    let (chain, count) = match part.strip_suffix(')').and_then(|rest| rest.rsplit_once('(')) {
        Some((chain, count)) => (chain, count.parse::<usize>().ok().filter(|n| *n >= 1)?),
        None => (part, 1),
    };
    let places: Vec<Place> = chain.split('/').map(place).collect::<Option<_>>()?;
    if places.len() < 2 {
        return None;
    }
    // A checker starts on the bar or a point and never leaves `off`.
    let valid = places.windows(2).all(|pair| pair[0] != Place::Off && pair[1] != Place::Bar);
    valid.then(|| (places.windows(2).map(|pair| (pair[0], pair[1])).collect(), count))
}

/// The board after the mover plays `notation`, still from the mover's side.
/// A lone opposing checker that is landed on goes to the opponent's bar.
///
/// The dice are not consulted: this says where the checkers end up, not
/// whether the play was legal. An engine learns that by finding the result
/// among the plays it generated.
pub fn apply(board: &Board, notation: &str) -> Result<Board, NotationError> {
    let mut after = *board;
    for part in notation.split_whitespace() {
        let (steps, count) =
            steps(part).ok_or_else(|| NotationError::Unreadable { part: part.to_string() })?;
        for _ in 0..count {
            for (from, to) in &steps {
                let source = match from {
                    Place::Bar => MOVER_BAR,
                    Place::Point(point) => *point,
                    Place::Off => unreachable!("steps() refuses a step that starts off the board"),
                };
                if after[source] <= 0 {
                    let from = match from {
                        Place::Bar => "the bar".to_string(),
                        _ => format!("point {source}"),
                    };
                    return Err(NotationError::NoCheckerAt { part: part.to_string(), from });
                }
                after[source] -= 1;
                if let Place::Point(point) = to {
                    match after[*point] {
                        -1 => {
                            after[*point] = 0;
                            after[OPPONENT_BAR] += 1;
                        }
                        held if held < -1 => {
                            return Err(NotationError::Blocked { part: part.to_string(), point: *point })
                        }
                        _ => {}
                    }
                    after[*point] += 1;
                }
            }
        }
    }
    Ok(after)
}

/// The same board from the other player's side.
pub fn other_side(board: &Board) -> Board {
    let mut other: Board = [0; 26];
    for point in 1..=POINTS {
        other[POINTS + 1 - point] = -board[point];
    }
    // Each side's bar is a count, never signed.
    other[MOVER_BAR] = board[OPPONENT_BAR];
    other[OPPONENT_BAR] = board[MOVER_BAR];
    other
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gnubg_ids::decode_position_id;

    const OPENING: &str = "4HPwATDgc/ABMA";

    fn opening() -> Board {
        decode_position_id(OPENING).expect("the opening position")
    }

    #[test]
    fn the_same_play_written_differently_leads_to_the_same_board() {
        let board = opening();
        let made = apply(&board, "8/5 6/5").expect("a play");
        assert_eq!(apply(&board, "6/5 8/5"), Ok(made));
        assert_eq!(apply(&board, "6/5 8/5*"), Ok(made));
        assert_eq!(made[5], board[5] + 2);
        assert_eq!(made[8], board[8] - 1);
        assert_eq!(made[6], board[6] - 1);

        let run = apply(&board, "24/18").expect("a play");
        assert_eq!(apply(&board, "24/20 20/18"), Ok(run));
        assert_eq!(apply(&board, "24/20/18"), Ok(run));

        assert_eq!(apply(&board, "13/7(2)"), apply(&board, "13/7 13/7"));
    }

    #[test]
    fn landing_on_a_lone_checker_sends_it_to_the_bar() {
        let mut board = opening();
        // One of the opponent's two back checkers has stepped out.
        board[1] = -1;
        board[20] = -1;
        let after = apply(&board, "24/20*").expect("a hit");
        assert_eq!(after[20], 1);
        // The result is a real position: it survives the id codec.
        let id = crate::gnubg_ids::encode_position_id(&after).expect("an id");
        assert_eq!(decode_position_id(&id), Ok(after));
        assert_eq!(after[OPPONENT_BAR], board[OPPONENT_BAR] + 1);
        assert_eq!(apply(&board, "24/20"), Ok(after), "the star is decoration");
    }

    #[test]
    fn entering_and_bearing_off() {
        let mut board: Board = [0; 26];
        board[MOVER_BAR] = 1;
        board[3] = 2;
        board[24] = -2;
        let after = apply(&board, "Bar/20 3/Off").expect("a play");
        assert_eq!(after[MOVER_BAR], 0);
        assert_eq!(after[20], 1);
        assert_eq!(after[3], 1);
    }

    #[test]
    fn what_cannot_be_played_is_refused() {
        let board = opening();
        assert!(matches!(apply(&board, "7/5"), Err(NotationError::NoCheckerAt { .. })));
        assert!(matches!(apply(&board, "bar/20"), Err(NotationError::NoCheckerAt { .. })));
        assert!(matches!(apply(&board, "24/19"), Err(NotationError::Blocked { point: 19, .. })));
        for unreadable in ["8", "8-5", "off/3", "8/bar", "25/20", "8/5(0)", "x/y"] {
            assert!(
                matches!(apply(&board, unreadable), Err(NotationError::Unreadable { .. })),
                "{unreadable}"
            );
        }
    }

    #[test]
    fn the_other_side_of_the_opening_is_the_opening() {
        let board = opening();
        assert_eq!(other_side(&board), board);
        let mut lopsided = board;
        lopsided[MOVER_BAR] = 1;
        lopsided[1] = 3;
        let seen = other_side(&lopsided);
        assert_eq!(seen[OPPONENT_BAR], 1);
        assert_eq!(seen[24], -3);
        assert_eq!(other_side(&seen), lopsided);
    }
}
