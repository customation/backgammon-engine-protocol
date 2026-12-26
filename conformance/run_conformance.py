# SPDX-License-Identifier: MIT
# Copyright (C) 2026 Customation AS
"""Backgammon Engine Protocol conformance runner (PROTOCOL.md §7).

Exercises ANY engine binary over stdio: describe shape, the four
evaluation methods per advertised level (respecting per-level `methods`
exclusions), payload ranges, error codes, shutdown discipline. Engine-
agnostic by design: it checks shapes, ranges and internal consistency,
never specific evaluations.

Usage:
  run_conformance.py [--thorough] [--timeout SECONDS] -- <engine> [args...]

Quick mode (default) runs ply-kind levels through all four methods and
non-ply levels through evaluatePosition only, shrinking configurable
rollouts via levelOptions. --thorough runs every level through every
method it advertises, as-is.
"""

import argparse
import json
import subprocess
import sys
import threading

START_POSITION_ID = "4HPwATDgc/ABMA"
MONEY_MATCH_ID = "cAgAAAAAAAAA"
KINDS = {"ply", "roller", "roller_plus", "roller_plus_plus", "rollout"}
ALL_METHODS = ["evaluatePosition", "evaluateCube", "evaluateMoves", "analyzeMove"]

PROB_FIELDS = ["WinProb", "WinGammon", "WinBackgammon", "LoseGammon", "LoseBackgammon"]


class Client:
    def __init__(self, argv, timeout):
        self.timeout = timeout
        self.process = subprocess.Popen(
            argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=sys.stderr.buffer
        )
        self.next_id = 0
        self.responses = {}
        self.notifications = []
        self.condition = threading.Condition()
        threading.Thread(target=self._read_loop, daemon=True).start()

    def _read_loop(self):
        stream = self.process.stdout
        while True:
            headers = {}
            line = stream.readline()
            if not line:
                return
            while line and line.strip():
                name, _, value = line.decode("ascii").partition(":")
                headers[name.strip().lower()] = value.strip()
                line = stream.readline()
            message = json.loads(stream.read(int(headers["content-length"])))
            with self.condition:
                if "id" in message and ("result" in message or "error" in message):
                    self.responses[message["id"]] = message
                else:
                    self.notifications.append(message)
                self.condition.notify_all()

    def request(self, method, params=None):
        self.next_id += 1
        request_id = self.next_id
        payload = {"jsonrpc": "2.0", "id": request_id, "method": method}
        if params is not None:
            payload["params"] = params
        body = json.dumps(payload).encode("utf-8")
        self.process.stdin.write(b"Content-Length: %d\r\n\r\n%b" % (len(body), body))
        self.process.stdin.flush()
        with self.condition:
            if not self.condition.wait_for(
                lambda: request_id in self.responses, timeout=self.timeout
            ):
                raise TimeoutError(f"no response to {method} (id {request_id})")
            return self.responses.pop(request_id)


class Report:
    def __init__(self):
        self.passed = 0
        self.failures = []

    def check(self, name, condition, detail=""):
        if condition:
            self.passed += 1
        else:
            self.failures.append(name if not detail else f"{name}: {detail}")
            print(f"FAIL {name}: {detail}")

    def section(self, name, fn):
        try:
            fn()
            print(f"ok   {name}")
        except Exception as ex:  # noqa: BLE001 — a runner reports, then exits nonzero
            self.failures.append(f"{name}: {ex}")
            print(f"FAIL {name}: {ex}")


def in_range(value, lo, hi):
    return isinstance(value, (int, float)) and lo <= value <= hi


def base_params(level, **extra):
    return {"positionId": START_POSITION_ID, "matchId": MONEY_MATCH_ID, "level": level, **extra}


def check_position_payload(report, label, result):
    report.check(f"{label}.Equity", in_range(result.get("Equity"), -1, 1), result.get("Equity"))
    report.check(
        f"{label}.CubefulEquity", in_range(result.get("CubefulEquity"), -3, 3),
        result.get("CubefulEquity"),
    )
    for field in PROB_FIELDS:
        report.check(f"{label}.{field}", in_range(result.get(field), 0, 1), result.get(field))


def check_cube_payload(report, label, result):
    report.check(
        f"{label}.RecommendedAction", result.get("RecommendedAction") in (0, 1),
        result.get("RecommendedAction"),
    )
    for field in ("NoDoubleEquity", "TakeEquity", "DropEquity"):
        report.check(f"{label}.{field}", in_range(result.get(field), -3, 3), result.get(field))
    report.check(
        f"{label}.TooGoodToDouble", isinstance(result.get("TooGoodToDouble"), bool),
        result.get("TooGoodToDouble"),
    )


def check_moves_payload(report, label, result):
    report.check(
        f"{label}.dice-canonical",
        result.get("Die1") == 1 and result.get("Die2") == 3,
        (result.get("Die1"), result.get("Die2")),
    )
    alternatives = result.get("Alternatives") or []
    report.check(f"{label}.has-alternatives", len(alternatives) > 0, "empty")
    previous_equity = None
    for index, hint in enumerate(alternatives):
        rank = hint.get("Rank")
        report.check(f"{label}.alt{index}.rank", rank == index + 1, rank)
        report.check(
            f"{label}.alt{index}.notation",
            isinstance(hint.get("MoveNotation"), str) and hint["MoveNotation"],
            hint.get("MoveNotation"),
        )
        equity = hint.get("Equity")
        report.check(f"{label}.alt{index}.equity", in_range(equity, -1, 1), equity)
        error = hint.get("ErrorVsBest")
        report.check(f"{label}.alt{index}.error>=0", in_range(error, 0, 4), error)
        if previous_equity is not None:
            report.check(
                f"{label}.alt{index}.sorted", equity <= previous_equity + 1e-9,
                f"{equity} after {previous_equity}",
            )
        previous_equity = equity
        for field in PROB_FIELDS:
            report.check(f"{label}.alt{index}.{field}", in_range(hint.get(field), 0, 1))
    return alternatives


