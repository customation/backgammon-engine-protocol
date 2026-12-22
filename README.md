# Backgammon Engine Protocol (BEP)

A wire protocol between backgammon analysis **engines** and **hosts**
(GUIs, servers, pipelines) — the role UCI plays for chess. An engine is
a standalone executable; a host spawns it and speaks JSON-RPC 2.0 over
stdin/stdout with LSP-style `Content-Length` framing.

- **[PROTOCOL.md](PROTOCOL.md)** — the normative specification (draft 0.1).
- **[protocol-rs/](protocol-rs)** — reference implementation library
  (Rust, MIT): framing, JSON-RPC message layer, contract payload types,
  GnuBG Position/Match ID codecs.
- **[conformance/](conformance)** — a runner that exercises any engine
  binary against the spec: handshake shape, all four evaluation methods
  per advertised level, error codes, shutdown discipline.
- **[mock-engine/](mock-engine)** — a trivial protocol-complete engine
  (fixed fake evaluations) for testing hosts without weights or real
  engines.
- **[janowski-cube/](janowski-cube)** — cubeful equities and cube
  decisions from five cubeless probabilities (Rust, MIT), for engines
  whose networks have no cube of their own. Not part of the wire
  protocol; see its [README](janowski-cube/README.md).

## Why not UCI-style text lines?

Backgammon answers are structurally richer than chess answers: ranked
move lists carrying five probabilities, two equities, notation and rank
per alternative; cube decisions with ND/DT/DP equities; match-play
context. BEP keeps UCI's architecture (standalone engine process,
capability handshake, independent engine releases) but borrows its
plumbing from the Language Server Protocol world: typed JSON payloads,
request ids that make progress and cancellation correlate to a specific
request, real error objects.

Positions travel as GnuBG Position IDs and match state as GnuBG Match
IDs — no other board representation appears on the wire.

## Implementations

Engines (separate repositories, engine-appropriate licenses):

- **sage-engine-server** (AGPL-3.0-or-later) — the
  [Open Sage](https://github.com/markbgsage/bgsage) engine as a BEP
  daemon.
- **gnubg-engine-server** (GPL-3.0-or-later) — GNU Backgammon as a BEP
  daemon.

The evaluation payloads are the GammonBase evaluation contract, which
also runs in production over a cloud message bus — the protocol was
born with independent implementations on two transports, and the
engines above are held to numeric parity with the cloud evaluators.

## Conformance

```
python3 conformance/run_conformance.py -- <engine-binary> [engine args...]
```

Quick mode runs every advertised ply-kind level through all four
methods and non-ply levels through `evaluatePosition` (with small
`levelOptions` overrides where the level is configurable); `--thorough`
runs everything as advertised. See PROTOCOL.md §7 for what conformance
means.

## Licensing

- Specification text (PROTOCOL.md, this README): CC-BY-4.0
  ([LICENSE-SPEC](LICENSE-SPEC)), © Sven Thorsen (author). A specification is
  held and credited to its author, not the operating entity.
- All code in this repository (protocol-rs, conformance, mock-engine,
  janowski-cube): MIT ([LICENSE-CODE](LICENSE-CODE)), © Customation AS.
- `janowski-cube/data/Kazaross-XG2.xml` is the Kazaross-XG2 match equity
  table, © 2011 Neil Kazaross, distributed unmodified under the
  permissive notice at the top of that file.

The GnuBG ID codecs are implemented from the publicly documented
formats in the GNU Backgammon manual and verified against published
example IDs — not derived from GNU Backgammon source code.
