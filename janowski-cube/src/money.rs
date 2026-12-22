// SPDX-License-Identifier: MIT
//! Money play: Janowski's model as he published it.
//!
//! Two numbers carry the gammons: `W`, the average value of the games the
//! player on roll wins, and `L`, the average value of the games they lose,
//! both in units of the cube. With them the live-cube take point is
//!
//! ```text
//! TP = (L - 0.5) / (W + L + 0.5)
//! ```
//!
//! and the opponent's, seen from the player on roll, is the cash point
//! `CP = (L + 1) / (W + L + 0.5)`. The live-cube equity is the straight line
//! through (0, -L), (TP, -1), (CP, +1) and (1, +W), leaving out the take
//! point when the opponent cannot double and the cash point when the player
//! on roll cannot.
//!
//! Beavers are not modelled: nothing that reaches this crate says whether
//! they are in use.

use crate::piecewise::interpolate;
use crate::{action_for, Cube, CubeAction, CubeDecision, CubeEfficiency, CubeOwner, Probabilities, Side};

/// A doubled cube is worth twice the stake.
const DOUBLE: f64 = 2.0;
/// Double/pass: the player on roll collects the cube as it stands.
const DOUBLE_PASS: f64 = 1.0;

/// The average value of a side's wins, in units of the cube: 1 for a plain
/// win, 2 for a gammon, 3 for a backgammon.
fn average_win(probabilities: &Probabilities, side: Side) -> f64 {
    let [plain, gammon, backgammon] = probabilities.win_split(side);
    plain + 2.0 * gammon + 3.0 * backgammon
}

/// The cubeful equity of leaving the cube where it is, in units of the cube.
fn cubeful(
    probabilities: &Probabilities,
    owner: CubeOwner,
    jacoby: bool,
    efficiency: CubeEfficiency,
) -> f64 {
    let p = probabilities.win();
    let w = average_win(probabilities, Side::Mover);
    let l = average_win(probabilities, Side::Opponent);

    // Under the Jacoby rule a centred cube pays no gammons until it is
    // turned. A cube that is never turned (the dead cube) therefore pays
    // plain wins and losses only, and so do the two ends of the live-cube
    // line, where one side is past its opponent's take point and the cube
    // still sits in the middle.
    let gammons_wait_for_the_cube = jacoby && owner == CubeOwner::Centered;
    let (dead, lost, won) = if gammons_wait_for_the_cube {
        (2.0 * p - 1.0, -1.0, 1.0)
    } else {
        (p * (w + l) - l, -l, w)
    };

    let take_point = (l - 0.5) / (w + l + 0.5);
    let cash_point = (l + 1.0) / (w + l + 0.5);
    let mut line = Vec::with_capacity(4);
    line.push((0.0, lost));
    if owner != CubeOwner::Mover {
        line.push((take_point, -1.0));
    }
    if owner != CubeOwner::Opponent {
        line.push((cash_point, 1.0));
    }
    line.push((1.0, won));
    let live = interpolate(&line, p);

    let x = efficiency.value();
    dead * (1.0 - x) + live * x
}

