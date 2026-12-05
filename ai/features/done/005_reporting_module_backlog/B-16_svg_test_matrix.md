# B-16 — SVG renderer test matrix

| Field | Value |
| :-- | :-- |
| Estimate | 20 min |
| Wave | 2 |
| Depends on | B-15 |
| Blocks | B-20 |
| Lane | D3 |
| Owner | Mid developer |
| Primary files | `src/views/report_chart_view.rs` (`#[cfg(test)] mod tests`) |
| Requirements | SC-012, NFR-009; D-31, D-35 |
| Architect reference | §7.7, §7.11, §7.12 |

## Context

B-15 ships the renderer with smoke tests. This task hardens it against the geometry and content cases that are easy to get wrong and that the export depends on.

## Scope — follow the architect's design exactly

Add deterministic tests over `Report` fixtures (reuse the service fixture builder or construct `Report` values directly):

1. **Geometry**
   - 7 buckets: 7 `<rect>` bars, all within `x >= 56` and `x + width <= 704`, baseline `y = 210`.
   - 31 buckets: no zero/negative width; every bar visible.
   - 1 bucket and 12 buckets: no division by zero, no overflow.
   - 0% and 100% rates: bar height 0 and 150 respectively.
2. **Content**
   - `<title>` and `<desc>` non-empty and containing the rate/counts.
   - Download caption present; inline caption absent.
   - Empty period renders the "No TODOs recorded" text and is still valid SVG.
   - Zero-planned bucket has a stub with the accessible title.
   - Future bucket has the planned-ahead marker.
3. **Safety**
   - No `<script`, `onload`, `<foreignObject`, `http://` or `https://` reference other than the SVG namespace.
   - No TODO description or category text appears, even when the fixture contains one.
   - Dynamic labels are escaped.
   - `render(report, Mode::Inline)` has `aria-describedby="trend-data"`; `render(report, Mode::Download)` does not.
4. **Consistency**
   - `ACCENT`, `MUTED`, and `GRID` match the token values documented in the module and in `static/styles.css` (assert the hex strings).
   - Inline and download outputs have identical bar counts and heights.
   - An empty elapsed fixture has `Report.rate = Some(0)` and the download caption reads `0% (0/0 planned)`; a future-only fixture has `Report.rate = None` and the caption reads `no rate yet`.

## Acceptance criteria

- [ ] The matrix above is covered by names that state the rule.
- [ ] Tests are pure string/geometry assertions; no DOM or browser required.
- [ ] A deliberately broken fixture (rate > 100) is handled defensively or rejected by the fixture, never by a panic in production.

## Tests to add

Exactly the groups above; group them under `// geometry`, `// content`, `// safety`, `// consistency` comments.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] No snapshot files or external golden images.

## Out of scope

- Changing the renderer's design (raise a spec change instead).
- Download headers (B-12) and page link (B-17).
