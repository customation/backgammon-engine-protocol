// SPDX-License-Identifier: MIT
//! The match equity table, and what a game is worth to the match.
//!
//! The table is Kazaross-XG2 (Neil Kazaross, 2011: rolled out with eXtreme
//! Gammon to 9 points, Rockwell-Kazaross beyond, extended to 25), the table
//! GNU Backgammon and Open Sage both evaluate with. It ships verbatim in
//! `data/Kazaross-XG2.xml` under the notice its authors put on it.

use crate::kazaross_xg2::{POST_CRAWFORD, PRE_CRAWFORD};
use crate::CubeError;

/// The longest match the table covers, in points still needed.
pub const TABLE_LENGTH: usize = 25;

/// Which side of the board a result belongs to. Everything in this crate is
/// seen from the player on roll, so the two sides are named for that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Mover,
    Opponent,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Mover => Side::Opponent,
            Side::Opponent => Side::Mover,
        }
    }
}

/// Where a match stands before the game being evaluated is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchScore {
    mover_away: u32,
    opponent_away: u32,
    crawford: bool,
}

impl MatchScore {
    /// `mover_away` and `opponent_away` are the points each side still needs.
    /// `crawford` says this game IS the Crawford game.
    pub fn new(mover_away: u32, opponent_away: u32, crawford: bool) -> Result<Self, CubeError> {
        for away in [mover_away, opponent_away] {
            if away == 0 || away as usize > TABLE_LENGTH {
                return Err(CubeError::ScoreOutsideTable { away });
            }
        }
        if crawford && mover_away != 1 && opponent_away != 1 {
            return Err(CubeError::CrawfordWithoutLeader { mover_away, opponent_away });
        }
        Ok(Self { mover_away, opponent_away, crawford })
    }

    pub fn mover_away(&self) -> u32 {
        self.mover_away
    }

    pub fn opponent_away(&self) -> u32 {
        self.opponent_away
    }

    /// This game is the Crawford game: no doubling.
    pub fn is_crawford(&self) -> bool {
        self.crawford
    }

    /// The Crawford game has been played: one side needs a single point and
    /// this is not the Crawford game. A match cannot reach one-away without
    /// the next game being the Crawford game, so there is no third case.
    pub fn is_post_crawford(&self) -> bool {
        !self.crawford && (self.mover_away == 1 || self.opponent_away == 1)
    }

    pub fn away(&self, side: Side) -> u32 {
        match side {
            Side::Mover => self.mover_away,
            Side::Opponent => self.opponent_away,
        }
    }

    /// `side`'s match winning chance once `winner` has won `points` in this
    /// game.
    pub fn after(&self, side: Side, winner: Side, points: u32) -> f64 {
        let mover = self.mover_after(winner, points);
        match side {
            Side::Mover => mover,
            Side::Opponent => 1.0 - mover,
        }
    }

    fn mover_after(&self, winner: Side, points: u32) -> f64 {
        let (mover_away, opponent_away) = match winner {
            Side::Mover => (self.mover_away.saturating_sub(points), self.opponent_away),
            Side::Opponent => (self.mover_away, self.opponent_away.saturating_sub(points)),
        };
        if mover_away == 0 {
            return 1.0;
        }
        if opponent_away == 0 {
            return 0.0;
        }
        // The game after the Crawford game, and every game after that, is
        // played post-Crawford: the leader still needs one point.
        if self.crawford || self.is_post_crawford() {
            return if mover_away == 1 {
                1.0 - POST_CRAWFORD[opponent_away as usize - 1]
            } else {
                POST_CRAWFORD[mover_away as usize - 1]
            };
        }
        PRE_CRAWFORD[mover_away as usize - 1][opponent_away as usize - 1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = include_str!("../data/Kazaross-XG2.xml");

    /// Every `<me>` value between two tags, in document order.
    fn entries(section_open: &str, section_close: &str) -> Vec<f64> {
        let start = XML.find(section_open).expect("section opens");
        let end = XML.find(section_close).expect("section closes");
        XML[start..end]
            .split("<me>")
            .skip(1)
            .map(|rest| {
                let text = &rest[..rest.find("</me>").expect("entry closes")];
                text.trim().parse::<f64>().expect("entry is a number")
            })
            .collect()
    }

    #[test]
    fn the_constants_are_the_published_table() {
        let pre = entries("<pre-crawford-table", "</pre-crawford-table>");
        assert_eq!(pre.len(), TABLE_LENGTH * TABLE_LENGTH);
        for (index, value) in pre.iter().enumerate() {
            assert_eq!(PRE_CRAWFORD[index / TABLE_LENGTH][index % TABLE_LENGTH], *value);
        }
        let post = entries("<post-crawford-table", "</post-crawford-table>");
        assert_eq!(post.len(), TABLE_LENGTH);
        assert_eq!(post, POST_CRAWFORD.to_vec());
    }

    #[test]
    fn the_table_is_antisymmetric() {
        for (a, row) in PRE_CRAWFORD.iter().enumerate() {
            for (b, chance) in row.iter().enumerate() {
                let sum = chance + PRE_CRAWFORD[b][a];
                assert!((sum - 1.0).abs() < 1e-4, "{}-away {}-away sums to {sum}", a + 1, b + 1);
            }
        }
    }

    #[test]
    fn winning_enough_points_wins_the_match() {
        let score = MatchScore::new(3, 5, false).unwrap();
        assert_eq!(score.after(Side::Mover, Side::Mover, 4), 1.0);
        assert_eq!(score.after(Side::Mover, Side::Opponent, 8), 0.0);
        assert_eq!(score.after(Side::Opponent, Side::Opponent, 8), 1.0);
    }

    #[test]
    fn reaching_one_away_leads_to_the_crawford_game() {
        // 3-away 5-away, mover wins two: 1-away 5-away, and the next game is
        // the Crawford game, which is what the pre-Crawford table holds there.
        let score = MatchScore::new(3, 5, false).unwrap();
        assert_eq!(score.after(Side::Mover, Side::Mover, 2), PRE_CRAWFORD[0][4]);
    }

    #[test]
    fn the_game_after_the_crawford_game_is_post_crawford() {
        // Crawford game at 1-away 5-away; the trailer wins one point.
        let score = MatchScore::new(1, 5, true).unwrap();
        assert!((score.after(Side::Opponent, Side::Opponent, 1) - POST_CRAWFORD[3]).abs() < 1e-12);
        assert!((score.after(Side::Mover, Side::Opponent, 1) - (1.0 - POST_CRAWFORD[3])).abs() < 1e-12);
    }

    #[test]
    fn a_score_outside_the_table_is_refused() {
        assert!(matches!(
            MatchScore::new(26, 3, false),
            Err(CubeError::ScoreOutsideTable { away: 26 })
        ));
        assert!(matches!(MatchScore::new(0, 3, false), Err(CubeError::ScoreOutsideTable { away: 0 })));
    }

    #[test]
    fn a_crawford_game_needs_a_leader_at_one_away() {
        assert!(matches!(
            MatchScore::new(3, 2, true),
            Err(CubeError::CrawfordWithoutLeader { .. })
        ));
    }
}
