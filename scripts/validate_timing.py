#!/usr/bin/env python3
"""Validate timing.csv against the logging rules in AGENTS.md section 9.

Structural rules apply to every row. The strict rules (no zero duration,
SpecMisses always filled) apply only to rows started on or after
STRICT_FROM; older rows are grandfathered and reported as warnings,
because their real times were never recorded and must not be invented.

Exit code 0 = valid (warnings allowed), 1 = errors found.
Standard library only, so CI needs no setup.
"""
import csv
import sys
from datetime import datetime

STRICT_FROM = datetime(2026, 12, 13)
HEADER = ["Feature", "Kind", "MinutesEstimation", "AIModel", "Start", "End",
          "HumanReviewStart", "HumanReviewEnd", "SpecMisses",
          "FixesStart", "FixesEnd", "Fixes", "Notes"]
KINDS = {"spec", "implementation", "fix", "deploy", "docs"}
MODELS = {"hy4-flash", "deepseek-v4.1-flash", "big-pickle",
          "claude-whatsapp", "qwen4-max", "minimax-m4"}
FMT = "%Y-%m-%d %H:%M:%S"


def parse_dt(value):
    return datetime.strptime(value.strip(), FMT)


def main(path="timing.csv"):
    errors, warnings = [], []
    with open(path, newline="", encoding="utf-8") as f:
        reader = csv.DictReader(f)
        if reader.fieldnames != HEADER:
            errors.append(f"header mismatch: {reader.fieldnames}")
            rows = []
        else:
            rows = list(reader)

    for i, r in enumerate(rows, start=2):  # line 1 is the header
        where = f"line {i} ({r['Feature'] or '?'})"
        if not r["Feature"].strip():
            errors.append(f"{where}: empty Feature")
        if r["Kind"] not in KINDS:
            errors.append(f"{where}: Kind '{r['Kind']}' not in {sorted(KINDS)}")
        if r["AIModel"] not in MODELS:
            errors.append(f"{where}: AIModel '{r['AIModel']}' not in {sorted(MODELS)} "
                          "(add new models to AGENTS.md section 9 and to this script)")
        try:
            if int(r["MinutesEstimation"]) <= 0:
                errors.append(f"{where}: MinutesEstimation must be positive")
        except ValueError:
            errors.append(f"{where}: MinutesEstimation '{r['MinutesEstimation']}' is not an integer")
        try:
            if int(r["Fixes"]) < 0:
                errors.append(f"{where}: Fixes must be >= 0")
        except ValueError:
            errors.append(f"{where}: Fixes '{r['Fixes']}' is not an integer")

        start = end = None
        try:
            start, end = parse_dt(r["Start"]), parse_dt(r["End"])
        except ValueError:
            errors.append(f"{where}: Start/End must be 'YYYY-MM-DD HH:MM:SS'")
        strict = start is not None and start >= STRICT_FROM
        report = errors if strict else warnings

        if start is not None and end is not None and end <= start:
            report.append(f"{where}: End must be after Start (no zero durations; "
                          "log Start when work begins, not from memory at the end)")
        if r["SpecMisses"].strip() == "":
            report.append(f"{where}: SpecMisses is empty (write 0 when there were none)")
        else:
            try:
                if int(r["SpecMisses"]) < 0:
                    errors.append(f"{where}: SpecMisses must be >= 0")
            except ValueError:
                errors.append(f"{where}: SpecMisses '{r['SpecMisses']}' is not an integer")

        for a, b in [("HumanReviewStart", "HumanReviewEnd"),
                     ("FixesStart", "FixesEnd")]:
            va, vb = r[a].strip(), r[b].strip()
            if bool(va) != bool(vb):
                errors.append(f"{where}: {a} and {b} must be filled together or both empty")
            elif va:
                try:
                    if parse_dt(vb) <= parse_dt(va):
                        errors.append(f"{where}: {b} must be after {a}")
                except ValueError:
                    errors.append(f"{where}: {a}/{b} must be 'YYYY-MM-DD HH:MM:SS'")

    for w in warnings:
        print(f"warning: {w}")
    for e in errors:
        print(f"error: {e}")
    print(f"timing.csv: {len(rows)} rows, {len(errors)} errors, {len(warnings)} warnings")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1] if len(sys.argv) > 1 else "timing.csv"))
