// SPDX-License-Identifier: MIT
//! Evaluation payload types — PascalCase on the wire, matching the
//! normative golden fixtures (see PROTOCOL.md §4/§5).

use serde::{Deserialize, Serialize};

/// PositionEvaluated data fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PositionEvaluation {
    pub equity: f64,
    pub cubeful_equity: f64,
    pub win_prob: f64,
    pub win_gammon: f64,
    pub win_backgammon: f64,
    pub lose_gammon: f64,
    pub lose_backgammon: f64,
}

/// CubeEvaluated data fields. RecommendedAction: 0 = NoDouble, 1 = Double.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CubeEvaluation {
    pub recommended_action: i32,
    pub no_double_equity: f64,
    pub take_equity: f64,
    pub drop_equity: f64,
    pub double_take_gain: f64,
    pub double_drop_gain: f64,
    pub too_good_to_double: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cube_efficiency: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub our_win_prob: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub our_gammon_prob: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub our_backgammon_prob: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opp_win_prob: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opp_gammon_prob: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opp_backgammon_prob: Option<f64>,
}

/// One ranked move alternative (MoveHint row shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MoveHint {
    /// Base64 of the 10-byte position key (the storage form).
    pub gnubg_position_id: String,
    pub gnubg_match_id: String,
    pub die1: i32,
    pub die2: i32,
    pub evaluation_engine_id: i32,
    pub plies: i32,
    pub rank: i32,
    pub move_notation: String,
    pub equity: f64,
    pub error_vs_best: f64,
    pub win_prob: f64,
    pub win_gammon: f64,
    pub win_backgammon: f64,
    pub lose_gammon: f64,
    pub lose_backgammon: f64,
    pub evaluated_utc: String,
}

/// MovesEvaluated data fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MovesEvaluation {
    pub die1: i32,
    pub die2: i32,
    pub alternatives: Vec<MoveHint>,
}

/// MoveAnalyzed data fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MoveAnalysis {
    pub played: MoveHint,
    pub best: MoveHint,
}

/// Clamp bounds shared by every engine adapter (PROTOCOL.md §5).
pub const EQUITY_MIN: f64 = -1.0;
pub const EQUITY_MAX: f64 = 1.0;
pub const CUBEFUL_MIN: f64 = -3.0;
pub const CUBEFUL_MAX: f64 = 3.0;
pub const PROB_MIN: f64 = 0.0;
pub const PROB_MAX: f64 = 1.0;

/// CubeEvaluation.RecommendedAction values.
pub mod cube_action {
    pub const NO_DOUBLE: i32 = 0;
    pub const DOUBLE: i32 = 1;
}

/// JSON-RPC method names (PROTOCOL.md §2–§6).
pub mod methods {
    pub const DESCRIBE: &str = "describe";
    pub const EVALUATE_POSITION: &str = "evaluatePosition";
    pub const EVALUATE_CUBE: &str = "evaluateCube";
    pub const EVALUATE_MOVES: &str = "evaluateMoves";
    pub const ANALYZE_MOVE: &str = "analyzeMove";
    pub const PROGRESS: &str = "progress";
    pub const CANCEL: &str = "cancel";
    pub const SHUTDOWN: &str = "shutdown";
}

/// The shared analysis-kind taxonomy (level `kind` values, §3).
pub mod kinds {
    pub const PLY: &str = "ply";
    pub const ROLLER: &str = "roller";
    pub const ROLLER_PLUS: &str = "roller_plus";
    pub const ROLLER_PLUS_PLUS: &str = "roller_plus_plus";
    pub const ROLLOUT: &str = "rollout";
}

/// Common request params for the four evaluation methods (§4). Dice are
/// required for evaluateMoves/analyzeMove; `move` for analyzeMove only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateParams {
    pub position_id: String,
    pub match_id: String,
    pub level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_options: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub die1: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub die2: Option<i32>,
    #[serde(default, rename = "move", skip_serializing_if = "Option::is_none")]
    pub played_move: Option<String>,
}

/// progress notification params (§6). `id` echoes the request id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressParams {
    pub id: serde_json::Value,
    pub done: u64,
    pub total: u64,
}

/// cancel notification params (§6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelParams {
    pub id: serde_json::Value,
}

/// Sanitize an engine value onto the contract's range: NaN collapses to
/// zero, infinities and out-of-range values clamp.
pub fn sanitize(value: f64, lo: f64, hi: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(lo, hi)
    }
}

/// describe payload (§3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Describe {
    pub protocol_version: String,
    pub engine: EngineIdentity,
    pub max_parallel: u32,
    pub conventions: Conventions,
    pub levels: Vec<Level>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineIdentity {
    pub family: String,
    pub display_name: String,
    pub version: String,
    pub build: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conventions {
    /// "xg" (1-ply = raw NN) or "gnubg" (0-ply = raw NN). UI labeling only.
    pub ply_counting: String,
    /// Always "contract".
    pub equity: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub id: String,
    /// "ply" | "roller" | "roller_plus" | "roller_plus_plus" | "rollout"
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ply_depth: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rollout: Option<RolloutParams>,
    /// Method names this level answers (§7). Absent = all four.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub methods: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub configurable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_progress: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_cancel: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RolloutParams {
    pub trials: u32,
    pub truncation: u32,
    pub variance_reduction: bool,
    /// In-trial checker-play decision depth, in the engine's declared
    /// ply-counting convention. Omitted when the engine cannot state it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checker_ply: Option<u32>,
    /// In-trial cube-decision depth, same convention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cube_ply: Option<u32>,
}

/// JSON-RPC error codes (§4).
pub mod error_codes {
    pub const EVALUATION_FAILED: i64 = -32000;
    pub const UNKNOWN_LEVEL: i64 = -32001;
    pub const INVALID_ID: i64 = -32002;
    pub const CANCELLED: i64 = -32003;
    pub const TIMEOUT: i64 = -32004;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_hint_serializes_pascal_case() {
        let hint = MoveHint {
            gnubg_position_id: "4HPwATDgc/ABMA==".into(),
            gnubg_match_id: "cAgAAAAAAAAA".into(),
            die1: 1,
            die2: 3,
            evaluation_engine_id: 0,
            plies: 1,
            rank: 1,
            move_notation: "8/5 6/5".into(),
            equity: 0.2148,
            error_vs_best: 0.0,
            win_prob: 0.5547,
            win_gammon: 0.1748,
            win_backgammon: 0.0089,
            lose_gammon: 0.1102,
            lose_backgammon: 0.0038,
            evaluated_utc: "2026-07-13T10:20:30.123456Z".into(),
        };
        let json = serde_json::to_value(&hint).unwrap();
        assert_eq!(json["MoveNotation"], "8/5 6/5");
        assert_eq!(json["ErrorVsBest"], 0.0);
        assert_eq!(json["GnubgPositionId"], "4HPwATDgc/ABMA==");
    }

    #[test]
    fn sanitize_matches_contract() {
        assert_eq!(sanitize(f64::NAN, EQUITY_MIN, EQUITY_MAX), 0.0);
        assert_eq!(sanitize(f64::INFINITY, CUBEFUL_MIN, CUBEFUL_MAX), CUBEFUL_MAX);
        assert_eq!(sanitize(-9.0, EQUITY_MIN, EQUITY_MAX), EQUITY_MIN);
        assert_eq!(sanitize(0.5, EQUITY_MIN, EQUITY_MAX), 0.5);
    }
}
