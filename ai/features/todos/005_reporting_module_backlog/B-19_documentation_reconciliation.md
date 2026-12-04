# B-19 — Documentation reconciliation

| Field | Value |
| :-- | :-- |
| Estimate | 15 min |
| Wave | 2–3 |
| Depends on | B-11, B-12, B-17, B-18 |
| Blocks | B-20 |
| Lane | D5 |
| Owner | Mid developer |
| Primary files | `README.md`, `AGENTS.md` |
| Requirements | NFR-008; §15 DoD |
| Architect reference | §7.9 (build note), §7.8 |

## Context

`README.md` and `AGENTS.md` were already updated during the specification phase with the routes, scan rule, chart rule, and Reports behavior. This task verifies the shipped code matches those documents, fixes any drift, and makes the manual steps executable verbatim.

## Scope — follow the architect's design exactly

1. Diff the documentation against the implementation:
   - routes `/reports` and `/reports/trend.svg`;
   - nav entry and active state;
   - whole-history `SCAN` + pipelined `HGETALL`, no index/cache;
   - no-completion-timestamp wording;
   - SVG export rule (image only, no data export);
   - the CSS build warning.
2. Update the README manual check so every step matches the shipped UI text (button labels, option labels, download link text). Keep the `curl` examples working; fix query strings if the handler normalizes differently.
3. Confirm `AGENTS.md` rules are still true; do not weaken a rule to match an implementation shortcut. If the code deviates, fix the code in its owning task.
4. Add the backlog folder reference to the feature record if a pointer is missing.

## Acceptance criteria

- [ ] Every route and header documented in the README exists exactly as written.
- [ ] The manual steps can be followed without guessing a label.
- [ ] `AGENTS.md` contains the scan, chart, and no-completion-timestamp rules.
- [ ] No document claims CSV/PDF export.
- [ ] The CSS build warning is still accurate.

## Tests to add

None (documentation). Verify the README `curl` commands against a running instance during B-20.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green (docs-only change must not break the build).
- [ ] README and AGENTS.md are part of the same change as the code they describe.

## Out of scope

- New features or behavior changes.
- Rewriting the specification.
