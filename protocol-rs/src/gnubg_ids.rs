// SPDX-License-Identifier: MIT
// Implements the GnuBG Position ID and Match ID formats from their public
// documentation (GNU Backgammon manual, "A technical description of the
// Position ID" / "... Match ID"). The bit layouts are interoperability
// facts; this implementation is original and is verified against the
// canonical published example IDs and by round-trip property tests — not
// against GNU Backgammon source code.
//! GnuBG Position ID and Match ID codecs.
//!
//! The protocol carries positions as 14-char GnuBG Position IDs and match
//! context as 12-char GnuBG Match IDs — canonical everywhere, decoded only
//! at an engine's edge. Boards use the 26-int convention: index 0 =
//! opponent's bar, 1..=24 = points (positive = player on roll), 25 = the
//! on-roll player's bar.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;

pub const POSITION_ID_LEN: usize = 14;
pub const POSITION_KEY_BYTES: usize = 10;
pub const MATCH_ID_LEN: usize = 12;
pub const MATCH_KEY_BYTES: usize = 9;
pub const BOARD_SIZE: usize = 26;
const POINTS: usize = 24;
const CHECKERS_PER_PLAYER: i32 = 15;

pub type Board = [i32; BOARD_SIZE];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GnubgIdError {
    BadLength { kind: &'static str, got: usize },
    BadBase64 { kind: &'static str },
    BadBoard(String),
}

impl std::fmt::Display for GnubgIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GnubgIdError::BadLength { kind, got } => {
                write!(f, "{kind} has wrong length {got}")
            }
            GnubgIdError::BadBase64 { kind } => write!(f, "{kind} is not valid base64"),
            GnubgIdError::BadBoard(msg) => write!(f, "invalid board: {msg}"),
        }
    }
}

impl std::error::Error for GnubgIdError {}

fn decode_id(text: &str, expected_chars: usize, kind: &'static str) -> Result<Vec<u8>, GnubgIdError> {
    if text.len() != expected_chars {
        return Err(GnubgIdError::BadLength { kind, got: text.len() });
    }
    STANDARD_NO_PAD
        .decode(text)
        .map_err(|_| GnubgIdError::BadBase64 { kind })
}

/// Decode a 14-char GnuBG Position ID into a 26-int board (mover's view).
///
/// Bit stream per gnubg's `oldPositionFromKey`: 25 slots per player
/// (points 1..24 from each player's own perspective, then that player's
/// bar), opponent first, then the mover; a set bit adds a checker, a
/// clear bit advances one slot. Bytes are walked LSB-first.
pub fn decode_position_id(position_id: &str) -> Result<Board, GnubgIdError> {
    let key = decode_id(position_id, POSITION_ID_LEN, "position id")?;

    let mut an_board = [[0i32; 25]; 2];
    let (mut player, mut slot) = (0usize, 0usize);
    for mut byte in key.iter().copied().take(POSITION_KEY_BYTES) {
        for _ in 0..8 {
            if byte & 1 == 1 {
                if player >= 2 || slot >= 25 {
                    return Err(GnubgIdError::BadBoard(format!(
                        "position id {position_id:?} decodes past the board"
                    )));
                }
                an_board[player][slot] += 1;
            } else {
                slot += 1;
                if slot == 25 {
                    player += 1;
                    slot = 0;
                }
            }
            byte >>= 1;
        }
    }

    let mut board = [0i32; BOARD_SIZE];
    for point in 1..=POINTS {
        let mover = an_board[1][point - 1];
        let opponent = an_board[0][POINTS - point];
        if mover != 0 && opponent != 0 {
            return Err(GnubgIdError::BadBoard(format!(
                "both players on point {point}"
            )));
        }
        board[point] = mover - opponent;
    }
    board[25] = an_board[1][24];
    board[0] = an_board[0][24];

    let mover_total: i32 = board[25] + board[1..25].iter().filter(|v| **v > 0).sum::<i32>();
    let opp_total: i32 = board[0] + board[1..25].iter().filter(|v| **v < 0).map(|v| -v).sum::<i32>();
    if mover_total > CHECKERS_PER_PLAYER || opp_total > CHECKERS_PER_PLAYER {
        return Err(GnubgIdError::BadBoard("more than 15 checkers per side".into()));
    }
    Ok(board)
}

/// Encode a 26-int board back into a 14-char Position ID (test inverse
/// and host-side position building).
pub fn encode_position_id(board: &Board) -> Result<String, GnubgIdError> {
    let mut an_board = [[0i32; 25]; 2];
    for point in 1..=POINTS {
        let v = board[point];
        if v > 0 {
            an_board[1][point - 1] = v;
        } else if v < 0 {
            an_board[0][POINTS - point] = -v;
        }
    }
    an_board[1][24] = board[25];
    an_board[0][24] = board[0];

    let mut key = [0u8; POSITION_KEY_BYTES];
    let mut bit = 0usize;
    for player in 0..2 {
        for slot in 0..25 {
            for _ in 0..an_board[player][slot] {
                if bit >= POSITION_KEY_BYTES * 8 {
                    return Err(GnubgIdError::BadBoard("board does not fit a position key".into()));
                }
                key[bit / 8] |= 1 << (bit % 8);
                bit += 1;
            }
            bit += 1; // slot terminator (clear bit)
        }
    }
    Ok(STANDARD_NO_PAD.encode(key))
}

