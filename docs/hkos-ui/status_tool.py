#!/usr/bin/env python3
"""Deterministic CLI helper for HKUX-09-02 backlog and status state management.

Maintains strict compatibility with scripts/hkux-state.py while providing safe,
atomic updates, dependency-DAG ready-queue queries, linked backend-enabling
ticket registration, kit SHA-256 verification, and milestone summaries.
"""
from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import sys
import tempfile
from collections import Counter
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DOC_DIR = Path(__file__).resolve().parent
BACKLOG_PATH = DOC_DIR / "HKOS2-Desktop-Explorer-Adaptive-UI-Backlog.json"
STATUS_PATH = DOC_DIR / "HKOS2-Desktop-Explorer-Adaptive-UI-Status.json"
SHA256_PATH = DOC_DIR / "SHA256SUMS.txt"

ALLOWED_STATUSES = (
    "planned",
    "audited",
    "in_progress",
    "implemented_unverified",
    "verified",
    "verified_existing",
    "partial",
    "blocked",
    "failed",
    "experimental",
    "not_applicable",
)
ALLOWED_STATUS_SET = set(ALLOWED_STATUSES)
VERIFIED_STATUSES = {"verified", "verified_existing"}
PRIORITY_RANK = {"P0": 0, "CONTINUOUS": 1, "P1": 2, "P2": 3}

REQUIRED_TICKET_KEYS = (
    "status",
    "completed_subtickets",
    "actual_source_paths",
    "commit",
    "tests",
    "screenshots",
    "blockers",
    "known_limitations",
)


def utc_now_iso() -> str:
    return dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")


