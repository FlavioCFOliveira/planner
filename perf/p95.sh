#!/bin/sh
# perf/p95.sh: the server-side latency percentiles of a performance run (testing.md,
# perf/p95.sh; NFR-PERF-003, T6).
#
# Usage: perf/p95.sh [--from RFC3339] [--to RFC3339] [LOG]
#
# Reads the server's stdout, the file LOG or standard input: newline-delimited JSON written by
# tracing-subscriber's Json formatter (operations.md O2), the event fields under `fields`, and
# `target`, `timestamp` and `level` top-level. Keeps the lines of target `planner::request`
# whose `timestamp` lies in [from, to), classifies each by method and route template as
# perf/load.js names its operations (`simple`, `list`, else `other`), and prints one JSON
# object with the nearest-rank percentiles (count, p50, p90, p95, p99, max) per kind and per
# route, and the count per status.
#
# Exit status: 0 when the `simple` p95 is below 200 ms (NFR-PERF-003); 1 when it is 200 ms or
# more, or when no `simple` line was found; 2 on a usage or input error.
#
# Dependencies: POSIX sh and python3, standard library only, run isolated (-I).

set -eu

if ! command -v python3 >/dev/null 2>&1; then
    echo 'p95.sh: python3 is required' >&2
    exit 2
fi

