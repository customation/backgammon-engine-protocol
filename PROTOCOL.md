# Backgammon Engine Protocol — DRAFT 0.1

Status: DRAFT · 2026-07-14 · Author: Sven Thorsen · name pending (working title: "BEP")

A wire protocol between backgammon analysis *engines* and *hosts*
(GUIs, servers, pipelines) — the role UCI plays for chess. An engine is
a standalone executable; a host spawns it and speaks JSON-RPC 2.0 over
stdin/stdout. The evaluation payloads are the GammonBase evaluation
contract, which already has two production implementations (the
GammonBase cloud fleet over SQS, and this protocol's engines over
stdio); the golden fixtures in the bgsage-worker repository are
normative for payload shapes.

## 1. Transport and framing

- JSON-RPC 2.0. One connection = one engine process; stdin carries
  requests/cancellations, stdout carries responses/notifications.
  stderr is free-form engine logging.
- Framing: LSP-style headers — `Content-Length: <bytes>\r\n\r\n<json>`.
  (Line-delimited JSON was rejected: rollout progress payloads and
  large hint lists make unframed lines fragile.)
- Requests may run concurrently; engines declare `maxParallel` in the
  handshake (1 for engines with global state). Hosts MUST NOT exceed it.
- All positions are 14-char GnuBG Position IDs; all match context is
  12-char GnuBG Match IDs. Engines decode at their edge. No other
  board representation appears on the wire.

## 2. Lifecycle

1. Host spawns the engine executable (no arguments required; engines
   MAY accept `--weights-dir` style overrides).
2. Host sends `describe`. Engine answers with its identity and
   capability catalog. Until then, hosts send nothing else.
3. Host sends evaluation requests, cancels, or `shutdown`.
4. On `shutdown` (or stdin EOF) the engine exits 0. Hosts SHOULD send
   `shutdown` and escalate to kill after a grace period.

## 3. describe

Request: `{"method": "describe"}` →

```json
{
  "protocolVersion": "0.1",
  "engine": {
    "family": "bgsage",
    "displayName": "Open Sage",
    "version": "1.2.0",
    "build": "sage-engine-server 0.1.0"
  },
  "maxParallel": 1,
  "conventions": {
    "plyCounting": "xg",              // "xg" (1-ply = raw NN) | "gnubg" (0-ply = raw NN)
    "equity": "contract"               // always "contract": cubeless [-1,1], cubeful [-3,3],
  },                                   // on-roll perspective — see §5
  "levels": [
    {"id": "1ply", "kind": "ply", "plyDepth": 1},
    {"id": "2ply", "kind": "ply", "plyDepth": 2},
    {"id": "3ply", "kind": "ply", "plyDepth": 3},
    {"id": "4ply", "kind": "ply", "plyDepth": 4},
    {"id": "2T", "kind": "roller", "displayName": "Sage 2T",
     "rollout": {"trials": 360, "truncation": 7, "varianceReduction": true,
                 "checkerPly": 2, "cubePly": 2}},
    {"id": "3T", "kind": "roller_plus", "displayName": "Sage 3T",
     "rollout": {"trials": 360, "truncation": 7, "varianceReduction": true,
                 "checkerPly": 3, "cubePly": 3}},
    {"id": "rollout", "kind": "rollout", "configurable": true,
     "rollout": {"trials": 1296, "truncation": 0, "varianceReduction": true},
     "supportsProgress": true, "supportsCancel": true}
  ]
}
```

- `kind` uses the shared taxonomy: `ply` | `roller` | `roller_plus` |
  `roller_plus_plus` |
  `rollout`. Level `id`s are engine-chosen and opaque to hosts.
- `rollout` on a level carries its (default) rollout parameters; on a
  `configurable` level, `levelOptions` overrides them per request.
- `rollout.checkerPly` / `rollout.cubePly` (optional) are the in-trial
  decision depths for checker play and cube decisions — the numbers
  that actually separate a `roller` from a `roller_plus` (2T's 2-ply
  vs 3T's 3-ply decisions above). They are read under the engine's
  declared `conventions.plyCounting` and omitted when an engine cannot
  state them. Finer tuning (late-game ply schedules, truncation-eval
  depth) stays engine-internal behind the opaque level id — hosts
  request levels by id, never reconstruct them.
- `conventions.plyCounting` is informative labeling for UIs; the
  *request* addresses levels by `id`, so no cross-family ply arithmetic
  ever happens on the wire.

## 4. Evaluation methods

Four methods, mirroring the contract's four commands. Params common to
all: `positionId`, `matchId`, `level` (a level id from `describe`),
optional `levelOptions` (only for `configurable` levels — e.g. rollout
trials override).

| Method | Extra params | Result payload |
|---|---|---|
| `evaluatePosition` | — | the PositionEvaluated data fields |
| `evaluateCube` | — | the CubeEvaluated data fields |
| `evaluateMoves` | `die1`, `die2` | the MovesEvaluated data fields (ranked `alternatives`) |
| `analyzeMove` | `die1`, `die2`, `move` | the MoveAnalyzed data fields (`played`, `best`) |

`evaluateMoves` MAY carry `move`, the play that was made. An engine that
lists only some of the legal plays then lists that one too, looked at as
closely as it looks at a play that was made; other engines ignore it.

Payload field names and semantics are exactly the contract's event
data sections (PascalCase keys, MoveHint rows, clamps, rank/error
conventions) — normative via the shared fixtures. Transport/identity
fields of the bus envelope (MessageId, CorrelationId, TenantId, ...)
do NOT appear; JSON-RPC `id` plays that role.

Errors: JSON-RPC error objects. Code `-32000` evaluation failed
(message carries engine detail), `-32001` unknown level, `-32002`
invalid position/match id, `-32003` cancelled, `-32004` timeout.

## 5. Result conventions (normative)

Identical to the platform contract; engines adapt their native
semantics to these:

- Probabilities in [0,1], from the on-roll player's perspective
  (pre-roll) for position/cube; from the mover's post-move perspective
  for move alternatives.
- Cubeless equity clamped [-1,1]; cubeful [-3,3]; NaN → 0, ±Inf →
  clamp, at the engine edge.
- Match-play equities normalized to money-equity space (DP = +1).
- Move alternatives ranked best-first, `Rank` 1-based, `ErrorVsBest =
  best − this`, dice canonicalized `Die1 <= Die2`, notation in gnubg
  style (per-hop, no hit stars, `bar`/`off` lowercase).
- Cube action collapsed to NoDouble(0)/Double(1) + `TooGoodToDouble`;
  ND/DT/DP equities from the offerer's POV.

## 6. Progress and cancellation

- Long evaluations (any level with `supportsProgress`) emit
  notifications: `{"method": "progress", "params": {"id": <request id>,
  "done": 512, "total": 1296}}`.
- Cancellation: `{"method": "cancel", "params": {"id": <request id>}}`
  (notification). The engine finishes or aborts the request with error
  `-32003`. Engines that cannot abort mid-evaluation (plain ply
  levels) MAY complete normally instead.
- `shutdown` is a request; the engine responds, then exits.

## 7. Conformance

An engine is conformant when:
1. `describe` is answered before any evaluation and matches this schema.
2. Every advertised level answers all four methods (or declares
   exclusions per level via `"methods": [...]`).
3. Payloads validate against the shared fixtures' shapes.
4. The reference conformance suite (part of the spec repo; runnable
   against any engine binary) passes.

Hosts are conformant when they never send methods before `describe`,
respect `maxParallel`, and treat unknown notification methods and
unknown result fields as ignorable (engines may extend).