/// MoveHint.GnubgPositionId storage form: the same 10 key bytes as the
/// position id, but padded standard base64 (16 chars, e.g.
/// "4HPwATDgc/ABMA==") — matching how the platform persists them.
pub fn position_id_storage_base64(position_id: &str) -> Result<String, GnubgIdError> {
    let key = decode_id(position_id, POSITION_ID_LEN, "position id")?;
    Ok(STANDARD.encode(key))
}

/// gnubg cube owner as the mover-relative protocol notion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CubeOwner {
    Centered,
    Mover,
    Opponent,
}

/// Decoded match state, oriented to the player on roll (gnubg's fMove
/// player — the same player whose perspective the position id uses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchContext {
    pub cube_value: u32,
    pub cube_owner: CubeOwner,
    pub mover: u8,
    pub crawford: bool,
    pub jacoby: bool,
    pub match_length: u32,
    pub mover_score: u32,
    pub opponent_score: u32,
    pub die1: u8,
    pub die2: u8,
    pub doubled: bool,
    pub game_state: u8,
    pub resigned: u8,
    pub turn: u8,
}

impl MatchContext {
    pub fn is_money(&self) -> bool {
        self.match_length == 0
    }
    /// Points the mover needs; 0 in money play (bgsage convention).
    pub fn away1(&self) -> u32 {
        if self.is_money() { 0 } else { self.match_length - self.mover_score }
    }
    pub fn away2(&self) -> u32 {
        if self.is_money() { 0 } else { self.match_length - self.opponent_score }
    }
}

fn get_bits(key: &[u8], bit_pos: usize, n_bits: usize) -> u32 {
    let mut value = 0u32;
    for i in 0..n_bits {
        let j = bit_pos + i;
        if key[j / 8] & (1 << (j % 8)) != 0 {
            value |= 1 << i;
        }
    }
    value
}

fn set_bits(key: &mut [u8], bit_pos: usize, n_bits: usize, value: u32) {
    for i in 0..n_bits {
        if value & (1 << i) != 0 {
            let j = bit_pos + i;
            key[j / 8] |= 1 << (j % 8);
        }
    }
}

/// Decode a 12-char GnuBG Match ID (gnubg matchid.c bit layout).
pub fn decode_match_id(match_id: &str) -> Result<MatchContext, GnubgIdError> {
    let key = decode_id(match_id, MATCH_ID_LEN, "match id")?;

    let cube_value = 1u32 << get_bits(&key, 0, 4);
    let owner_raw = get_bits(&key, 4, 2);
    let mover = get_bits(&key, 6, 1) as u8;
    let crawford = get_bits(&key, 7, 1) == 1;
    let game_state = get_bits(&key, 8, 3) as u8;
    let turn = get_bits(&key, 11, 1) as u8;
    let doubled = get_bits(&key, 12, 1) == 1;
    let resigned = get_bits(&key, 13, 2) as u8;
    let die1 = get_bits(&key, 15, 3) as u8;
    let die2 = get_bits(&key, 18, 3) as u8;
    let match_length = get_bits(&key, 21, 15);
    let score0 = get_bits(&key, 36, 15);
    let score1 = get_bits(&key, 51, 15);
    // Bit 66 stores the INVERSE: set means Jacoby is NOT in use.
    let jacoby = get_bits(&key, 66, 1) == 0;

    let cube_owner = if owner_raw != 0 && owner_raw != 1 {
        CubeOwner::Centered
    } else if owner_raw as u8 == mover {
        CubeOwner::Mover
    } else {
        CubeOwner::Opponent
    };

    let (mover_score, opponent_score) = if mover == 0 { (score0, score1) } else { (score1, score0) };

    Ok(MatchContext {
        cube_value,
        cube_owner,
        mover,
        crawford,
        jacoby,
        match_length,
        mover_score,
        opponent_score,
        die1,
        die2,
        doubled,
        game_state,
        resigned,
        turn,
    })
}

