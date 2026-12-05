# B-18 — Reports navigation entry and stylesheet

| Field | Value |
| :-- | :-- |
| Estimate | 30 min |
| Wave | 1–2 |
| Depends on | B-13 (markup/class names), B-03 |
| Blocks | B-19, B-20 |
| Lane | D6 |
| Owner | Mid developer |
| Primary files | `src/views/nav_view.rs`, `static/styles.css`, `tailwind.css` (token mirror only) |
| Requirements | FR-002, FR-032, FR-035, NFR-003, NFR-004 |
| Architect reference | §7.9, §3.4 |

## Context

The nav gets a third entry and the report gets its styles from the single stylesheet. The stylesheet must not be regenerated: `tailwind.css` currently holds only tokens and directives, while `static/styles.css` holds the served rules (documented in §7.9 and the README).

## Scope — follow the architect's design exactly

1. **Navigation**
   - Add `Reports` to `Active`.
   - Render a third `<li><a href="/reports" …>Reports</a></li>`; active state uses `class="nav-link is-active" aria-current="page"` like the others.
   - Keep Todos first and the existing out-of-band variant working.
   - Update the existing nav tests: they currently assert two entries; extend them to three and assert the Reports active state.
2. **Stylesheet** (`static/styles.css`, `.report-*` block)
   - Page layout: form row, notices, summary card (rate as the focal figure, including the streak entry), comparison cards, tables, chart wrapper, download row.
   - Reuse `--color-bg`, `--color-surface`, `--color-text`, `--color-muted`, `--color-border`, `--color-accent`, `--radius`, `--space`. Add a token only if contrast requires it, mirrored in `tailwind.css`.
   - At `max-width: 640px`: stack the form, make tables readable without horizontal scroll (row cards with `data-label`), keep the chart at 100 % width.
   - At 360 px: no horizontal scrolling anywhere; tap targets ≥ 44 px; the download link stays in normal flow.
   - Focus: rely on the global `:focus-visible`; no custom outline that removes it.
   - No animation, no color-only state, no inline styles.
3. Do **not** run `npx tailwindcss`; do not restructure the stylesheet.
4. No new JS module; HTMX attributes are already in B-13.

## Acceptance criteria

- [ ] Every page shows `Todos`, `Categories`, `Reports`; the current entry has `aria-current="page"`.
- [ ] `/reports` marks Reports active and still links back to the selected Todos day.
- [ ] All report styles live in `static/styles.css`; no `<style>` block or `style=` attribute.
- [ ] Tables are readable at 360 px with no horizontal scroll.
- [ ] Contrast meets WCAG AA for text and the accent bar.
- [ ] `tailwind.css` is unchanged except for an optional new token, mirrored in the stylesheet.

## Tests to add

- Nav unit test: three entries, active Reports state, Todos link preserved.
- Static check in the view tests: no `style=` and no `<style` in rendered report HTML.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] Manual keyboard pass and 360 px check recorded in the PR.
- [ ] No new crate; no CSS build step.

## Out of scope

- Markup changes (B-13, B-14, B-17).
- Any redesign of the existing Todos/Categories pages.
