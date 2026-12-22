// SPDX-License-Identifier: MIT
//! GNU Backgammon as a referee.
//!
//! The two files in `tests/data` hold what gnubg (67fbf702, Kazaross-XG2)
//! reports at 0-ply: the five probabilities its network produced, and the
//! cubeful numbers it derived from them. `gnubg_0ply_grid.tsv` is twelve
//! positions — contact, races and a bear-off — each at money play and at
//! every score up to 7-away 7-away and a spread of longer ones, under every
//! cube state. `gnubg_0ply_wide.tsv` is 220 positions, each under 28 cube
//! and score states drawn at random. A 0-ply cubeful
//! evaluation is exactly the step this crate implements, so given the same
//! five probabilities, the same cube, the same score and the same table, the
//! two must agree. gnubg computes in single precision, which sets the
//! tolerance.
//!
//! The file is a program's output, not its source: nothing here was written
//! from gnubg's code.

use bep_protocol::gnubg_ids::decode_position_id;
use janowski_cube::efficiency::BOARD_POINTS;
use janowski_cube::{
    classify, cube_decision, Cube, CubeAction, CubeDecision, CubeEfficiency, CubeOwner, Game,
    MatchScore, Probabilities,
};

const GRID: &str = include_str!("data/gnubg_0ply_grid.tsv");
const WIDE: &str = include_str!("data/gnubg_0ply_wide.tsv");
const FIXTURES: [(&str, &str); 2] = [("grid", GRID), ("wide", WIDE)];

/// gnubg's `cubedecision` values, as its C API numbers them.
mod gnubg_decision {
    pub const DOUBLE_TAKE: i32 = 0;
    pub const DOUBLE_PASS: i32 = 1;
    pub const NODOUBLE_TAKE: i32 = 2;
    pub const TOOGOOD_TAKE: i32 = 3;
    pub const TOOGOOD_PASS: i32 = 4;
    pub const REDOUBLE_TAKE: i32 = 7;
    pub const REDOUBLE_PASS: i32 = 8;
    pub const NO_REDOUBLE_TAKE: i32 = 9;
    pub const TOOGOODRE_TAKE: i32 = 10;
    pub const TOOGOODRE_PASS: i32 = 11;
    pub const NODOUBLE_DEADCUBE: i32 = 13;
    pub const NO_REDOUBLE_DEADCUBE: i32 = 14;
    pub const NOT_AVAILABLE: i32 = 15;
    pub const OPTIONAL_DOUBLE_TAKE: i32 = 16;
    pub const OPTIONAL_REDOUBLE_TAKE: i32 = 17;
    pub const OPTIONAL_DOUBLE_PASS: i32 = 19;
    pub const OPTIONAL_REDOUBLE_PASS: i32 = 20;
}

struct Vector {
    line: String,
    position_id: String,
    cube: Cube,
    game: Game,
    probabilities: Probabilities,
    cubeless: f64,
    no_double_native: f64,
    double_take_native: f64,
    no_double: f64,
    double_take: f64,
    double_pass: f64,
    decision: i32,
}

fn vectors() -> Vec<Vector> {
    FIXTURES.iter().flat_map(|(name, text)| read(name, text)).collect()
}