def load_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def atomic_write_json(path: Path, payload: dict[str, Any]) -> None:
    text = json.dumps(payload, indent=2, ensure_ascii=False) + "\n"
    fd, tmp_name = tempfile.mkstemp(prefix=".status_tool_", suffix=".tmp", dir=str(path.parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def verify_kit_hashes(doc_dir: Path = DOC_DIR) -> tuple[bool, list[dict[str, Any]]]:
    sums_file = doc_dir / "SHA256SUMS.txt"
    if not sums_file.is_file():
        raise FileNotFoundError(f"Missing {sums_file}")
    results: list[dict[str, Any]] = []
    all_ok = True
    for lineno, raw in enumerate(sums_file.read_text(encoding="utf-8").splitlines(), start=1):
        line = raw.strip()
        if not line:
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            raise ValueError(f"Malformed SHA256SUMS line {lineno}: {raw!r}")
        expected, rel_name = parts[0].lower(), parts[1].strip()
        target = doc_dir / rel_name
        if not target.is_file():
            all_ok = False
            results.append({"file": rel_name, "expected": expected, "actual": None, "ok": False, "error": "missing"})
            continue
        actual = sha256_file(target).lower()
        ok = actual == expected
        if not ok:
            all_ok = False
        results.append({"file": rel_name, "expected": expected, "actual": actual, "ok": ok})
    return all_ok, results


def validate_and_compute_ready(
    plan: dict[str, Any],
    state: dict[str, Any],
    root: Path = ROOT,
    check_ready_field: bool = True,
) -> list[str]:
    """Validate backlog + status schema and return canonical topological ready queue.

    Enforces every invariant checked by scripts/hkux-state.py.
    """
    if plan.get("schema_version") != 1:
        raise ValueError(f"Unsupported backlog schema_version: {plan.get('schema_version')!r}")
    if state.get("schema_version") != 1:
        raise ValueError(f"Unsupported status schema_version: {state.get('schema_version')!r}")

    tickets = {t["id"]: t for t in plan["tickets"]}
    order = plan["topological_order"]
    status_map = state["tickets"]

    if not (len(tickets) == len(order) == len(plan["tickets"]) == 124):
        raise ValueError(f"Invalid ticket count: tickets={len(tickets)}, order={len(order)}")
    if not (set(order) == set(status_map) == set(tickets)):
        missing = sorted(set(tickets) - set(status_map))
        extra = sorted(set(status_map) - set(tickets))
        raise ValueError(f"Plan and status ticket sets differ (missing={missing}, extra={extra})")

    subs = [s["id"] for t in tickets.values() for s in t["subtickets"]]
    if len(set(subs)) != len(subs) or len(subs) != 303:
        raise ValueError(f"Invalid subticket count: total={len(subs)}, unique={len(set(subs))}")

    links = state.get("added_enabling_tickets")
    if not isinstance(links, list):
        raise ValueError("added_enabling_tickets must be a list")
    seen_link_ids: set[str] = set()
    for item in links:
        eid = item.get("id")
        if not eid or eid in seen_link_ids:
            raise ValueError(f"Duplicate or missing enabling ticket id: {eid!r}")
        seen_link_ids.add(eid)
        if item.get("parent") not in tickets or eid in tickets:
            raise ValueError(f"Invalid enabling ticket parent/id: {eid!r} -> {item.get('parent')!r}")
        estatus = item.get("status")
        if estatus not in ALLOWED_STATUS_SET:
            raise ValueError(f"Invalid enabling ticket status for {eid}: {estatus!r}")
        if estatus in VERIFIED_STATUSES:
            etests = item.get("tests") or []
            if not etests:
                raise ValueError(f"Verified enabling ticket {eid} requires non-empty tests file paths")
            for p in etests:
                if not (root / p).is_file():
                    raise ValueError(f"Enabling ticket {eid} test path does not exist: {p}")
        else:
            if not item.get("next_action"):
                raise ValueError(f"Non-verified enabling ticket {eid} requires next_action")

    seen: set[str] = set()
    verified: set[str] = set()
    queue: list[str] = []

    for key in order:
        t = tickets[key]
        row = status_map[key]
        for req_key in REQUIRED_TICKET_KEYS:
            if req_key not in row:
                raise ValueError(f"Ticket {key} missing required key {req_key!r}")
        deps = set(t["dependencies"])
        if not (deps <= seen):
            raise ValueError(f"Invalid topological order or cycle at {key}: unresolved {sorted(deps - seen)}")
        seen.add(key)

        expected_subs = {s["id"] for s in t["subtickets"]}
        done_subs = set(row["completed_subtickets"])
        if not (done_subs <= expected_subs):
            raise ValueError(f"Ticket {key} has unknown completed_subtickets: {sorted(done_subs - expected_subs)}")
        if row["status"] not in ALLOWED_STATUS_SET:
            raise ValueError(f"Ticket {key} has invalid status: {row['status']!r}")

        pending_links = [
            x["id"] for x in links if x["parent"] == key and x["status"] not in VERIFIED_STATUSES
        ]

        if row["status"] in VERIFIED_STATUSES:
            if done_subs != expected_subs:
                raise ValueError(f"Verified ticket {key} missing subtickets: {sorted(expected_subs - done_subs)}")
            if pending_links:
                raise ValueError(f"Verified ticket {key} still has pending enabling tickets: {pending_links}")
            if row["blockers"]:
                raise ValueError(f"Verified ticket {key} still has blockers: {row['blockers']}")
            if not (deps <= verified):
                raise ValueError(f"Verified ticket {key} has unverified dependencies: {sorted(deps - verified)}")
            if not row["tests"] or not row["actual_source_paths"]:
                raise ValueError(f"Verified ticket {key} requires non-empty tests and actual_source_paths")
            for p in row["tests"] + row["screenshots"] + row["actual_source_paths"]:
                if not (root / p).is_file():
                    raise ValueError(f"Verified ticket {key} references missing file: {p}")
            verified.add(key)
        elif row["status"] in ("blocked", "failed"):
            if not row["blockers"] or not row.get("next_action"):
                raise ValueError(f"Ticket {key} with status {row['status']!r} requires blockers and next_action")
        elif row["status"] == "not_applicable":
            if not row.get("justification"):
                raise ValueError(f"Ticket {key} with status 'not_applicable' requires justification")
        elif deps <= verified:
            queue.extend(pending_links or [key])

    if check_ready_field and state.get("next_ready_tickets") != queue:
        raise ValueError(
            f"Stale next_ready_tickets in status JSON: stored={state.get('next_ready_tickets')} computed={queue}"
        )
    return queue


def dedup_preserve(items: list[str]) -> list[str]:
    seen: set[str] = set()
    out: list[str] = []
    for item in items:
        norm = item.replace("\\", "/") if "/" in item or "\\" in item else item
        if norm not in seen:
            seen.add(norm)
            out.append(norm)
    return out


def cmd_verify_kit(args: argparse.Namespace) -> int:
    ok, rows = verify_kit_hashes()
    if args.json:
        print(json.dumps({"all_ok": ok, "files": rows}, indent=2))
    else:
        for r in rows:
            mark = "PASS" if r["ok"] else "FAIL"
            print(f"[{mark}] {r['file']}  ({r['actual'] or r.get('error')})")
        print(f"Kit SHA-256 verification: {'PASS' if ok else 'FAIL'} ({sum(r['ok'] for r in rows)}/{len(rows)})")
    return 0 if ok else 1


def cmd_validate(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    state = load_json(Path(args.status_file))
    queue = validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=not args.ignore_stale_ready)
    payload = {
        "valid": True,
        "schema_version": state["schema_version"],
        "tickets": len(state["tickets"]),
        "enabling_tickets": len(state["added_enabling_tickets"]),
        "next_ready_tickets": queue,
    }
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        print(
            f"VALID: schema_version={payload['schema_version']}, "
            f"tickets={payload['tickets']}, enabling={payload['enabling_tickets']}, "
            f"ready={len(queue)} ({', '.join(queue[:10])}{'...' if len(queue) > 10 else ''})"
        )
    return 0


def cmd_ready(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    state = load_json(Path(args.status_file))
    queue = validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=False)
    tickets = {t["id"]: t for t in plan["tickets"]}
    links = {x["id"]: x for x in state["added_enabling_tickets"]}
    topo_idx = {tid: idx for idx, tid in enumerate(plan["topological_order"])}

    entries: list[dict[str, Any]] = []
    for item_id in queue:
        if item_id in tickets:
            t = tickets[item_id]
            row = state["tickets"][item_id]
            entry = {
                "id": item_id,
                "kind": "ticket",
                "milestone": t["milestone"],
                "priority": t["priority"],
                "status": row["status"],
                "title": t["title"],
                "dependencies": t["dependencies"],
                "completed_subtickets": len(row["completed_subtickets"]),
                "total_subtickets": len(t["subtickets"]),
                "topo_index": topo_idx[item_id],
            }
        else:
            e = links[item_id]
            parent = tickets[e["parent"]]
            entry = {
                "id": item_id,
                "kind": "enabling",
                "parent": e["parent"],
                "milestone": parent["milestone"],
                "priority": parent["priority"],
                "status": e["status"],
                "title": e.get("title", ""),
                "next_action": e.get("next_action", ""),
                "topo_index": topo_idx[e["parent"]],
            }
        if args.milestone and entry["milestone"] != args.milestone:
            continue
        if args.priority and entry["priority"] != args.priority:
            continue
        entries.append(entry)

    if args.sort == "priority":
        entries.sort(key=lambda x: (PRIORITY_RANK.get(x["priority"], 99), x["topo_index"], 0 if x["kind"] == "enabling" else 1, x["id"]))

    if args.limit:
        entries = entries[: args.limit]

    if args.json:
        print(json.dumps({"ready_count": len(entries), "sort": args.sort, "items": entries}, indent=2))
    else:
        if not entries:
            print("No ready tickets match the filter.")
            return 0
        print(f"Ready queue ({len(entries)} item(s), sorted by {args.sort}):")
        for e in entries:
            if e["kind"] == "ticket":
                print(
                    f"  {e['id']} [{e['milestone']} {e['priority']} {e['status']}] "
                    f"({e['completed_subtickets']}/{e['total_subtickets']} sub) - {e['title']}"
                )
            else:
                print(
                    f"  {e['id']} [ENABLING for {e['parent']} {e['milestone']} {e['priority']} {e['status']}] "
                    f"- {e['title']}"
                )
    return 0


def cmd_summary(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    state = load_json(Path(args.status_file))
    queue = validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=False)
    tickets = {t["id"]: t for t in plan["tickets"]}

    overall_counts = Counter(state["tickets"][tid]["status"] for tid in state["tickets"])
    total_subs = sum(len(t["subtickets"]) for t in plan["tickets"])
    done_subs = sum(len(state["tickets"][tid]["completed_subtickets"]) for tid in state["tickets"])
    verified_total = sum(overall_counts[s] for s in VERIFIED_STATUSES)

    milestones_out = []
    for m in plan["milestones"]:
        counts = Counter(state["tickets"][tid]["status"] for tid in m["tickets"])
        m_verified = sum(counts[s] for s in VERIFIED_STATUSES)
        m_total = len(m["tickets"])
        m_subs_total = sum(len(tickets[tid]["subtickets"]) for tid in m["tickets"])
        m_subs_done = sum(len(state["tickets"][tid]["completed_subtickets"]) for tid in m["tickets"])
        milestones_out.append(
            {
                "id": m["id"],
                "priority": m["priority"],
                "phase": m["phase"],
                "title": m["title"],
                "verified": m_verified,
                "total": m_total,
                "subtickets_done": m_subs_done,
                "subtickets_total": m_subs_total,
                "status_counts": dict(sorted(counts.items())),
            }
        )

    enabling_counts = Counter(e["status"] for e in state["added_enabling_tickets"])
    report = {
        "baseline_commit": state.get("baseline_commit"),
        "last_verified_build": state.get("last_verified_build"),
        "updated_at": state.get("updated_at"),
        "verified_tickets": verified_total,
        "total_tickets": len(state["tickets"]),
        "completed_subtickets": done_subs,
        "total_subtickets": total_subs,
        "status_counts": dict(sorted(overall_counts.items())),
        "enabling_tickets": {
            "total": len(state["added_enabling_tickets"]),
            "status_counts": dict(sorted(enabling_counts.items())),
        },
        "next_ready_tickets": queue,
        "milestones": milestones_out,
    }

    if args.json:
        print(json.dumps(report, indent=2))
    else:
        print(
            f"HKUX Progress: {verified_total}/{len(state['tickets'])} verified "
            f"({done_subs}/{total_subs} subtickets) | "
            f"baseline={state.get('baseline_commit') or 'unset'} | "
            f"updated={state.get('updated_at') or 'unset'}"
        )
        print("Status totals:", ", ".join(f"{k}={v}" for k, v in sorted(overall_counts.items())))
        print(f"{'MS':<4} {'Prio':<10} {'Verified':<9} {'Subtix':<9} {'Breakdown'}")
        for m in milestones_out:
            bd = ", ".join(f"{k}:{v}" for k, v in m["status_counts"].items())
            print(
                f"{m['id']:<4} {m['priority']:<10} {m['verified']:>2}/{m['total']:<6} "
                f"{m['subtickets_done']:>3}/{m['subtickets_total']:<5} {bd}"
            )
        if state["added_enabling_tickets"]:
            print(
                f"Enabling tickets ({len(state['added_enabling_tickets'])}): "
                + ", ".join(f"{k}={v}" for k, v in sorted(enabling_counts.items()))
            )
        print(f"Next ready ({len(queue)}): {', '.join(queue[:12])}{'...' if len(queue) > 12 else ''}")
    return 0


def cmd_show(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    state = load_json(Path(args.status_file))
    tid = args.ticket_id
    tickets = {t["id"]: t for t in plan["tickets"]}
    if tid in tickets:
        out = {"backlog": tickets[tid], "state": state["tickets"][tid]}
        print(json.dumps(out, indent=2, ensure_ascii=False))
        return 0
    for item in state["added_enabling_tickets"]:
        if item["id"] == tid:
            print(json.dumps({"enabling_ticket": item}, indent=2, ensure_ascii=False))
            return 0
    print(f"Error: unknown ticket id {tid!r}", file=sys.stderr)
    return 1


def cmd_set_meta(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    status_path = Path(args.status_file)
    state = load_json(status_path)

    if args.baseline_commit is not None:
        state["baseline_commit"] = args.baseline_commit
    if args.last_verified_build is not None:
        state["last_verified_build"] = args.last_verified_build
    if args.environment is not None:
        state["environment"] = args.environment
    state["updated_at"] = args.updated_at or utc_now_iso()

    queue = validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=False)
    state["next_ready_tickets"] = queue
    validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=True)

    meta = {k: state.get(k) for k in ("schema_version", "baseline_commit", "last_verified_build", "environment", "updated_at", "next_ready_tickets")}
    if args.dry_run:
        print(json.dumps({"dry_run": True, "metadata": meta}, indent=2))
        return 0
    atomic_write_json(status_path, state)
    print(json.dumps({"updated": True, "metadata": meta}, indent=2))
    return 0


def cmd_update(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    status_path = Path(args.status_file)
    state = load_json(status_path)
    tid = args.ticket_id
    tickets = {t["id"]: t for t in plan["tickets"]}

    is_enabling = False
    if tid in tickets:
        row = state["tickets"][tid]
    else:
        matches = [x for x in state["added_enabling_tickets"] if x["id"] == tid]
        if not matches:
            print(f"Error: unknown ticket id {tid!r}", file=sys.stderr)
            return 1
        row = matches[0]
        is_enabling = True

    if args.status:
        if args.status not in ALLOWED_STATUS_SET:
            print(f"Error: invalid status {args.status!r}. Allowed: {', '.join(ALLOWED_STATUSES)}", file=sys.stderr)
            return 1
        row["status"] = args.status

    if not is_enabling:
        valid_subs = {s["id"] for s in tickets[tid]["subtickets"]}
        if args.clear_subtickets:
            row["completed_subtickets"] = []
        if args.complete_all_subtickets:
            row["completed_subtickets"] = [s["id"] for s in tickets[tid]["subtickets"]]
        if args.complete_subticket:
            for sid in args.complete_subticket:
                if sid not in valid_subs:
                    print(f"Error: {sid!r} is not a subticket of {tid}. Valid: {sorted(valid_subs)}", file=sys.stderr)
                    return 1
            row["completed_subtickets"] = dedup_preserve(row["completed_subtickets"] + list(args.complete_subticket))
        if args.set_sources is not None:
            row["actual_source_paths"] = dedup_preserve(args.set_sources)
        if args.add_source:
            row["actual_source_paths"] = dedup_preserve(row["actual_source_paths"] + list(args.add_source))
        if args.set_screenshots is not None:
            row["screenshots"] = dedup_preserve(args.set_screenshots)
        if args.add_screenshot:
            row["screenshots"] = dedup_preserve(row["screenshots"] + list(args.add_screenshot))
        if args.clear_limitations:
            row["known_limitations"] = []
        if args.add_limitation:
            row["known_limitations"] = dedup_preserve(row["known_limitations"] + list(args.add_limitation))

    if args.set_tests is not None:
        row["tests"] = dedup_preserve(args.set_tests)
    if args.add_test:
        row["tests"] = dedup_preserve(row.get("tests", []) + list(args.add_test))
    if args.clear_blockers:
        row["blockers"] = []
    if args.add_blocker:
        row["blockers"] = dedup_preserve(row.get("blockers", []) + list(args.add_blocker))
    if args.commit is not None:
        row["commit"] = args.commit
    if args.next_action is not None:
        if args.next_action == "":
            row.pop("next_action", None)
        else:
            row["next_action"] = args.next_action
    if args.justification is not None:
        if args.justification == "":
            row.pop("justification", None)
        else:
            row["justification"] = args.justification
    if args.note is not None:
        row["notes"] = args.note

    state["updated_at"] = args.updated_at or utc_now_iso()
    queue = validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=False)
    state["next_ready_tickets"] = queue
    validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=True)

    result = {
        "dry_run": bool(args.dry_run),
        "ticket_id": tid,
        "row": row,
        "next_ready_tickets": queue,
    }
    if not args.dry_run:
        atomic_write_json(status_path, state)
    print(json.dumps(result, indent=2, ensure_ascii=False))
    return 0


def cmd_add_enabling(args: argparse.Namespace) -> int:
    plan = load_json(Path(args.backlog_file))
    status_path = Path(args.status_file)
    state = load_json(status_path)
    tickets = {t["id"]: t for t in plan["tickets"]}

    if args.parent not in tickets:
        print(f"Error: parent ticket {args.parent!r} does not exist in backlog", file=sys.stderr)
        return 1
    if args.id in tickets or any(x["id"] == args.id for x in state["added_enabling_tickets"]):
        print(f"Error: ticket id {args.id!r} already exists", file=sys.stderr)
        return 1
    if args.status not in ALLOWED_STATUS_SET:
        print(f"Error: invalid status {args.status!r}", file=sys.stderr)
        return 1

    entry: dict[str, Any] = {
        "id": args.id,
        "parent": args.parent,
        "title": args.title,
        "status": args.status,
        "actual_source_paths": dedup_preserve(args.source or []),
        "tests": dedup_preserve(args.test or []),
        "blockers": dedup_preserve(args.blocker or []),
        "next_action": args.next_action,
    }
    if args.note:
        entry["notes"] = args.note

    state["added_enabling_tickets"].append(entry)
    state["updated_at"] = args.updated_at or utc_now_iso()
    queue = validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=False)
    state["next_ready_tickets"] = queue
    validate_and_compute_ready(plan, state, root=ROOT, check_ready_field=True)

    result = {
        "dry_run": bool(args.dry_run),
        "added": entry,
        "next_ready_tickets": queue,
    }
    if not args.dry_run:
        atomic_write_json(status_path, state)
    print(json.dumps(result, indent=2, ensure_ascii=False))
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Deterministic HKUX-09-02 backlog/status management CLI (compatible with scripts/hkux-state.py)."
    )
    parser.add_argument("--backlog-file", default=str(BACKLOG_PATH), help="Path to Backlog JSON")
    parser.add_argument("--status-file", default=str(STATUS_PATH), help="Path to Status JSON")

    sub = parser.add_subparsers(dest="command", required=True)

    p_kit = sub.add_parser("verify-kit", help="Verify docs/hkos-ui/SHA256SUMS.txt against kit files")
    p_kit.add_argument("--json", action="store_true")
    p_kit.set_defaults(func=cmd_verify_kit)

    p_val = sub.add_parser("validate", help="Validate backlog/status JSON schema, DAG, and invariants")
    p_val.add_argument("--ignore-stale-ready", action="store_true")
    p_val.add_argument("--json", action="store_true")
    p_val.set_defaults(func=cmd_validate)

    p_ready = sub.add_parser("ready", help="List ready tickets by dependency DAG and priority")
    p_ready.add_argument("--milestone", help="Filter by milestone (e.g. M01)")
    p_ready.add_argument("--priority", choices=("P0", "CONTINUOUS", "P1", "P2"))
    p_ready.add_argument("--sort", choices=("priority", "topo"), default="priority")
    p_ready.add_argument("--limit", type=int, default=0)
    p_ready.add_argument("--json", action="store_true")
    p_ready.set_defaults(func=cmd_ready)

    p_sum = sub.add_parser("summary", help="Print concise milestone progress summary")
    p_sum.add_argument("--json", action="store_true")
    p_sum.set_defaults(func=cmd_summary)

    p_show = sub.add_parser("show", help="Show full backlog and status record for a ticket ID")
    p_show.add_argument("ticket_id")
    p_show.set_defaults(func=cmd_show)

    p_meta = sub.add_parser("set-meta", help="Update top-level status metadata")
    p_meta.add_argument("--baseline-commit")
    p_meta.add_argument("--last-verified-build")
    p_meta.add_argument("--environment")
    p_meta.add_argument("--updated-at")
    p_meta.add_argument("--dry-run", action="store_true")
    p_meta.set_defaults(func=cmd_set_meta)

    p_upd = sub.add_parser("update", help="Safely update a ticket or enabling ticket status and evidence")
    p_upd.add_argument("ticket_id")
    p_upd.add_argument("--status", choices=ALLOWED_STATUSES)
    p_upd.add_argument("--complete-subticket", action="append", help="Mark subticket ID complete (repeatable)")
    p_upd.add_argument("--complete-all-subtickets", action="store_true")
    p_upd.add_argument("--clear-subtickets", action="store_true")
    p_upd.add_argument("--add-source", action="append", help="Add repo-relative source file path (repeatable)")
    p_upd.add_argument("--set-sources", nargs="*", help="Replace actual_source_paths")
    p_upd.add_argument("--add-test", action="append", help="Add repo-relative test/evidence file path (repeatable)")
    p_upd.add_argument("--set-tests", nargs="*", help="Replace tests file paths")
    p_upd.add_argument("--add-screenshot", action="append", help="Add repo-relative screenshot path (repeatable)")
    p_upd.add_argument("--set-screenshots", nargs="*", help="Replace screenshots file paths")
    p_upd.add_argument("--add-blocker", action="append", help="Add blocker description (repeatable)")
    p_upd.add_argument("--clear-blockers", action="store_true")
    p_upd.add_argument("--add-limitation", action="append", help="Add known limitation (repeatable)")
    p_upd.add_argument("--clear-limitations", action="store_true")
    p_upd.add_argument("--commit")
    p_upd.add_argument("--next-action")
    p_upd.add_argument("--justification")
    p_upd.add_argument("--note")
    p_upd.add_argument("--updated-at")
    p_upd.add_argument("--dry-run", action="store_true")
    p_upd.set_defaults(func=cmd_update)

    p_en = sub.add_parser("add-enabling", help="Register a linked backend-enabling ticket (e.g. HKUX-04-12-B01)")
    p_en.add_argument("--id", required=True, help="Enabling ticket ID (e.g. HKUX-04-12-B01)")
    p_en.add_argument("--parent", required=True, help="Parent HKUX ticket ID")
    p_en.add_argument("--title", required=True, help="Concise enabling capability description")
    p_en.add_argument("--status", choices=ALLOWED_STATUSES, default="planned")
    p_en.add_argument("--next-action", required=True, help="Required next action while non-verified")
    p_en.add_argument("--source", action="append", help="Repo-relative source path (repeatable)")
    p_en.add_argument("--test", action="append", help="Repo-relative test/evidence path (repeatable)")
    p_en.add_argument("--blocker", action="append", help="Blocker description (repeatable)")
    p_en.add_argument("--note")
    p_en.add_argument("--updated-at")
    p_en.add_argument("--dry-run", action="store_true")
    p_en.set_defaults(func=cmd_add_enabling)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except (ValueError, FileNotFoundError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
