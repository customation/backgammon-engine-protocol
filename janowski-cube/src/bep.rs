// SPDX-License-Identifier: MIT
//! The cube mathematics in Backgammon Engine Protocol terms.
//!
//! An engine that speaks BEP holds a decoded position, a decoded match id and
//! its network's five probabilities. This module turns those into the
//! protocol's payloads, so every engine that borrows its cube from this crate
//! fills them the same way.
//!
//! The conventions are the ones GNU Backgammon's engine already answers with,
//! and the tests hold them against it:
//!
//! * a position's cubeful equity is its value with the cube handled correctly
//!   by the player on roll — doubled if doubling is right;
//! * in match play both equities are on the money scale, where winning the
//!   cube as it stands is +1;
//! * a play is worth what the position it leaves is worth to the opponent,
//!   who is then on roll with the cube as it was, negated.

use bep_protocol::contract::{
    cube_action, sanitize, CubeEvaluation, PositionEvaluation, CUBEFUL_MAX, CUBEFUL_MIN,
    EQUITY_MAX, EQUITY_MIN,
};
use bep_protocol::gnubg_ids::{Board, CubeOwner as IdCubeOwner, MatchContext};

use crate::efficiency::BOARD_POINTS;
use crate::{
    classify, cube_decision, Cube, CubeDecision, CubeEfficiency, CubeError, CubeOwner, Game,
    MatchScore, PositionClass, Probabilities,
};

/// Fifteen checkers a side; what is not on the board or the bar is borne off.
const CHECKERS_PER_SIDE: u32 = 15;
/// A loser with a checker this far back, counted from their own home, or on
/// the bar, and none borne off, loses a backgammon.
const BACKGAMMON_FROM_POINT: usize = 18;

/// A decoded board's 24 points, and where it keeps each side's bar.
const POINTS: usize = 24;
const MOVER_BAR: usize = 25;
const OPPONENT_BAR: usize = 0;

/// A cube decision together with the efficiency it was computed with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decided {
    pub decision: CubeDecision,
    pub efficiency: CubeEfficiency,
}

/// Who is to act, and so whose point of view everything is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnRoll {
    /// The player the match id names as on roll.
    Mover,
    /// The other player, after the mover has made a play.
    Opponent,
}

/// The two sides of a decoded board, each counted from its own home.
fn sides(board: &Board) -> ([u8; BOARD_POINTS], [u8; BOARD_POINTS]) {
    let mut mover = [0u8; BOARD_POINTS];
    let mut opponent = [0u8; BOARD_POINTS];
    for point in 1..=POINTS {
        let checkers = board[point];
        if checkers > 0 {
            mover[point - 1] = checkers as u8;
        } else if checkers < 0 {
            opponent[POINTS - point] = (-checkers) as u8;
        }
    }
    mover[BOARD_POINTS - 1] = board[MOVER_BAR].max(0) as u8;
    opponent[BOARD_POINTS - 1] = board[OPPONENT_BAR].max(0) as u8;
    (mover, opponent)
}

/// The outcome of a game that is over, as probabilities for the player on
/// roll, or `None` while both sides still have checkers in play.
///
/// A network has nothing to say about a finished game, so its output is not
/// consulted for one: the board states the result.
fn finished(
    mover: &[u8; BOARD_POINTS],
    opponent: &[u8; BOARD_POINTS],
) -> Result<Option<Probabilities>, CubeError> {
    let in_play = |side: &[u8; BOARD_POINTS]| side.iter().map(|c| *c as u32).sum::<u32>();
    // (gammon, backgammon) against the side still on the board.
    let margin = |loser: &[u8; BOARD_POINTS]| {
        let gammon = in_play(loser) >= CHECKERS_PER_SIDE;
        let backgammon = gammon && loser[BACKGAMMON_FROM_POINT..].iter().any(|c| *c > 0);
        (f64::from(u8::from(gammon)), f64::from(u8::from(backgammon)))
    };
    match (in_play(mover), in_play(opponent)) {
        (0, 0) => Err(CubeError::BadBoard { reason: "neither side has a checker in play" }),
        (0, _) => {
            let (gammon, backgammon) = margin(opponent);
            Probabilities::new(1.0, gammon, backgammon, 0.0, 0.0).map(Some)
        }
        (_, 0) => {
            let (gammon, backgammon) = margin(mover);
            Probabilities::new(0.0, 0.0, 0.0, gammon, backgammon).map(Some)
        }
        _ => Ok(None),
    }
}

fn cube(context: &MatchContext, on_roll: OnRoll) -> Result<Cube, CubeError> {
    let owner = match (context.cube_owner, on_roll) {
        (IdCubeOwner::Centered, _) => CubeOwner::Centered,
        (IdCubeOwner::Mover, OnRoll::Mover) | (IdCubeOwner::Opponent, OnRoll::Opponent) => {
            CubeOwner::Mover
        }
        (IdCubeOwner::Opponent, OnRoll::Mover) | (IdCubeOwner::Mover, OnRoll::Opponent) => {
            CubeOwner::Opponent
        }
    };
    Cube::new(context.cube_value, owner)
}

