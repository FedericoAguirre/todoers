# Split Main Page into Todos and Categories

As a user of the Todoers application, I want the main page split into two dedicated pages — one hosting the Todos form and one hosting the Categories form — reachable through a navigation menu, so that each concern has a focused view, the interface stays uncluttered, and tasks and categories can be managed independently without interference between the two workflows.

Acceptance Criteria
- The application exposes a navigation menu, rendered on every page, with two entries: “Todos” and “Categories”.
- “Todos” is the default landing page: on first load the application displays the Todos page.
- The Todos page contains only the Todos form (description, priority, category dropdown, is_done checkbox) and no category management controls.
- The Categories page contains only the Categories form (create, list and delete categories backed by the Redis Set category:list) and no TODO editing controls.
- Navigating between pages does not lose state: switching to Categories and back to Todos preserves the displayed TODOs (autosave already persists edits on change).
- Both pages comply with the existing constraints: MVC pattern, single main stylesheet, WCAG-compliant responsive forms, reusable JavaScript modules.

Architectural Notes
- Routing: two server-side rendered routes (“/” serves the Todos page; “/categories” serves the Categories page), preserving the SSR + HTMX approach; no client-side router is introduced.
- The navigation menu is a shared layout partial rendered on both pages, with the active entry visually highlighted.
- The Todos page keeps the category dropdown for assignment; category creation and maintenance move entirely to the Categories page, retiring the inline add-category control described in the daily TODOs workflow.
- The category dropdown on the Todos page reads from category:list on render, so categories created on the Categories page are available immediately.
