// SPDX-License-Identifier: MIT
// Copyright (C) 2026 Customation AS
//! bep-mock-engine — a trivial, protocol-complete BEP engine.
//!
//! Serves FIXED fake evaluations (valid shapes and ranges, meaningless
//! numbers) so host authors can develop and test against the protocol
//! without weights or a real engine. Single-threaded: one request at a
//! time, matching its declared maxParallel of 1.

use std::io;

use bep_protocol::contract::{
    error_codes, kinds, methods, Conventions, CubeEvaluation, Describe, EngineIdentity,
    EvaluateParams, Level, MoveAnalysis, MoveHint, MovesEvaluation, PositionEvaluation,
    RolloutParams,
};
use bep_protocol::gnubg_ids::{decode_match_id, decode_position_id, position_id_storage_base64};
use bep_protocol::jsonrpc::{self, codes, FrameSink};
use serde_json::Value;

const PROTOCOL_VERSION: &str = "0.1";
const LEVEL_1PLY: &str = "1ply";
const LEVEL_ROLLOUT: &str = "rollout";
const MOCK_EVALUATED_UTC: &str = "2026-01-01T00:00:00Z";

fn describe() -> Describe {
    Describe {
        protocol_version: PROTOCOL_VERSION.to_string(),
        engine: EngineIdentity {
            family: "mock".to_string(),
            display_name: "BEP Mock Engine".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            build: concat!("bep-mock-engine ", env!("CARGO_PKG_VERSION")).to_string(),
        },
        max_parallel: 1,
        conventions: Conventions {
            ply_counting: "xg".to_string(),
            equity: "contract".to_string(),
        },
        levels: vec![
            Level {
                id: LEVEL_1PLY.to_string(),
                kind: kinds::PLY.to_string(),
                display_name: None,
                ply_depth: Some(1),
                rollout: None,
                methods: None,
                configurable: false,
                supports_progress: false,
                supports_cancel: false,
            },
            Level {
                id: LEVEL_ROLLOUT.to_string(),
                kind: kinds::ROLLOUT.to_string(),
                display_name: None,
                ply_depth: None,
                rollout: Some(RolloutParams {
                    trials: 1296,
                    truncation: 0,
                    variance_reduction: true,
                    // A mock has no real trials; the depths are unstated.
                    checker_ply: None,
                    cube_ply: None,
                }),
                methods: None,
                configurable: true,
                supports_progress: false,
                supports_cancel: false,
            },
        ],
    }
}

fn fixed_position() -> PositionEvaluation {
    PositionEvaluation {
        equity: 0.05,
        cubeful_equity: 0.08,
        win_prob: 0.52,
        win_gammon: 0.15,
        win_backgammon: 0.01,
        lose_gammon: 0.12,
        lose_backgammon: 0.01,
    }
}

fn fixed_hint(position_id: &str, match_id: &str, die1: i32, die2: i32, rank: i32) -> MoveHint {
    let best_equity = 0.20;
    let equity = best_equity - 0.05 * (rank - 1) as f64;
    MoveHint {
        gnubg_position_id: position_id_storage_base64(position_id).unwrap_or_default(),
        gnubg_match_id: match_id.to_string(),
        die1,
        die2,
        evaluation_engine_id: 0,
        plies: 1,
        rank,
        move_notation: if rank == 1 { "8/5 6/5".to_string() } else { "24/23 13/10".to_string() },
        equity,
        error_vs_best: best_equity - equity,
        win_prob: 0.52,
        win_gammon: 0.15,
        win_backgammon: 0.01,
        lose_gammon: 0.12,
        lose_backgammon: 0.01,
        evaluated_utc: MOCK_EVALUATED_UTC.to_string(),
    }
}