program=$(cat <<'PY'
import json
import math
import re
import sys
from datetime import datetime, timezone

USAGE = "usage: perf/p95.sh [--from RFC3339] [--to RFC3339] [LOG]"

# The classification of perf/load.js (testing.md, perf/p95.sh): the two change together. Route
# templates as MatchedPath gives them, the /api/v1 prefix removed.
SIMPLE = {
    ("POST", "/projects/{p}/workitems"),
    ("GET", "/projects/{p}/workitems/{id}"),
    ("PATCH", "/projects/{p}/workitems/{id}"),
    ("DELETE", "/projects/{p}/workitems/{id}"),
    ("POST", "/projects/{p}/workitems/{id}/comments"),
    ("PUT", "/projects/{p}/workitems/{id}/tags/{tag_id}"),
    ("POST", "/projects/{p}/boards/{id}/moves"),
    ("POST", "/projects/{p}/workitems/{id}/close"),
    ("POST", "/projects/{p}/workitems/{id}/reopen"),
    ("POST", "/projects/{p}/sprints"),
    ("POST", "/projects/{p}/sprints/{id}/activate"),
    ("POST", "/projects/{p}/sprints/{id}/close"),
    ("POST", "/projects/{p}/releases"),
    ("POST", "/projects/{p}/releases/{id}/release"),
}
LIST = {
    ("GET", "/projects/{p}/workitems"),
    ("GET", "/projects/{p}/workitems/{id}/comments"),
    ("GET", "/projects/{p}/audit"),
    ("GET", "/projects/{p}/boards/{id}"),
}
KINDS = ("simple", "list", "other")
PREFIX = "/api/v1"

RFC3339 = re.compile(
    r"^(\d{4}-\d{2}-\d{2})[Tt](\d{2}:\d{2}:\d{2})(\.\d+)?([Zz]|[+-]\d{2}:\d{2})$"
)


def fail(message):
    print(f"p95.sh: {message}", file=sys.stderr)
    sys.exit(2)


def instant(text):
    """An RFC 3339 date-time as an aware datetime, or None."""
    if not isinstance(text, str):
        return None
    match = RFC3339.match(text)
    if not match:
        return None
    day, clock, fraction, offset = match.groups()
    # datetime takes at most six fractional digits.
    fraction = (fraction or ".0")[1:][:6].ljust(6, "0")
    offset = "+00:00" if offset in ("Z", "z") else offset
    try:
        return datetime.fromisoformat(f"{day}T{clock}.{fraction}{offset}")
    except ValueError:
        return None


def nearest_rank(ordered, p):
    """The p-th percentile of the sorted list `ordered`: rank ceil(p/100 * n), 1-based."""
    return ordered[max(1, math.ceil(p / 100 * len(ordered))) - 1]


def statistics(latencies, statuses):
    ordered = sorted(latencies)
    stats = {"count": len(ordered)}
    for name, p in (("p50", 50), ("p90", 90), ("p95", 95), ("p99", 99)):
        stats[name] = nearest_rank(ordered, p) if ordered else None
    stats["max"] = ordered[-1] if ordered else None
    stats["statuses"] = {str(k): statuses[k] for k in sorted(statuses)}
    return stats


def arguments(argv):
    bounds = {"--from": None, "--to": None}
    path = None
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in bounds:
            if i + 1 >= len(argv):
                fail(f"{arg} needs a value; {USAGE}")
            parsed = instant(argv[i + 1])
            if parsed is None:
                fail(f"{arg} is not an RFC 3339 date-time: {argv[i + 1]!r}")
            bounds[arg] = (argv[i + 1], parsed)
            i += 2
        elif arg in ("-h", "--help"):
            print(USAGE)
            sys.exit(2)
        elif arg.startswith("-") and arg != "-":
            fail(f"unknown option {arg}; {USAGE}")
        elif path is None:
            path = arg
            i += 1
        else:
            fail(f"more than one log file; {USAGE}")
    return bounds["--from"], bounds["--to"], path


def main():
    start, end, path = arguments(sys.argv[1:])
    try:
        stream = sys.stdin if path in (None, "-") else open(path, encoding="utf-8", errors="replace")
    except OSError as error:
        fail(f"cannot read {path}: {error.strerror}")
    skipped = 0
    unclassified = 0
    by_kind = {kind: ([], {}) for kind in KINDS}
    by_route = {}
    with stream:
        for line in stream:
            line = line.strip()
            if not line:
                continue
            try:
                event = json.loads(line)
            except ValueError:
                skipped += 1
                continue
            if not isinstance(event, dict):
                skipped += 1
                continue
            if event.get("target") != "planner::request":
                continue
            at = instant(event.get("timestamp"))
            if start is not None and (at is None or at < start[1]):
                continue
            if end is not None and (at is None or at >= end[1]):
                continue
            fields = event.get("fields") if isinstance(event.get("fields"), dict) else {}
            route = fields.get("route")
            latency = fields.get("latency_ms")
            if not isinstance(route, str) or not isinstance(latency, (int, float)) \
                    or isinstance(latency, bool):
                unclassified += 1
                continue
            method = str(fields.get("method", ""))
            template = route[len(PREFIX):] if route.startswith(PREFIX + "/") else route
            key = (method, template)
            kind = "simple" if key in SIMPLE else "list" if key in LIST else "other"
            status = fields.get("status")
            for latencies, statuses in (by_kind[kind], by_route.setdefault(
                    (kind, method, route), ([], {}))):
                latencies.append(latency)
                statuses[status] = statuses.get(status, 0) + 1
    kinds = {kind: statistics(*by_kind[kind]) for kind in KINDS}
    every, every_status = [], {}
    for kind in KINDS:
        every.extend(by_kind[kind][0])
        for status, count in by_kind[kind][1].items():
            every_status[status] = every_status.get(status, 0) + count
    kinds["all"] = statistics(every, every_status)
    routes = []
    for (kind, method, route), (latencies, statuses) in by_route.items():
        item = {"kind": kind, "method": method, "route": route}
        item.update(statistics(latencies, statuses))
        routes.append(item)
    routes.sort(key=lambda r: (KINDS.index(r["kind"]), -(r["p95"] or 0), r["route"], r["method"]))
    window = None
    if start is not None or end is not None:
        window = {"from": start[0] if start else None, "to": end[0] if end else None}
    json.dump(
        {
            "window": window,
            "skipped": skipped,
            "unclassified": unclassified,
            "kinds": kinds,
            "routes": routes,
        },
        sys.stdout,
        indent=2,
    )
    sys.stdout.write("\n")
    simple = kinds["simple"]
    sys.exit(0 if simple["count"] > 0 and simple["p95"] < 200 else 1)


main()
PY
)

exec python3 -I -c "$program" "$@"