def run_level(client, report, level, thorough):
    level_id = level["id"]
    methods = level.get("methods") or ALL_METHODS
    is_ply = level.get("kind") == "ply"
    if not thorough and not is_ply:
        methods = [m for m in methods if m == "evaluatePosition"]
        if not methods:
            return
    options = None
    if not thorough and level.get("configurable"):
        options = {"trials": 36}

    def params(**extra):
        p = base_params(level_id, **extra)
        if options is not None:
            p["levelOptions"] = options
        return p

    if "evaluatePosition" in methods:
        response = client.request("evaluatePosition", params())
        report.check(f"{level_id}.position.ok", "result" in response, response.get("error"))
        if "result" in response:
            check_position_payload(report, f"{level_id}.position", response["result"])
    if "evaluateCube" in methods:
        response = client.request("evaluateCube", params())
        report.check(f"{level_id}.cube.ok", "result" in response, response.get("error"))
        if "result" in response:
            check_cube_payload(report, f"{level_id}.cube", response["result"])
    alternatives = []
    if "evaluateMoves" in methods:
        response = client.request("evaluateMoves", params(die1=3, die2=1))
        report.check(f"{level_id}.moves.ok", "result" in response, response.get("error"))
        if "result" in response:
            alternatives = check_moves_payload(report, f"{level_id}.moves", response["result"])
    if "analyzeMove" in methods and alternatives:
        played = alternatives[-1]["MoveNotation"]
        response = client.request("analyzeMove", params(die1=3, die2=1, move=played))
        report.check(f"{level_id}.analyze.ok", "result" in response, response.get("error"))
        if "result" in response:
            result = response["result"]
            report.check(
                f"{level_id}.analyze.best-is-rank-1",
                result.get("Best", {}).get("Rank") == 1,
                result.get("Best", {}).get("Rank"),
            )
            report.check(
                f"{level_id}.analyze.played-present",
                isinstance(result.get("Played"), dict),
            )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--thorough", action="store_true")
    parser.add_argument("--timeout", type=float, default=600.0)
    parser.add_argument("engine", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    argv = [a for a in args.engine if a != "--"]
    if not argv:
        parser.error("engine command required after --")

    client = Client(argv, args.timeout)
    report = Report()

    describe = client.request("describe")
    report.check("describe.ok", "result" in describe, describe.get("error"))
    catalog = describe.get("result", {})
    report.check("describe.protocolVersion", bool(catalog.get("protocolVersion")))
    engine = catalog.get("engine", {})
    for field in ("family", "displayName", "version", "build"):
        report.check(f"describe.engine.{field}", bool(engine.get(field)))
    report.check(
        "describe.maxParallel",
        isinstance(catalog.get("maxParallel"), int) and catalog["maxParallel"] >= 1,
    )
    conventions = catalog.get("conventions", {})
    report.check("describe.plyCounting", conventions.get("plyCounting") in ("xg", "gnubg"))
    report.check("describe.equityConvention", conventions.get("equity") == "contract")
    levels = catalog.get("levels") or []
    report.check("describe.levels-nonempty", len(levels) > 0)
    seen_ids = set()
    for level in levels:
        report.check(f"level.{level.get('id')}.kind", level.get("kind") in KINDS, level.get("kind"))
        report.check(f"level.{level.get('id')}.unique", level.get("id") not in seen_ids)
        seen_ids.add(level.get("id"))

    for level in levels:
        report.section(
            f"level {level['id']}", lambda lvl=level: run_level(client, report, lvl, args.thorough)
        )

    # Error codes (§4) + unknown-method and unknown-notification handling.
    def error_paths():
        response = client.request(
            "evaluatePosition", base_params("no-such-level-conformance-probe"))
        report.check("errors.unknown-level", response.get("error", {}).get("code") == -32001,
                     response)
        response = client.request(
            "evaluatePosition",
            {"positionId": "not-a-position", "matchId": MONEY_MATCH_ID,
             "level": levels[0]["id"]})
        report.check("errors.invalid-id", response.get("error", {}).get("code") == -32002,
                     response)
        response = client.request("noSuchMethodConformanceProbe")
        report.check("errors.unknown-method", response.get("error", {}).get("code") == -32601,
                     response)

    report.section("error codes", error_paths)

    def shutdown():
        response = client.request("shutdown")
        report.check("shutdown.responds", "result" in response, response.get("error"))
        client.process.wait(timeout=30)
        report.check("shutdown.exit-0", client.process.returncode == 0,
                     client.process.returncode)

    report.section("shutdown", shutdown)

    print(f"\n{report.passed} checks passed, {len(report.failures)} failed")
    if report.failures:
        print("CONFORMANCE FAILED")
        sys.exit(1)
    print("CONFORMANT")


if __name__ == "__main__":
    main()