fn read(fixture: &str, text: &str) -> Vec<Vector> {
    let mut lines = text.lines().enumerate();
    let (_, header) = lines.next().expect("the fixture has a header");
    let columns: Vec<&str> = header.split('\t').collect();
    lines
        .map(|(index, line)| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), columns.len(), "line {}", index + 1);
            let field = |name: &str| {
                fields[columns.iter().position(|c| *c == name).unwrap_or_else(|| panic!("no column {name}"))]
            };
            let number = |name: &str| field(name).parse::<f64>().unwrap_or_else(|e| panic!("{name}: {e}"));
            let integer = |name: &str| field(name).parse::<u32>().unwrap_or_else(|e| panic!("{name}: {e}"));
            let owner = match field("owner") {
                "c" => CubeOwner::Centered,
                "m" => CubeOwner::Mover,
                "o" => CubeOwner::Opponent,
                other => panic!("owner {other:?}"),
            };
            let length = integer("match_length");
            let game = if length == 0 {
                Game::Money { jacoby: integer("jacoby") == 1 }
            } else {
                Game::Match(
                    MatchScore::new(
                        length - integer("mover_score"),
                        length - integer("opponent_score"),
                        integer("crawford") == 1,
                    )
                    .expect("a score in the table"),
                )
            };
            Vector {
                line: format!("{fixture}:{}", index + 1),
                position_id: field("position_id").to_string(),
                cube: Cube::new(integer("cube"), owner).expect("a cube"),
                game,
                probabilities: Probabilities::new(
                    number("win"),
                    number("win_gammon"),
                    number("win_backgammon"),
                    number("lose_gammon"),
                    number("lose_backgammon"),
                )
                .expect("probabilities"),
                cubeless: number("cubeless"),
                no_double_native: number("no_double_native"),
                double_take_native: number("double_take_native"),
                no_double: number("no_double"),
                double_take: number("double_take"),
                double_pass: number("double_pass"),
                decision: field("decision").parse().expect("a decision"),
            }
        })
        .collect()
}

/// The two sides of a position id, each from its own point of view.
fn sides(position_id: &str) -> ([u8; BOARD_POINTS], [u8; BOARD_POINTS]) {
    let board = decode_position_id(position_id).expect("a position id");
    let mut mover = [0u8; BOARD_POINTS];
    let mut opponent = [0u8; BOARD_POINTS];
    for point in 1..=24 {
        let count = board[point];
        if count > 0 {
            mover[point - 1] = count as u8;
        } else if count < 0 {
            opponent[24 - point] = (-count) as u8;
        }
    }
    mover[24] = board[25] as u8;
    opponent[24] = board[0] as u8;
    (mover, opponent)
}

fn ours(vector: &Vector) -> CubeDecision {
    let (mover, opponent) = sides(&vector.position_id);
    let class = classify(&mover, &opponent).expect("a live position");
    cube_decision(
        &vector.probabilities,
        &vector.cube,
        &vector.game,
        CubeEfficiency::for_class(class),
    )
    .unwrap_or_else(|e| panic!("line {}: {e}", vector.line))
}

/// gnubg's decision reduced to what this crate distinguishes.
fn referee_action(decision: i32) -> Option<&'static str> {
    use gnubg_decision::*;
    Some(match decision {
        DOUBLE_TAKE | REDOUBLE_TAKE => "double, take",
        DOUBLE_PASS | REDOUBLE_PASS => "double, pass",
        NODOUBLE_TAKE | NO_REDOUBLE_TAKE => "no double",
        TOOGOOD_TAKE | TOOGOODRE_TAKE => "too good, take",
        TOOGOOD_PASS | TOOGOODRE_PASS => "too good, pass",
        NODOUBLE_DEADCUBE | NO_REDOUBLE_DEADCUBE => "dead cube",
        NOT_AVAILABLE => "not available",
        // "Optional" is gnubg's name for a tie between doubling and not;
        // either answer is right, so these are not compared.
        OPTIONAL_DOUBLE_TAKE | OPTIONAL_REDOUBLE_TAKE | OPTIONAL_DOUBLE_PASS
        | OPTIONAL_REDOUBLE_PASS => return None,
        other => panic!("gnubg decision {other} is not one this fixture should hold"),
    })
}

fn our_action(action: CubeAction) -> &'static str {
    use janowski_cube::Response::*;
    match action {
        CubeAction::Double(Take) => "double, take",
        CubeAction::Double(Pass) => "double, pass",
        CubeAction::NoDouble => "no double",
        CubeAction::TooGoodToDouble(Take) => "too good, take",
        CubeAction::TooGoodToDouble(Pass) => "too good, pass",
        CubeAction::DeadCube => "dead cube",
        CubeAction::NotAvailable => "not available",
    }
}