fn handle(method: &str, params: &EvaluateParams, id: &Value) -> Value {
    if let Err(e) = decode_position_id(&params.position_id) {
        return jsonrpc::error(Some(id), error_codes::INVALID_ID, &e.to_string());
    }
    if let Err(e) = decode_match_id(&params.match_id) {
        return jsonrpc::error(Some(id), error_codes::INVALID_ID, &e.to_string());
    }
    if params.level != LEVEL_1PLY && params.level != LEVEL_ROLLOUT {
        return jsonrpc::error(
            Some(id),
            error_codes::UNKNOWN_LEVEL,
            &format!("unknown level {:?}", params.level),
        );
    }

    let result = match method {
        methods::EVALUATE_POSITION => serde_json::to_value(fixed_position()),
        methods::EVALUATE_CUBE => serde_json::to_value(CubeEvaluation {
            recommended_action: 0,
            no_double_equity: 0.08,
            take_equity: -0.10,
            drop_equity: 1.0,
            double_take_gain: -0.18,
            double_drop_gain: 0.92,
            too_good_to_double: false,
            cube_efficiency: None,
            our_win_prob: Some(0.52),
            our_gammon_prob: Some(0.15),
            our_backgammon_prob: Some(0.01),
            opp_win_prob: None,
            opp_gammon_prob: None,
            opp_backgammon_prob: None,
        }),
        methods::EVALUATE_MOVES | methods::ANALYZE_MOVE => {
            let (Some(die1), Some(die2)) = (params.die1, params.die2) else {
                return jsonrpc::error(
                    Some(id),
                    codes::INVALID_PARAMS,
                    "die1 and die2 are required",
                );
            };
            let (die1, die2) = if die1 <= die2 { (die1, die2) } else { (die2, die1) };
            let hints: Vec<MoveHint> = (1..=2)
                .map(|rank| fixed_hint(&params.position_id, &params.match_id, die1, die2, rank))
                .collect();
            if method == methods::EVALUATE_MOVES {
                serde_json::to_value(MovesEvaluation { die1, die2, alternatives: hints })
            } else {
                let played = hints
                    .iter()
                    .find(|h| params.played_move.as_deref() == Some(h.move_notation.as_str()))
                    .unwrap_or(&hints[0])
                    .clone();
                serde_json::to_value(MoveAnalysis { played, best: hints[0].clone() })
            }
        }
        _ => unreachable!("dispatch matches evaluation methods only"),
    };
    match result {
        Ok(value) => jsonrpc::success(id, value),
        Err(e) => jsonrpc::error(Some(id), codes::INTERNAL_ERROR, &e.to_string()),
    }
}

fn main() {
    let sink = FrameSink::new(io::stdout());
    let stdin = io::stdin();
    let mut reader: io::StdinLock<'_> = stdin.lock();
    let send = |message: &Value| {
        if let Err(e) = sink.send(message) {
            eprintln!("cannot write to stdout ({e}); exiting");
            std::process::exit(1);
        }
    };

    loop {
        let message = match jsonrpc::read_message(&mut reader) {
            Ok(Some(Ok(message))) => message,
            Ok(Some(Err(parse_error))) => {
                send(&jsonrpc::error(None, codes::PARSE_ERROR, &parse_error.to_string()));
                continue;
            }
            Ok(None) => break,
            Err(io_error) => {
                eprintln!("stdin read failed: {io_error}");
                break;
            }
        };
        match message.method.as_str() {
            methods::DESCRIBE => {
                if let Some(id) = &message.id {
                    match serde_json::to_value(describe()) {
                        Ok(result) => send(&jsonrpc::success(id, result)),
                        Err(e) => {
                            send(&jsonrpc::error(Some(id), codes::INTERNAL_ERROR, &e.to_string()))
                        }
                    }
                }
            }
            methods::SHUTDOWN => {
                if let Some(id) = &message.id {
                    send(&jsonrpc::success(id, Value::Null));
                }
                std::process::exit(0);
            }
            methods::CANCEL => {} // nothing to cancel: evaluations are instant
            methods::EVALUATE_POSITION
            | methods::EVALUATE_CUBE
            | methods::EVALUATE_MOVES
            | methods::ANALYZE_MOVE => {
                let Some(id) = message.id else {
                    eprintln!("{} sent as a notification — ignored", message.method);
                    continue;
                };
                match serde_json::from_value::<EvaluateParams>(
                    message.params.unwrap_or(Value::Null),
                ) {
                    Ok(params) => send(&handle(&message.method, &params, &id)),
                    Err(e) => {
                        send(&jsonrpc::error(Some(&id), codes::INVALID_PARAMS, &e.to_string()))
                    }
                }
            }
            other => {
                if let Some(id) = &message.id {
                    send(&jsonrpc::error(
                        Some(id),
                        codes::METHOD_NOT_FOUND,
                        &format!("unknown method {other:?}"),
                    ));
                }
            }
        }
    }
}
