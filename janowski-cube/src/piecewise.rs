// SPDX-License-Identifier: MIT
//! Straight lines between a handful of points.
//!
//! The live-cube value of a position is drawn this way: its value is known
//! where the game is lost, at each side's take point and where it is won, and
//! in between it moves in a straight line.

/// The value at `at` on the line through `points`, which run left to right.
///
/// Two neighbouring points may share a horizontal position — a take point of
/// zero puts it on top of the lost-game point. The value there is the one on
/// the right: at a probability of exactly zero with a take point of zero the
/// player is at their take point, not below it.
pub(crate) fn interpolate(points: &[(f64, f64)], at: f64) -> f64 {
    debug_assert!(points.len() >= 2, "a line needs two points");
    debug_assert!(
        points.windows(2).all(|pair| pair[0].0 <= pair[1].0),
        "points run left to right: {points:?}"
    );
    for pair in points.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        if at <= right.0 && right.0 > left.0 {
            let along = (at - left.0) / (right.0 - left.0);
            return left.1 + (right.1 - left.1) * along.max(0.0);
        }
    }
    points[points.len() - 1].1
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: [(f64, f64); 4] = [(0.0, -1.2), (0.25, -1.0), (0.75, 1.0), (1.0, 1.4)];

    #[test]
    fn the_line_passes_through_its_points() {
        for (at, value) in LINE {
            assert!((interpolate(&LINE, at) - value).abs() < 1e-12);
        }
    }

    #[test]
    fn it_is_straight_between_them() {
        assert!((interpolate(&LINE, 0.5) - 0.0).abs() < 1e-12);
        assert!((interpolate(&LINE, 0.125) - -1.1).abs() < 1e-12);
    }

    #[test]
    fn coincident_points_take_the_value_on_the_right() {
        let line = [(0.0, -2.0), (0.0, -1.0), (1.0, 1.0)];
        assert!((interpolate(&line, 0.0) - -1.0).abs() < 1e-12);
        assert!((interpolate(&line, 0.5) - 0.0).abs() < 1e-12);
    }
}