/// gnubg works in single precision; its numbers carry about seven digits.
const NATIVE_TOLERANCE: f64 = 2e-6;
/// The money-scale equities of a match score divide by the difference of two
/// match winning chances, which is small at lopsided scores and magnifies
/// single-precision noise by its inverse.
const NORMALISED_TOLERANCE: f64 = 2e-4;
/// Closer than this, doubling and not doubling are the same decision and the
/// two programs may name either.
const TIE: f64 = 1e-5;

/// The no-double and double/take values in the unit gnubg computes them in:
/// equity for money, match winning chance for a match.
#[test]
fn the_cubeful_values_are_gnubgs() {
    let vectors = vectors();
    assert!(vectors.len() > 12_000, "both fixtures are all there");
    let mut worst = 0.0f64;
    for vector in &vectors {
        let decision = ours(vector);
        let (no_double, double_take) = match decision.match_winning_chances {
            Some(chances) => (chances.no_double, chances.double_take),
            None => (decision.no_double, decision.double_take),
        };
        for (name, ours, theirs) in [
            ("no double", no_double, vector.no_double_native),
            ("double/take", double_take, vector.double_take_native),
        ] {
            let error = (ours - theirs).abs();
            worst = worst.max(error);
            assert!(
                error <= NATIVE_TOLERANCE,
                "line {} {} {:?} {:?}: {name} is {ours}, gnubg has {theirs}",
                vector.line, vector.position_id, vector.game, vector.cube
            );
        }
    }
    println!("{} vectors, worst difference {worst:.2e}", vectors.len());
}

/// The same values on the money scale, where double/pass is +1 — what a host
/// is shown.
#[test]
fn the_normalised_equities_are_gnubgs() {
    for vector in vectors() {
        let decision = ours(&vector);
        for (name, ours, theirs) in [
            ("cubeless", decision.cubeless, vector.cubeless),
            ("no double", decision.no_double, vector.no_double),
            ("double/take", decision.double_take, vector.double_take),
            ("double/pass", decision.double_pass, vector.double_pass),
        ] {
            assert!(
                (ours - theirs).abs() <= NORMALISED_TOLERANCE,
                "line {} {} {:?} {:?}: {name} is {ours}, gnubg has {theirs}",
                vector.line, vector.position_id, vector.game, vector.cube
            );
        }
    }
}

/// And the decision those equities lead to. Where two of the three equities
/// coincide the programs may name either side of the tie; everywhere else
/// they must name the same action.
#[test]
fn the_cube_action_is_gnubgs() {
    let (mut compared, mut ties) = (0, 0);
    for vector in vectors() {
        let Some(theirs) = referee_action(vector.decision) else { continue };
        let decision = ours(&vector);
        compared += 1;
        if our_action(decision.action) == theirs {
            continue;
        }
        let tied = (decision.no_double - decision.double_take).abs() < TIE
            || (decision.no_double - decision.double_pass).abs() < TIE
            || (decision.double_take - decision.double_pass).abs() < TIE;
        assert!(
            tied,
            "line {} {} {:?} {:?}: {} here, {theirs} in gnubg (nd {} dt {} dp {})",
            vector.line, vector.position_id, vector.game, vector.cube,
            our_action(decision.action), decision.no_double, decision.double_take, decision.double_pass
        );
        ties += 1;
    }
    println!("{compared} decisions compared, {ties} of them ties named differently");
    assert!(compared > 12_000, "only {compared} decisions were compared");
    assert!(ties * 100 < compared, "{ties} ties is too many to be noise");
}

/// The positions in the fixtures cover every class the efficiency depends on.
#[test]
fn the_fixture_covers_contact_races_and_a_bear_off() {
    use janowski_cube::PositionClass;
    let mut classes = std::collections::BTreeSet::new();
    for vector in vectors() {
        let (mover, opponent) = sides(&vector.position_id);
        classes.insert(match classify(&mover, &opponent).expect("a live position") {
            PositionClass::Contact => "contact",
            PositionClass::Race { .. } => "race",
            PositionClass::BearOff => "bear-off",
        });
    }
    assert_eq!(classes.into_iter().collect::<Vec<_>>(), ["bear-off", "contact", "race"]);
}
