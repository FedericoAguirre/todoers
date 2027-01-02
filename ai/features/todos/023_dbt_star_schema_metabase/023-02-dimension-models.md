# 023-02: Dimension Models per ERD + Tests

**Feature:** 023 · **Estimate:** 210 minutes · **Depends on:** 023-01

## Goal

All seven dimensions from the ERD as dbt models, with UNDEFINED id 0 members, deterministic keys, and dbt tests.

## Binding decisions (from feature index)

- ERD is the contract, including `dim_date` attributes and 2024–2030 generation range.
- Category/operation/source surrogate keys deterministic across rebuilds (hash of uppercase natural key preferred; document choice). Version/priority/todo/date natural keys. `dim_todo` Type 1.

## Work

1. `dim_date`: generated calendar (`generate_series`), `id_date` `YYYYMMDD` int, all ERD attributes (ISO day-of-week 1=Mon, names uppercase, `is_weekend`, ISO week, `year_month`, quarter/`year_quarter`, semester, leap year, day of year), UNDEFINED row id 0 with ERD-specified values.
2. `dim_category`, `dim_operation`, `dim_source`: distinct uppercase values from staging + UNDEFINED 0; `UNCATEGORIZED` present as a real member when empty categories exist.
3. `dim_version` (`VERSION N`), `dim_priority` (`PRIORITY N`, 1–6 seeded even if unseen), `dim_todo` (latest text per `todo_id` by max `ts_ms`, uppercase) — each + UNDEFINED 0.
4. Schema YAML: descriptions (including measure-rule notes where relevant), `unique`/`not_null` on PKs, `accepted_values` for priority/is_weekend domains.

## Acceptance criteria

- `dbt build` green; every dimension has exactly one UNDEFINED row with id 0.
- `dim_date` spot checks: 2027-01-05 → id 20270105, Tuesday, Q1, not weekend; a known Saturday has `is_weekend=1`; leap day 2028-02-29 exists with correct day-of-year.
- Rebuild on unchanged raw data: dimension contents byte-identical (stable surrogate keys).
- `dim_todo` shows latest text for a todo edited more than once in raw data.
