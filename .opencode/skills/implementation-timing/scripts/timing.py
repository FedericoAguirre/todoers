#!/usr/bin/env python3
"""Record implementation timing for AI-assisted development in timing.csv.

Timestamps come from the machine clock on purpose: an LLM cannot know the
current time reliably, so every timestamp is stamped by this script.

Subcommands:
  start      <feature> --estimate N --model "Name"   new row, Start=now, Fixes=0
  end        <feature>                               End=now
  fix-start  <feature>                               Fixes+=1, FixesStart=now (first fix only)
  fix-end    <feature>                               FixesEnd=now (last one wins)
  qa         <feature> [--spec-misses N] [--notes T] [--append-notes]
  show       <feature>

CSV location: --csv, else $AI_TIMING_CSV, else ai/timing.csv or ./timing.csv
if one exists, else ai/timing.csv (created on first `start`).
"""
import argparse
import csv
import io
import os
import sys
import tempfile
from datetime import datetime
from pathlib import Path

TS_FORMAT = "%Y-%m-%d %H:%M:%S"
NEW_FILE_HEADER = [
    "Feature", "MinutesEstimation", "AIModel", "Start", "End", "SpecMisses",
    "FixesStart", "FixesEnd", "Fixes", "Notes",
]
SPEC_EXTENSIONS = {".md", ".txt", ".yaml", ".yml", ".json", ".feature"}


def die(msg):
    print(f"timing: error: {msg}", file=sys.stderr)
    sys.exit(1)


def normalize_feature(value):
    """'ai/features/todo/003_clone_todos.md' -> '003_clone_todos'."""
    name = Path(value.strip()).name
    suffix = Path(name).suffix.lower()
    return name[: -len(suffix)] if suffix in SPEC_EXTENSIONS else name


def now_or(at):
    if at:
        try:
            datetime.strptime(at, TS_FORMAT)
        except ValueError:
            die(f"--at must look like '{TS_FORMAT}' (e.g. 2026-11-30 20:43:00)")
        return at
    return datetime.now().strftime(TS_FORMAT)


def find_csv(explicit):
    if explicit:
        return Path(explicit)
    env = os.environ.get("AI_TIMING_CSV")
    if env:
        return Path(env)
    for candidate in ("ai/timing.csv", "timing.csv"):
        if Path(candidate).exists():
            return Path(candidate)
    return Path("ai/timing.csv")


class Sheet:
    def __init__(self, path):
        self.path = path
        self.bom = False
        self.eol = "\r\n"
        if path.exists():
            raw = path.read_bytes()
            self.bom = raw.startswith(b"\xef\xbb\xbf")
            self.eol = "\r\n" if b"\r\n" in raw else "\n"
            text = raw.decode("utf-8-sig")
            rows = [r for r in csv.reader(io.StringIO(text, newline="")) if r]
            if not rows:
                die(f"{path} is empty; delete it or add a header row")
            self.header, self.rows = rows[0], rows[1:]
        else:
            self.header, self.rows = list(NEW_FILE_HEADER), []
        self.header_stripped = [h.strip() for h in self.header]

    def cols(self, name):
        found = [i for i, h in enumerate(self.header_stripped) if h == name]
        if not found:
            die(f"column '{name}' not found in {self.path} header: {self.header}")
        return found

    def col(self, name):
        return self.cols(name)[0]

    def pad(self, row):
        row.extend([""] * (len(self.header) - len(row)))

    def find(self, feature):
        fi = self.col("Feature")
        for row in reversed(self.rows):  # latest attempt wins
            if len(row) > fi and row[fi].strip() == feature:
                self.pad(row)
                return row
        return None

    def require(self, feature):
        row = self.find(feature)
        if row is None:
            die(f"no row for feature '{feature}'. Run `start` first (or check the name).")
        return row

    def set(self, row, name, value, all_cols=False):
        for i in (self.cols(name) if all_cols else [self.col(name)]):
            row[i] = str(value)

    def get(self, row, name):
        return row[self.col(name)].strip()

    def save(self):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        buf = io.StringIO(newline="")
        writer = csv.writer(buf, lineterminator=self.eol)
        writer.writerow(self.header)
        writer.writerows(self.rows)
        data = buf.getvalue().encode("utf-8")
        if self.bom:
            data = b"\xef\xbb\xbf" + data
        fd, tmp = tempfile.mkstemp(dir=self.path.parent, suffix=".tmp")
        with os.fdopen(fd, "wb") as fh:  # atomic replace: never leave a half-written CSV
            fh.write(data)
        os.replace(tmp, self.path)


