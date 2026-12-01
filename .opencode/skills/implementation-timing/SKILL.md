---
name: implementation-timing
description: Automatically records implementation timing metrics (Start, End, fix rounds, spec misses, QA notes) in timing.csv during AI-assisted development. Use this skill whenever an AI agent is asked to implement, build, or continue a feature spec from ai/features/todo, whenever a fix, correction, or follow-up is issued on an already implemented feature, and whenever a QA developer or QA agent reports spec misses or notes on a feature. Trigger even if the user never mentions timing or timing.csv, since the point is that the log fills itself while work happens.
---

# Implementation timing

Keeps `timing.csv` filled in automatically while features from `ai/features/todo/` are implemented, fixed, and reviewed. The CSV is later used to compare AI models and estimates, so the timestamps must be real and the rows complete.

## Why a script does the writing

An LLM has no reliable clock and tends to invent plausible timestamps. All writes therefore go through `scripts/timing.py`, which stamps the machine's local time and edits the CSV safely (keeps header, line endings, quoting). Never edit `timing.csv` by hand or type a timestamp yourself, except with the script's `--at` flag when backfilling something the user explicitly asked you to backfill.

Run it as `python <skill-dir>/scripts/timing.py <command> ...`. The CSV is found at `--csv`, `$AI_TIMING_CSV`, `ai/timing.csv`, or `./timing.csv` (in that order).

## Column mapping

| Column | Filled by | When |
|---|---|---|
| `Feature` | `start` | Filename of the spec in `ai/features/todo`, without extension (`003_clone_todos.md` becomes `003_clone_todos`) |
| `MinutesEstimation` | `start` | Estimate stated in the spec |
| `AIModel` | `start` | The model implementing the feature |
| `Start` | `start` | The moment the implementation is issued to the agent |
| `End` | `end` | The moment the agent finishes the implementation |
| `FixesStart` | `fix-start` | First fix issued on this feature (set once, never moved) |
| `Fixes` | `fix-start` | Incremented on every fix issued (0 at start) |
| `FixesEnd` | `fix-end` | After the most recent fix was implemented (overwritten by each later fix) |
| `SpecMisses`, `Notes` | `qa` | Human QA or QA agent only |

## Workflow

### 1. Implementation: `start` first, `end` last

As the very first action, before reading the spec in depth or touching code, record the start. `Start` means "issued to the agent", so work done before this call would be missing from the measurement.

1. Identify the spec file (the one in `ai/features/todo` the user pointed at).
2. Get `MinutesEstimation` from the spec (look for headings or fields like "Estimation", "Estimate", "Estimated time", "Minutes"). Convert hours to minutes. If the spec has no estimate, ask the user. Do not invent one, since a made-up estimate poisons the dataset.
3. Use your exact model name for `AIModel`. If you are not certain what it is, ask the user, or use `$AI_TIMING_MODEL` if set.
4. Run:
   ```
   python scripts/timing.py start 003_clone_todos --estimate 150 --model "<model name>"
   ```
5. Implement the feature.
6. As the very last action once the work is complete (code written, your own checks run), and before your final summary:
   ```
   python scripts/timing.py end 003_clone_todos
   ```

If the feature already has a row and you are re-implementing it from scratch, `start` refuses; pass `--restart` only if the user confirms the old attempt should be replaced. If instead the user is asking for corrections to existing work, that is a fix (next section), not a restart.

### 2. Fixes: `fix-start` / `fix-end` around every fix round

Whenever the user (or QA) sends corrections for a feature that already has a row, treat each message as one fix round:

```
python scripts/timing.py fix-start 003_clone_todos    # first action
# ...apply the fix...
python scripts/timing.py fix-end 003_clone_todos      # last action
```

`fix-start` bumps `Fixes` and only sets `FixesStart` the first time, so the column keeps pointing at the first fix. `fix-end` always overwrites, so `FixesEnd` ends up as the last fix completed. Do both calls on every round, otherwise the span between them is wrong.

### 3. QA: `qa`

The agent that implemented the feature must not fill `SpecMisses` or `Notes`, because those are an independent judgment. When a human QA developer or a QA agent reports results, record them verbatim:

```
python scripts/timing.py qa 003_clone_todos --spec-misses 1 --notes "Cloning worked after cleaning previous todos"
```

Use `--append-notes` to add to existing notes. A blank `SpecMisses` means "not reviewed yet" and is intentional; do not write 0 as a default.

QA agents only run the `qa` command and never touch the time columns.

## Things to watch for

- **Duplicate `SpecMisses` header.** Some sheets have the column twice. The script sets every copy to the same value and prints a note; mention it to the user once and suggest removing the duplicate. Don't restructure their CSV unasked.
- **Missing row.** If `end`/`fix-start`/`qa` complain there is no row (e.g. work started before this skill existed), tell the user and offer to backfill with `start --at "YYYY-MM-DD HH:MM:SS"` using a time they give you. Do not guess it.
- **Timezone.** Timestamps are machine local time, same as the existing rows.
- **Check the result.** The script prints what it wrote. `timing.py show <feature>` prints the full row if you need to confirm.

See `references/integration.md` if the user wants this wired into `AGENTS.md`/`CLAUDE.md` so it triggers on every feature without prompting.