pub(crate) fn decision(
    probabilities: &Probabilities,
    cube: &Cube,
    jacoby: bool,
    efficiency: CubeEfficiency,
) -> CubeDecision {
    let no_double = cubeful(probabilities, cube.owner(), jacoby, efficiency);
    // Once the cube is turned the Jacoby rule no longer suppresses anything.
    let double_take = DOUBLE * cubeful(probabilities, CubeOwner::Opponent, false, efficiency);
    let action = if cube.may_be_turned_by(Side::Mover) {
        action_for(no_double, double_take, DOUBLE_PASS)
    } else {
        CubeAction::NotAvailable
    };
    CubeDecision {
        cubeless: probabilities.cubeless_equity(),
        no_double,
        double_take,
        double_pass: DOUBLE_PASS,
        action,
        match_winning_chances: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Response;

    fn x(value: f64) -> CubeEfficiency {
        CubeEfficiency::new(value).unwrap()
    }

    fn race(win: f64) -> Probabilities {
        Probabilities::new(win, 0.0, 0.0, 0.0, 0.0).unwrap()
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} is not {b}");
    }

    #[test]
    fn a_dead_cube_is_the_cubeless_equity() {
        let p = Probabilities::new(0.55, 0.2, 0.01, 0.1, 0.005).unwrap();
        for owner in [CubeOwner::Centered, CubeOwner::Mover, CubeOwner::Opponent] {
            close(cubeful(&p, owner, false, x(0.0)), p.cubeless_equity());
        }
    }

    /// Without gammons the live cube has the textbook 20% take point and 80%
    /// cash point.
    #[test]
    fn a_live_cube_without_gammons_takes_at_twenty_percent() {
        close(cubeful(&race(0.2), CubeOwner::Centered, false, x(1.0)), -1.0);
        close(cubeful(&race(0.8), CubeOwner::Centered, false, x(1.0)), 1.0);
        close(cubeful(&race(0.5), CubeOwner::Centered, false, x(1.0)), 0.0);
    }

    /// Janowski's equations (5) and (6): an owned cube is worth
    /// `p(W + L + x/2) - L`, a cube the opponent owns `x/2` less, anywhere
    /// between the take point and the cash point.
    #[test]
    fn owned_and_unavailable_cubes_match_janowskis_formulas() {
        let p = Probabilities::new(0.5, 0.15, 0.0, 0.1, 0.0).unwrap();
        let (w, l) = (1.3, 1.2);
        for efficiency in [0.0, 0.4, 2.0 / 3.0, 1.0] {
            let owned = 0.5 * (w + l + 0.5 * efficiency) - l;
            close(cubeful(&p, CubeOwner::Mover, false, x(efficiency)), owned);
            close(cubeful(&p, CubeOwner::Opponent, false, x(efficiency)), owned - 0.5 * efficiency);
        }
    }

    /// At the live take point a centred cube is worth exactly the pass, and at
    /// the cash point exactly the cash, whatever the gammon rates.
    #[test]
    fn the_live_line_passes_through_the_take_point_and_the_cash_point() {
        let (w, l) = (1.25_f64, 1.5_f64);
        let take_point = (l - 0.5) / (w + l + 0.5);
        let cash_point = (l + 1.0) / (w + l + 0.5);
        for (win, value) in [(take_point, -1.0), (cash_point, 1.0)] {
            // Gammon rates that give W = 1.25 and L = 1.5 at this probability.
            let p = Probabilities::new(win, 0.25 * win, 0.0, 0.5 * (1.0 - win), 0.0).unwrap();
            close(cubeful(&p, CubeOwner::Centered, false, x(1.0)), value);
        }
    }

    #[test]
    fn the_jacoby_rule_takes_the_gammons_out_of_a_dead_centred_cube() {
        let p = Probabilities::new(0.55, 0.2, 0.0, 0.1, 0.0).unwrap();
        close(cubeful(&p, CubeOwner::Centered, true, x(0.0)), 0.1);
        close(cubeful(&p, CubeOwner::Mover, true, x(0.0)), p.cubeless_equity());
    }

    /// Too good to double with the Jacoby rule on: without turning the cube
    /// there is no gammon to play on for, so a centred cube is worth one
    /// point at most.
    #[test]
    fn the_jacoby_rule_caps_a_centred_cube_at_a_plain_win() {
        let p = Probabilities::new(0.97, 0.6, 0.05, 0.0, 0.0).unwrap();
        assert!(cubeful(&p, CubeOwner::Centered, false, x(0.76)) > 1.0);
        assert!(cubeful(&p, CubeOwner::Centered, true, x(0.76)) < 1.0);
        let decision = decision(&p, &Cube::centered(), true, x(0.76));
        assert_eq!(decision.action, CubeAction::Double(Response::Pass));
    }

    #[test]
    fn an_even_race_is_no_double_and_a_big_lead_is_a_pass() {
        let even = decision(&race(0.5), &Cube::centered(), false, x(0.7));
        assert_eq!(even.action, CubeAction::NoDouble);
        let ahead = decision(&race(0.72), &Cube::centered(), false, x(0.7));
        assert_eq!(ahead.action, CubeAction::Double(Response::Take));
        let crushing = decision(&race(0.9), &Cube::centered(), false, x(0.7));
        assert_eq!(crushing.action, CubeAction::Double(Response::Pass));
        close(crushing.cubeful_equity(), 1.0);
    }

    #[test]
    fn a_gammonish_winner_is_too_good() {
        let p = Probabilities::new(0.95, 0.6, 0.05, 0.0, 0.0).unwrap();
        let decision = decision(&p, &Cube::centered(), false, x(0.7));
        assert_eq!(decision.action, CubeAction::TooGoodToDouble(Response::Pass));
        assert!(decision.cubeful_equity() > 1.0);
    }

    #[test]
    fn the_opponents_cube_cannot_be_turned() {
        let cube = Cube::new(2, CubeOwner::Opponent).unwrap();
        assert_eq!(decision(&race(0.9), &cube, false, x(0.7)).action, CubeAction::NotAvailable);
    }
}