def cmd_start(a, sheet):
    feature = normalize_feature(a.feature)
    model = a.model or os.environ.get("AI_TIMING_MODEL")
    if not model:
        die("--model is required (or set AI_TIMING_MODEL). Use the exact model name, do not guess.")
    existing = sheet.find(feature)
    if existing and not a.restart:
        die(f"'{feature}' already has a row. Use `fix-start` for fixes, or --restart to re-issue the whole feature.")
    row = [""] * len(sheet.header)
    sheet.set(row, "Feature", feature)
    sheet.set(row, "MinutesEstimation", a.estimate)
    sheet.set(row, "AIModel", model)
    sheet.set(row, "Start", now_or(a.at))
    sheet.set(row, "Fixes", 0)
    if existing and a.restart:
        sheet.rows.remove(existing)
    sheet.rows.append(row)
    sheet.save()
    print(f"timing: started {feature} at {sheet.get(row, 'Start')} (est {a.estimate} min, model {model})")


def cmd_end(a, sheet):
    feature = normalize_feature(a.feature)
    row = sheet.require(feature)
    if not sheet.get(row, "Start"):
        die(f"'{feature}' has no Start; cannot record End.")
    if sheet.get(row, "End"):
        print(f"timing: warning: '{feature}' already had End={sheet.get(row, 'End')}; overwriting", file=sys.stderr)
    sheet.set(row, "End", now_or(a.at))
    sheet.save()
    print(f"timing: ended {feature} at {sheet.get(row, 'End')}")


def cmd_fix_start(a, sheet):
    feature = normalize_feature(a.feature)
    row = sheet.require(feature)
    if not sheet.get(row, "End"):
        print(f"timing: warning: '{feature}' has no End yet; recording the fix anyway", file=sys.stderr)
    count = int(sheet.get(row, "Fixes") or 0) + 1
    sheet.set(row, "Fixes", count)
    if not sheet.get(row, "FixesStart"):
        sheet.set(row, "FixesStart", now_or(a.at))
    sheet.save()
    print(f"timing: fix #{count} issued for {feature} (FixesStart={sheet.get(row, 'FixesStart')})")


def cmd_fix_end(a, sheet):
    feature = normalize_feature(a.feature)
    row = sheet.require(feature)
    if not sheet.get(row, "FixesStart"):
        die(f"'{feature}' has no FixesStart; run `fix-start` before `fix-end`.")
    sheet.set(row, "FixesEnd", now_or(a.at))
    sheet.save()
    print(f"timing: fixes for {feature} finished at {sheet.get(row, 'FixesEnd')}")


def cmd_qa(a, sheet):
    feature = normalize_feature(a.feature)
    row = sheet.require(feature)
    if a.spec_misses is None and a.notes is None:
        die("qa needs --spec-misses and/or --notes")
    if a.spec_misses is not None:
        if a.spec_misses < 0:
            die("--spec-misses must be >= 0")
        dupes = sheet.cols("SpecMisses")
        # Some sheets carry SpecMisses twice; keep every copy in sync.
        sheet.set(row, "SpecMisses", a.spec_misses, all_cols=True)
        if len(dupes) > 1:
            print(f"timing: note: header has {len(dupes)} 'SpecMisses' columns; all were set. Consider removing the duplicate.", file=sys.stderr)
    if a.notes is not None:
        prev = sheet.get(row, "Notes")
        sheet.set(row, "Notes", f"{prev} {a.notes}".strip() if a.append_notes and prev else a.notes)
    sheet.save()
    print(f"timing: QA recorded for {feature}")


def cmd_show(a, sheet):
    feature = normalize_feature(a.feature)
    row = sheet.require(feature)
    for i, h in enumerate(sheet.header):
        print(f"{h}: {row[i]}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--csv", help="path to timing.csv")
    sub = p.add_subparsers(dest="cmd", required=True)

    def add(name, fn, **kw):
        s = sub.add_parser(name, help=kw.pop("help", None))
        s.add_argument("feature", help="spec filename in ai/features/todo (extension optional)")
        s.add_argument("--at", help=f"override timestamp, format '{TS_FORMAT}' (for backfilling only)")
        s.set_defaults(fn=fn)
        return s

    s = add("start", cmd_start, help="issue a feature to the AI agent")
    s.add_argument("--estimate", type=int, required=True, help="minutes estimated in the spec")
    s.add_argument("--model", help="exact AI model name implementing the feature")
    s.add_argument("--restart", action="store_true", help="replace an existing row for this feature")
    add("end", cmd_end, help="agent finished the implementation")
    add("fix-start", cmd_fix_start, help="a fix was issued")
    add("fix-end", cmd_fix_end, help="the latest fix was implemented")
    s = add("qa", cmd_qa, help="QA results (human or QA agent)")
    s.add_argument("--spec-misses", type=int)
    s.add_argument("--notes")
    s.add_argument("--append-notes", action="store_true", help="append to existing notes instead of replacing")
    add("show", cmd_show, help="print the row")

    a = p.parse_args()
    sheet = Sheet(find_csv(a.csv))
    a.fn(a, sheet)


if __name__ == "__main__":
    main()
