# B-15 — Trend SVG renderer

| Field | Value |
| :-- | :-- |
| Estimate | 55 min |
| Wave | 1–2 |
| Depends on | B-03, B-04 |
| Blocks | B-12, B-16, B-17 |
| Lane | D3 |
| Owner | Mid developer |
| Primary files | `src/views/report_chart_view.rs` (new), `src/views/mod.rs` |
| Requirements | FR-019, FR-033, FR-034, FR-047, NFR-009; D-31, D-35 |
| Architect reference | §7.7, §7.8 |

## Context

One renderer produces the inline chart and the downloadable file. §7.7 fixes the API: `report_chart_view::render(&Report, Mode) -> String`. `Mode` differs only in the root `width`/`height` attributes and the presence of the summary caption; geometry, ordering, colors, and text are identical by construction. It must be self-contained, script-free, and never draw TODO descriptions.

## Scope — follow the architect's design exactly

1. Public API, exactly as §7.7:

   ```rust
   pub enum Mode { Inline, Download }

   pub fn render(report: &Report, mode: Mode) -> String;
   ```

   `Inline` returns the chart embedded in the page; `Download` returns the standalone file. Do not add a second renderer.
2. Root:

   ```html
   <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 260"
        role="img" aria-labelledby="trend-title trend-desc">
     <title id="trend-title">Completion trend, …</title>
     <desc id="trend-desc">…</desc>
   ```

   Inline: `width="100%"`, `preserveAspectRatio="xMidYMid meet"`, plus `aria-describedby="trend-data"` pointing at the B-17 `<details>` table id. Download: `width="720" height="260"` and no `aria-describedby`.
3. Geometry: left gutter 56 px, plot width to x=704, baseline y=210, plot height 150, gridlines at 0/50/100 %, bar height `rate/100 × 150`, bar width from the bucket count with a minimum 4 px gap, x labels at y=226. Bucket count is 7–31 (day), ≤13 (quarter weeks), or 12 (year).
4. Labels:
   - week (7 day buckets) → `"1 Dec"`, show all;
   - month (28–31 day buckets) → `"1 Dec"`, label every fifth day plus the first and last to avoid overlap;
   - quarter weeks → `"30 Nov"`, show all;
   - month buckets (year) → `"Jan"` … `"Dec"`, show all.
   - All generated labels pass through `views::html::escape`.
5. Buckets:
   - `rate: Some(r)` → accent bar;
   - `rate: None` → a 2 px muted stub at the baseline with `<title>No TODOs recorded</title>`;
   - `is_future == true` → muted/dashed marker plus `<title>Planned ahead: N</title>`, never implied as failure.
   - No bar is interactive; no pointer-only affordance.
6. **Download caption** (download mode only): top-left text `"{Period} · {start}–{end} · {rate}% ({completed}/{planned} planned)"` for `Some(rate)`. A future-only `None` caption reads `"{Period} · {start}–{end} · no rate yet"`; an empty elapsed period is `Some(0)` and shows `0% (0/0 planned)`. No category or TODO text.
7. `role="img"` + short `<desc>`: "N buckets. Overall completion rate R percent (C of P planned)." The page also has a full data table (B-17).
8. Standalone colors: `const ACCENT: &str = "#1d4ed8"; const MUTED: &str = "#475569"; const GRID: &str = "#cbd5e1";` in this module, matching `--color-accent`, `--color-muted`, `--color-border` in `static/styles.css`. Use presentation attributes (`fill`, `stroke`, `font-size`), never `style=`, so the download can run under `default-src 'none'`.
9. Empty period: draw the axes and the text "No TODOs recorded in this period"; still a valid SVG.
10. Register `pub mod report_chart_view;` in `src/views/mod.rs`.

## Acceptance criteria

- [ ] The only public renderer is `render(&Report, Mode)`; no `render_inline`/`render_download`/`render_with` variants.
- [ ] One bar per bucket, correct height and spacing, inside the viewBox.
- [ ] `<title>` and `<desc>` are present and non-empty.
- [ ] Download mode includes the summary caption; inline mode does not.
- [ ] Inline mode carries `aria-describedby="trend-data"`; download mode does not.
- [ ] No `<script>`, no external reference, no TODO description or category text.
- [ ] Zero-planned and future buckets are visibly and textually distinct without color alone.
- [ ] The SVG is valid standalone XML and renders when opened directly in a browser.

## Tests to add

- Bar count equals bucket count for week, quarter, year.
- `<title>`/`<desc>` content includes the rate and counts.
- Download contains the caption; inline does not.
- Inline has `aria-describedby="trend-data"`; download does not.
- Zero-planned bucket renders a stub with its title.
- Future bucket renders the planned-ahead marker.
- Empty elapsed period caption is `0% (0/0 planned)`; a future-only period caption is `no rate yet`.
- Escaping: a date label containing `&` is escaped (synthetic fixture).
- No `<script` substring.
- Accent constant appears in the output.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate; no client-side chart code.
- [ ] Visual check at 360 px and at 720 px.

## Out of scope

- The endpoint and headers (B-12).
- The `<details>` data table and download link (B-17).
- The page's CSS (B-18).
