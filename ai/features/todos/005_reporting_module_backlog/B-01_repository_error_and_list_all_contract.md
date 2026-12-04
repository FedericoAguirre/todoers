# B-01 — Repository error type and `list_all` contract

| Field | Value |
| :-- | :-- |
| Estimate | 30 min |
| Wave | 1 |
| Depends on | — |
| Blocks | B-02, B-11, B-13 |
| Lane | D1 |
| Owner | Mid developer |
| Primary files | `src/data/error.rs` (new), `src/data/traits.rs`, `src/data/mod.rs`, `src/data/memory_repository.rs` |
| Requirements | FR-039, FR-044, FR-045, NFR-005; D-27, D-28 |
| Architect reference | §7.2, §7.3 (memory repository), §7.4 |

## Context

The report needs one whole-history read and a real failure signal. The architect fixed the contract in §7.3 and §7.4: `list_all()` returns `Result<Vec<Todo>, RepositoryError>`, and the memory repository must implement it without filtering so tests exercise the same service path as production.

## Scope — follow the architect's design exactly

1. Create `src/data/error.rs`:

   ```rust
   #[derive(Debug)]
   pub enum RepositoryError {
       Backend(String),
   }
   ```

   Implement `std::fmt::Display` (short operator-facing text, no Redis URL, no credentials) and `std::error::Error`. Do not add `thiserror` or `anyhow`.
2. Add to `TodoRepository` in `src/data/traits.rs`:

   ```rust
   async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError>;
   ```

   Add a doc comment stating: whole-history read, one `SCAN` pass in Redis, no filtering, error is surfaced not swallowed.
3. Register `pub mod error;` in `src/data/mod.rs` and re-export `RepositoryError` only if needed by the trait import.
4. Implement `list_all` for `MemoryTodoRepository`: return **all** rows from the map, sorted by `(date, priority)`. Do not filter by window.
5. Keep every existing trait method and signature unchanged.

## Acceptance criteria

- [ ] `TodoRepository` has exactly one new method, `list_all`, with the signature above.
- [ ] `RepositoryError` implements `Display` and `std::error::Error` with no new crate.
- [ ] `MemoryTodoRepository::list_all` returns empty `Ok(vec![])` for an empty store and all rows sorted for a populated one.
- [ ] No controller, service, or view imports Redis types.
- [ ] Existing tests still pass unchanged except for the new required method on test doubles.

## Tests to add

- `memory_repository`: empty store → `Ok(vec![])`.
- `memory_repository`: three rows on two dates → sorted by date then priority, nothing dropped.
- `error`: `Display` output is stable and contains no connection string.

## Definition of done

- [ ] `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` green.
- [ ] No new crate.
- [ ] Task PR references this file and lists the covered requirement IDs.

## Out of scope

- The Redis implementation (B-02).
- Any report computation (B-04 onward).
- Changing `AppState` or adding a second repository trait.
