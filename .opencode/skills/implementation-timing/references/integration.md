# Wiring the skill into a project

Skills can be skipped when a prompt looks simple. To make timing capture reliable, add this to the project's `AGENTS.md` or `CLAUDE.md`:

```markdown
## Implementation timing
When implementing, fixing, or reviewing any spec from `ai/features/todo/`, use the
`implementation-timing` skill:
- Implementing: run `timing.py start` before anything else and `timing.py end` as the final action.
- Fix requests on an existing feature: `timing.py fix-start` first, `timing.py fix-end` last.
- Never fill SpecMisses/Notes while implementing; only QA does that via `timing.py qa`.
- Never type timestamps by hand.
```

Optional environment variables (set in the agent's shell or `.env`):

- `AI_TIMING_CSV`: path to the CSV if it is not at `ai/timing.csv` or `./timing.csv`
- `AI_TIMING_MODEL`: default `AIModel` when the agent cannot name itself reliably

Suggested prompt shapes for each phase:

- Implement: "Implement ai/features/todo/004_export.md"
- Fix: "Fix: the export drops empty rows (feature 004_export)"
- QA agent: "Review 004_export against its spec; record spec misses and notes with the timing skill"