fn game(context: &MatchContext, on_roll: OnRoll) -> Result<Game, CubeError> {
    if context.is_money() {
        return Ok(Game::Money { jacoby: context.jacoby });
    }
    // A score at or past the match length has no points left to play for;
    // it is refused as zero-away rather than wrapped around.
    let mover_away = context.match_length.saturating_sub(context.mover_score);
    let opponent_away = context.match_length.saturating_sub(context.opponent_score);
    let score = match on_roll {
        OnRoll::Mover => MatchScore::new(mover_away, opponent_away, context.crawford),
        OnRoll::Opponent => MatchScore::new(opponent_away, mover_away, context.crawford),
    }?;
    Ok(Game::Match(score))
}

fn decide_for(
    probabilities: &Probabilities,
    board: &Board,
    context: &MatchContext,
    on_roll: OnRoll,
) -> Result<Decided, CubeError> {
    let (mover, opponent) = sides(board);
    // A finished game is certain, and a certain result is worth the same
    // whatever the cube efficiency: the dead-cube and live-cube values meet
    // at the ends of the line. The bear-off's efficiency is reported for it
    // because that is the class such a board came from.
    let (probabilities, class) = match finished(&mover, &opponent)? {
        Some(result) => (result, PositionClass::BearOff),
        None => (*probabilities, classify(&mover, &opponent)?),
    };
    let efficiency = CubeEfficiency::for_class(class);
    let decision = cube_decision(
        &probabilities,
        &cube(context, on_roll)?,
        &game(context, on_roll)?,
        efficiency,
    )?;
    Ok(Decided { decision, efficiency })
}

/// The cube decision of the player on roll. `board` and `probabilities` are
/// from that player, as the position id and the network give them.
pub fn decide(
    probabilities: &Probabilities,
    board: &Board,
    context: &MatchContext,
) -> Result<Decided, CubeError> {
    decide_for(probabilities, board, context, OnRoll::Mover)
}

/// `evaluatePosition`'s payload.
pub fn position_evaluation(
    probabilities: &Probabilities,
    board: &Board,
    context: &MatchContext,
) -> Result<PositionEvaluation, CubeError> {
    let Decided { decision, .. } = decide(probabilities, board, context)?;
    Ok(PositionEvaluation {
        equity: sanitize(decision.cubeless, EQUITY_MIN, EQUITY_MAX),
        cubeful_equity: sanitize(decision.cubeful_equity(), CUBEFUL_MIN, CUBEFUL_MAX),
        win_prob: probabilities.win(),
        win_gammon: probabilities.win_gammon(),
        win_backgammon: probabilities.win_backgammon(),
        lose_gammon: probabilities.lose_gammon(),
        lose_backgammon: probabilities.lose_backgammon(),
    })
}

/// `evaluateCube`'s payload.
pub fn cube_evaluation(
    probabilities: &Probabilities,
    board: &Board,
    context: &MatchContext,
) -> Result<CubeEvaluation, CubeError> {
    let Decided { decision, efficiency } = decide(probabilities, board, context)?;
    let no_double = sanitize(decision.no_double, CUBEFUL_MIN, CUBEFUL_MAX);
    let take = sanitize(decision.double_take, CUBEFUL_MIN, CUBEFUL_MAX);
    let drop = sanitize(decision.double_pass, CUBEFUL_MIN, CUBEFUL_MAX);
    Ok(CubeEvaluation {
        recommended_action: if decision.action.is_double() {
            cube_action::DOUBLE
        } else {
            cube_action::NO_DOUBLE
        },
        no_double_equity: no_double,
        take_equity: take,
        drop_equity: drop,
        double_take_gain: take - no_double,
        double_drop_gain: drop - no_double,
        too_good_to_double: decision.action.is_too_good(),
        cube_efficiency: Some(efficiency.value()),
        // "Our" is the no-double line and "Opp" the double/take line, both
        // as the doubler's chances. With no lookahead the two lines are the
        // same evaluation of the same board, so they carry the same numbers.
        our_win_prob: Some(probabilities.win()),
        our_gammon_prob: Some(probabilities.win_gammon()),
        our_backgammon_prob: Some(probabilities.win_backgammon()),
        opp_win_prob: Some(probabilities.win()),
        opp_gammon_prob: Some(probabilities.win_gammon()),
        opp_backgammon_prob: Some(probabilities.win_backgammon()),
    })
}

/// What a play is worth to the player who made it.
///
/// `resulting_board` and `opponent_probabilities` describe the position after
/// the play from the OPPONENT, who is now on roll; `context` is the match id
/// the play was made under. The answer is on the mover's side and the money
/// scale of the cube as it stands, unclamped.
pub fn equity_after_move(
    opponent_probabilities: &Probabilities,
    resulting_board: &Board,
    context: &MatchContext,
) -> Result<f64, CubeError> {
    let Decided { decision, .. } =
        decide_for(opponent_probabilities, resulting_board, context, OnRoll::Opponent)?;
    Ok(-decision.cubeful_equity())
}
