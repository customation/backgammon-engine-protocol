// SPDX-License-Identifier: MIT
//! GNU Backgammon as a referee for move ranking.
//!
//! `tests/data/gnubg_0ply_moves.tsv` holds plays gnubg ranked at 0-ply under
//! random cube and score states: the position each play leads to, the five
//! probabilities gnubg's network gave it, and the equity gnubg ranked it by.
//! Given those probabilities, `bep::equity_after_move` must produce that
//! equity.

use bep_protocol::gnubg_ids::{decode_match_id, decode_position_id, Board};
use janowski_cube::bep::equity_after_move;
use janowski_cube::Probabilities;

const FIXTURE: &str = include_str!("data/gnubg_0ply_moves.tsv");

/// gnubg holds an exact two-sided bear-off database for positions with at
/// most this many checkers a side, all in the home boards. There it looks the
/// cubeful value up instead of computing it from probabilities, so those
/// positions say nothing about the model and are left out.
const EXACT_BEAR_OFF_CHECKERS: i32 = 6;
const HOME_POINTS: usize = 6;

fn is_in_gnubgs_exact_bear_off(board: &Board) -> bool {
    let mover: i32 = board[1..=HOME_POINTS].iter().filter(|c| **c > 0).sum();
    let opponent: i32 = board[25 - HOME_POINTS..=24].iter().filter(|c| **c < 0).map(|c| -c).sum();
    let outside = board[HOME_POINTS + 1..25 - HOME_POINTS].iter().any(|c| *c != 0)
        || board[1..=HOME_POINTS].iter().any(|c| *c < 0)
        || board[25 - HOME_POINTS..=24].iter().any(|c| *c > 0)
        || board[0] != 0
        || board[25] != 0;
    !outside && mover <= EXACT_BEAR_OFF_CHECKERS && opponent <= EXACT_BEAR_OFF_CHECKERS
}

/// gnubg's single precision, magnified where a lopsided score makes the
/// money scale steep.
const TOLERANCE: f64 = 2e-4;

const GAME_ENDING: &str = include_str!("data/gnubg_0ply_game_ending_moves.tsv");

/// Bearing off the last checker wins a plain game, a gammon or a backgammon,
/// and what that is worth depends on the cube and the score alone. The
/// network is not asked, so it is handed nonsense here to prove it.
#[test]
fn a_play_that_ends_the_game_is_worth_what_gnubg_says_it_is() {
    let mut lines = GAME_ENDING.lines().enumerate();
    let (_, header) = lines.next().expect("the fixture has a header");
    let columns: Vec<&str> = header.split('\t').collect();
    let nonsense = Probabilities::new(0.5, 0.25, 0.125, 0.25, 0.125).expect("probabilities");
    let mut compared = 0usize;
    for (index, line) in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let field = |name: &str| {
            fields[columns.iter().position(|c| *c == name).unwrap_or_else(|| panic!("no column {name}"))]
        };
        let board = decode_position_id(field("result_position_id")).expect("a position id");
        let context = decode_match_id(field("match_id")).expect("a match id");
        let ours = equity_after_move(&nonsense, &board, &context)
            .unwrap_or_else(|e| panic!("line {}: {e}", index + 1));
        let theirs: f64 = field("equity").parse().expect("an equity");
        assert!(
            (ours - theirs).abs() <= TOLERANCE,
            "line {}: {} under {} is worth {ours} here and {theirs} in gnubg",
            index + 1, field("position_id"), field("match_id")
        );
        compared += 1;
    }
    assert!(compared >= 240, "only {compared} plays were compared");
}

#[test]
fn a_play_is_worth_what_gnubg_says_it_is() {
    let mut lines = FIXTURE.lines().enumerate();
    let (_, header) = lines.next().expect("the fixture has a header");
    let columns: Vec<&str> = header.split('\t').collect();
    let (mut compared, mut looked_up, mut worst) = (0usize, 0usize, 0.0f64);
    for (index, line) in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let field = |name: &str| {
            fields[columns.iter().position(|c| *c == name).unwrap_or_else(|| panic!("no column {name}"))]
        };
        let number = |name: &str| field(name).parse::<f64>().unwrap_or_else(|e| panic!("{name}: {e}"));

        // The fixture's probabilities are the mover's, after the play. The
        // opponent is the one on roll, so turn them around.
        let opponent = Probabilities::new(
            // gnubg's single-precision win chance can sit a rounding error
            // outside 0..1 on a decided position.
            (1.0 - number("win")).clamp(0.0, 1.0),
            number("lose_gammon"),
            number("lose_backgammon"),
            number("win_gammon"),
            number("win_backgammon"),
        )
        .expect("probabilities");
        let board = decode_position_id(field("result_position_id")).expect("a position id");
        let context = decode_match_id(field("match_id")).expect("a match id");
        if is_in_gnubgs_exact_bear_off(&board) {
            looked_up += 1;
            continue;
        }

        let ours = equity_after_move(&opponent, &board, &context)
            .unwrap_or_else(|e| panic!("line {}: {e}", index + 1));
        let theirs = number("equity");
        let error = (ours - theirs).abs();
        worst = worst.max(error);
        assert!(
            error <= TOLERANCE,
            "line {}: {} under {} leads to {}, worth {ours} here and {theirs} in gnubg",
            index + 1, field("position_id"), field("match_id"), field("result_position_id")
        );
        compared += 1;
    }
    println!("{compared} plays, worst difference {worst:.2e}; {looked_up} left to gnubg's bear-off database");
    assert!(compared > 2500, "only {compared} plays were compared");
}