/// Encode a MatchContext back to a 12-char Match ID (test inverse).
pub fn encode_match_id(ctx: &MatchContext) -> String {
    let mut key = [0u8; MATCH_KEY_BYTES];

    let mut log_cube = 0u32;
    let mut cube = ctx.cube_value;
    while cube > 1 {
        cube >>= 1;
        log_cube += 1;
    }
    set_bits(&mut key, 0, 4, log_cube);

    let owner_raw = match ctx.cube_owner {
        CubeOwner::Centered => 3,
        CubeOwner::Mover => ctx.mover as u32,
        CubeOwner::Opponent => 1 - ctx.mover as u32,
    };
    set_bits(&mut key, 4, 2, owner_raw);
    set_bits(&mut key, 6, 1, ctx.mover as u32);
    set_bits(&mut key, 7, 1, ctx.crawford as u32);
    set_bits(&mut key, 8, 3, ctx.game_state as u32);
    set_bits(&mut key, 11, 1, ctx.turn as u32);
    set_bits(&mut key, 12, 1, ctx.doubled as u32);
    set_bits(&mut key, 13, 2, ctx.resigned as u32);
    let (hi, lo) = if ctx.die1 >= ctx.die2 { (ctx.die1, ctx.die2) } else { (ctx.die2, ctx.die1) };
    set_bits(&mut key, 15, 3, hi as u32);
    set_bits(&mut key, 18, 3, lo as u32);
    set_bits(&mut key, 21, 15, ctx.match_length);
    let (s0, s1) = if ctx.mover == 0 {
        (ctx.mover_score, ctx.opponent_score)
    } else {
        (ctx.opponent_score, ctx.mover_score)
    };
    set_bits(&mut key, 36, 15, s0);
    set_bits(&mut key, 51, 15, s1);
    set_bits(&mut key, 66, 1, (!ctx.jacoby) as u32);

    STANDARD_NO_PAD.encode(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTING_BOARD: Board = [
        0, -2, 0, 0, 0, 0, 5, 0, 3, 0, 0, 0, -5, 5, 0, 0, 0, -3, 0, -5, 0, 0, 0, 0, 2, 0,
    ];
    const STARTING_POSITION_ID: &str = "4HPwATDgc/ABMA";

    #[test]
    fn starting_position_decodes() {
        assert_eq!(decode_position_id(STARTING_POSITION_ID).unwrap(), STARTING_BOARD);
    }

    #[test]
    fn starting_position_encodes() {
        assert_eq!(encode_position_id(&STARTING_BOARD).unwrap(), STARTING_POSITION_ID);
    }

    #[test]
    fn position_round_trip_random_boards() {
        // Deterministic LCG so the test needs no rand dependency.
        let mut state = 0x4711u64;
        let mut next = move |bound: i32| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((state >> 33) as i32).rem_euclid(bound)
        };
        for _ in 0..200 {
            let mut board = [0i32; BOARD_SIZE];
            for (sign, bar) in [(1i32, 25usize), (-1i32, 0usize)] {
                let mut remaining = next(16);
                let bar_count = next(remaining.min(3) + 1);
                board[bar] = bar_count;
                remaining -= bar_count;
                while remaining > 0 {
                    let point = 1 + next(24) as usize;
                    if board[point] * sign < 0 {
                        continue;
                    }
                    let count = 1 + next(remaining.min(5));
                    board[point] += sign * count;
                    remaining -= count;
                }
            }
            let id = encode_position_id(&board).unwrap();
            assert_eq!(decode_position_id(&id).unwrap(), board);
        }
    }

    #[test]
    fn money_match_context_round_trips() {
        let ctx = MatchContext {
            cube_value: 1,
            cube_owner: CubeOwner::Centered,
            mover: 1,
            crawford: false,
            jacoby: true,
            match_length: 0,
            mover_score: 0,
            opponent_score: 0,
            die1: 0,
            die2: 0,
            doubled: false,
            game_state: 1,
            resigned: 0,
            turn: 1,
        };
        let decoded = decode_match_id(&encode_match_id(&ctx)).unwrap();
        assert_eq!(decoded, ctx);
        assert!(decoded.is_money());
        assert_eq!((decoded.away1(), decoded.away2()), (0, 0));
    }

    #[test]
    fn match_context_with_cube_round_trips() {
        let ctx = MatchContext {
            cube_value: 4,
            cube_owner: CubeOwner::Mover,
            mover: 0,
            crawford: false,
            jacoby: false,
            match_length: 7,
            mover_score: 3,
            opponent_score: 1,
            die1: 5,
            die2: 2,
            doubled: false,
            game_state: 1,
            resigned: 0,
            turn: 0,
        };
        let decoded = decode_match_id(&encode_match_id(&ctx)).unwrap();
        assert_eq!(decoded, ctx);
        assert_eq!((decoded.away1(), decoded.away2()), (4, 6));
    }

    #[test]
    fn crawford_survives_round_trip() {
        let ctx = MatchContext {
            cube_value: 1,
            cube_owner: CubeOwner::Centered,
            mover: 0,
            crawford: true,
            jacoby: false,
            match_length: 9,
            mover_score: 8,
            opponent_score: 5,
            die1: 0,
            die2: 0,
            doubled: false,
            game_state: 1,
            resigned: 0,
            turn: 0,
        };
        assert!(decode_match_id(&encode_match_id(&ctx)).unwrap().crawford);
    }

    #[test]
    fn storage_base64_is_padded_form_of_same_bytes() {
        assert_eq!(
            position_id_storage_base64(STARTING_POSITION_ID).unwrap(),
            "4HPwATDgc/ABMA=="
        );
    }

    #[test]
    fn wrong_lengths_rejected() {
        assert!(decode_position_id("4HPwATDgc/ABM").is_err());
        assert!(decode_match_id("cAgAAAAAAAA").is_err());
    }
}
