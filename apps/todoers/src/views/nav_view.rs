use super::html::escape;

/// Which entry of the main navigation is the current page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Active {
    Todos,
    Categories,
    Reports,
    Import,
    Export,
}

/// Shared layout partial: the main navigation menu rendered on every page.
///
/// `todos_href` points back to the currently displayed day so navigating away
/// to Categories and back does not lose the selected day.
pub fn render(active: Active, todos_href: &str) -> String {
    render_with(active, todos_href, false)
}

/// Render the navigation as an out-of-band swap so the Todos link follows a
/// newly cloned target date without a full page reload.
pub fn render_oob(active: Active, todos_href: &str) -> String {
    render_with(active, todos_href, true)
}

fn render_with(active: Active, todos_href: &str, oob: bool) -> String {
    let oob_attribute = if oob {
        " hx-swap-oob=\"outerHTML\""
    } else {
        ""
    };
    let todos_state = if active == Active::Todos {
        " class=\"nav-link is-active\" aria-current=\"page\""
    } else {
        " class=\"nav-link\""
    };
    let categories_state = if active == Active::Categories {
        " class=\"nav-link is-active\" aria-current=\"page\""
    } else {
        " class=\"nav-link\""
    };
    let reports_state = if active == Active::Reports {
        " class=\"nav-link is-active\" aria-current=\"page\""
    } else {
        " class=\"nav-link\""
    };
    let import_state = if active == Active::Import {
        " class=\"nav-link is-active\" aria-current=\"page\""
    } else {
        " class=\"nav-link\""
    };
    let export_state = if active == Active::Export {
        " class=\"nav-link is-active\" aria-current=\"page\""
    } else {
        " class=\"nav-link\""
    };

    format!(
        r##"<nav id="main-nav" class="main-nav" aria-label="Main navigation"{oob_attribute}>
  <ul class="nav-list">
    <li><a href="{todos_href}"{todos_state}>Todos</a></li>
    <li><a href="/categories"{categories_state}>Categories</a></li>
    <li><a href="/reports"{reports_state}>Reports</a></li>
    <li><a href="/import"{import_state}>Import</a></li>
    <li><a href="/export"{export_state}>Export</a></li>
  </ul>
</nav>"##,
        todos_href = escape(todos_href),
        oob_attribute = oob_attribute,
        todos_state = todos_state,
        categories_state = categories_state,
        reports_state = reports_state,
        import_state = import_state,
        export_state = export_state,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_both_entries_with_the_active_one_highlighted() {
        let todos = render(Active::Todos, "/?date=2026-11-26");
        assert!(todos.contains(">Todos</a>"));
        assert!(todos.contains(">Categories</a>"));
        assert!(todos.contains(">Reports</a>"));
        assert!(todos.contains("href=\"/?date=2026-11-26\""));
        assert!(todos.contains("href=\"/reports\""));
        assert!(todos.contains("aria-current=\"page\""));
        assert!(
            todos.contains(">Categories</a>")
                && !todos.contains("href=\"/categories\" class=\"nav-link is-active\"")
        );

        let categories = render(Active::Categories, "/");
        assert!(
            categories.contains(
                "href=\"/categories\" class=\"nav-link is-active\" aria-current=\"page\""
            )
        );
        assert!(categories.contains("href=\"/\""));

        let reports = render(Active::Reports, "/?date=2026-11-26");
        assert!(
            reports
                .contains("href=\"/reports\" class=\"nav-link is-active\" aria-current=\"page\"")
        );

        let import = render(Active::Import, "/");
        assert!(
            import.contains("href=\"/import\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
        assert!(import.contains(">Import</a>"));
        assert!(
            !import.contains(">Categories</a>")
                || import.contains("href=\"/categories\" class=\"nav-link\"")
        );

        let export = render(Active::Export, "/");
        assert!(
            export.contains("href=\"/export\" class=\"nav-link is-active\" aria-current=\"page\"")
        );
        assert!(export.contains(">Export</a>"));
        assert!(export.contains("href=\"/import\" class=\"nav-link\""));
    }

    #[test]
    fn renders_an_out_of_band_variant_for_clone_refreshes() {
        let navigation = render_oob(Active::Todos, "/?date=2026-12-01");
        assert!(navigation.contains("id=\"main-nav\""));
        assert!(navigation.contains("hx-swap-oob=\"outerHTML\""));
        assert!(navigation.contains("href=\"/?date=2026-12-01\""));
    }
}
