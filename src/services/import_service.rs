use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};

use crate::data::change_event::ChangeSource;
use crate::data::traits::{CategoryRepository, TodoRepository};
use crate::models::todo::Todo;

/// Maximum number of Markdown files accepted by one import request.
pub const MAX_FILES: usize = 3;

/// One uploaded Markdown file, decoded as UTF-8 by the controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportFile {
    pub name: String,
    pub content: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Imported,
    Rejected,
}

impl FileStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Imported => "imported",
            Self::Rejected => "rejected",
        }
    }
}

/// Outcome for one uploaded file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReport {
    pub name: String,
    pub status: FileStatus,
    pub month: Option<String>,
    pub days: usize,
    pub todos: usize,
    pub categories_added: usize,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// Outcome for one import request (1 to 3 files).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSummary {
    pub files: Vec<FileReport>,
}

impl ImportSummary {
    pub fn imported_files(&self) -> usize {
        self.files
            .iter()
            .filter(|file| file.status == FileStatus::Imported)
            .count()
    }

    pub fn rejected_files(&self) -> usize {
        self.files
            .iter()
            .filter(|file| file.status == FileStatus::Rejected)
            .count()
    }

    pub fn days_imported(&self) -> usize {
        self.files.iter().map(|file| file.days).sum()
    }

    pub fn todos_imported(&self) -> usize {
        self.files.iter().map(|file| file.todos).sum()
    }

    pub fn categories_added(&self) -> usize {
        self.files.iter().map(|file| file.categories_added).sum()
    }

    /// `imported` when every file was written, `partial` for a mix, `rejected` otherwise.
    pub fn status(&self) -> &'static str {
        match (self.imported_files(), self.rejected_files()) {
            (_, 0) => "imported",
            (0, _) => "rejected",
            _ => "partial",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportRequestError {
    NoFiles,
    TooManyFiles,
}

impl ImportRequestError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoFiles => "Choose between 1 and 3 Markdown files to import.",
            Self::TooManyFiles => "An import can hold at most 3 Markdown files.",
        }
    }
}

#[derive(Debug, Default)]
struct ParsedFile {
    /// `YYYY-MM` from the first `# TODOS YYYYMM` heading.
    month: Option<String>,
    /// `YYYY-MM-DD` to that day's TODOs, sorted by date.
    days: BTreeMap<String, Vec<Todo>>,
    categories: BTreeSet<String>,
    warnings: Vec<String>,
}

/// Import 1 to 3 Markdown files.
///
/// Files are parsed in full before being written: a file with syntax errors is
/// rejected without touching the store. Imported dates are replaced day by
/// day; dates absent from the files are untouched. Non-empty categories are
/// added to the shared catalog when missing.
pub async fn import_files(
    todos: &dyn TodoRepository,
    categories: &dyn CategoryRepository,
    files: &[ImportFile],
) -> Result<ImportSummary, ImportRequestError> {
    if files.is_empty() {
        return Err(ImportRequestError::NoFiles);
    }
    if files.len() > MAX_FILES {
        return Err(ImportRequestError::TooManyFiles);
    }

    let mut reports = Vec::with_capacity(files.len());
    for file in files {
        reports.push(import_one(todos, categories, file).await);
    }
    Ok(ImportSummary { files: reports })
}

async fn import_one(
    todos: &dyn TodoRepository,
    categories: &dyn CategoryRepository,
    file: &ImportFile,
) -> FileReport {
    let parsed = match parse_file(&file.content) {
        Ok(parsed) => parsed,
        Err(errors) => {
            return FileReport {
                name: file.name.clone(),
                status: FileStatus::Rejected,
                month: None,
                days: 0,
                todos: 0,
                categories_added: 0,
                warnings: Vec::new(),
                errors,
            };
        }
    };

    let mut errors = Vec::new();
    let mut categories_added = 0;
    for category in &parsed.categories {
        match categories.add(category).await {
            Ok(()) => categories_added += 1,
            Err(error) if error == "duplicate category" => {}
            Err(error) => errors.push(format!("category '{category}': {error}")),
        }
    }

    let mut days = 0;
    let mut imported_todos = 0;
    if errors.is_empty() {
        'dates: for (date, day_todos) in &parsed.days {
            if let Err(error) = todos.delete_for_date(date).await {
                errors.push(format!("{date}: {error}"));
                break;
            }
            // One bulk write per date (015-05). A failed batch aborts the
            // whole import; the pipeline is not atomic, so the failing date
            // may hold part of its keys and only fully written dates are
            // counted below.
            // Tagged so CDC records `source=import`; the decorator allocates
            // fresh ids and zero minutes (017) on the imported copies.
            if let Err(error) = todos
                .save_many_tagged(day_todos, ChangeSource::Import, &[])
                .await
            {
                errors.push(format!("{date}: {error}"));
                break 'dates;
            }
            imported_todos += day_todos.len();
            days += 1;
        }
    }

    FileReport {
        name: file.name.clone(),
        status: if errors.is_empty() {
            FileStatus::Imported
        } else {
            FileStatus::Rejected
        },
        month: parsed.month,
        days,
        todos: imported_todos,
        categories_added,
        warnings: parsed.warnings,
        errors,
    }
}

/// Parse one monthly Markdown file. Every problem is reported with its line.
fn parse_file(content: &str) -> Result<ParsedFile, Vec<String>> {
    // Some editors save a UTF-8 BOM before the first heading.
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut parsed = ParsedFile::default();
    let mut current_month: Option<String> = None;
    let mut current_date: Option<String> = None;
    let mut errors = Vec::new();

    for (index, raw_line) in content.lines().enumerate() {
        let number = index + 1;
        let line = raw_line.trim();
        if line.is_empty() || line == "---" {
            continue;
        }

        if let Some(rest) = line.strip_prefix("## ") {
            match parse_day_heading(rest) {
                Ok((date, weekday_name)) => {
                    if parsed.days.contains_key(&date) {
                        errors.push(format!("line {number}: day {date} appears more than once"));
                        continue;
                    }
                    if let Some(month) = &current_month {
                        let compact = date.replace('-', "");
                        if !compact.starts_with(month) {
                            parsed.warnings.push(format!(
                                "line {number}: day {date} is outside the {}-{} month heading",
                                &month[0..4],
                                &month[4..6]
                            ));
                        }
                    }
                    if let Some(name) = weekday_name {
                        warn_weekday_mismatch(&mut parsed.warnings, number, &date, &name);
                    }
                    parsed.days.insert(date.clone(), Vec::new());
                    current_date = Some(date);
                }
                Err(message) => errors.push(format!("line {number}: {message}")),
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("# ") {
            match parse_month_heading(rest) {
                Ok(month) => {
                    if parsed.month.is_none() {
                        parsed.month = Some(format!("{}-{}", &month[0..4], &month[4..6]));
                    }
                    current_month = Some(month);
                }
                Err(message) => errors.push(format!("line {number}: {message}")),
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("- ") {
            let Some(date) = current_date.clone() else {
                errors.push(format!(
                    "line {number}: TODO line appears before any day heading"
                ));
                continue;
            };
            match parse_todo_line(rest) {
                Ok((is_done, priority, description, category)) => {
                    let Ok(todo) = Todo::new(&date, &description, priority, is_done, &category)
                    else {
                        errors.push(format!("line {number}: invalid TODO"));
                        continue;
                    };
                    let day = parsed.days.entry(date.clone()).or_default();
                    if day.iter().any(|existing| existing.priority == priority) {
                        errors.push(format!(
                            "line {number}: duplicate priority {priority} on {date}"
                        ));
                        continue;
                    }
                    if !category.is_empty() {
                        parsed.categories.insert(category);
                    }
                    day.push(todo);
                }
                Err(message) => errors.push(format!("line {number}: {message}")),
            }
            continue;
        }

        errors.push(format!(
            "line {number}: unrecognized line; expected '# TODOS YYYYMM', '## YYYYMMDD - Weekday' or '- [ ] N. Description | Category'"
        ));
    }

    if parsed.days.is_empty() {
        errors.push("file contains no day headings (## YYYYMMDD - Weekday)".to_string());
    }
    for (date, todos) in &parsed.days {
        if todos.is_empty() {
            errors.push(format!("day {date} has no TODO lines"));
        }
    }
    if parsed.month.is_none() && !parsed.days.is_empty() {
        parsed
            .warnings
            .push("no '# TODOS YYYYMM' month heading found".to_string());
    }

    if errors.is_empty() {
        Ok(parsed)
    } else {
        Err(errors)
    }
}

fn parse_month_heading(rest: &str) -> Result<String, String> {
    let token = match rest.strip_prefix("TODOS ") {
        Some(token) => token.trim(),
        None => return Err("month heading must look like '# TODOS YYYYMM'".to_string()),
    };
    if token.len() != 6 || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("month heading must look like '# TODOS YYYYMM'".to_string());
    }
    let month: u32 = token[4..6].parse().unwrap_or(0);
    if !(1..=12).contains(&month) {
        return Err("month heading must use a month between 01 and 12".to_string());
    }
    Ok(token.to_string())
}

fn parse_day_heading(rest: &str) -> Result<(String, Option<String>), String> {
    let (token, weekday) = match rest.split_once(" - ") {
        Some((token, weekday)) => (token.trim(), Some(weekday.trim())),
        None => (rest.trim(), None),
    };
    if token.len() != 8 || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(
            "day heading must look like '## YYYYMMDD - Weekday' or '## YYYYMMDD'".to_string(),
        );
    }
    let parsed = NaiveDate::parse_from_str(token, "%Y%m%d")
        .map_err(|_| format!("'{token}' is not a valid calendar date"))?;
    let weekday = weekday.filter(|name| !name.is_empty()).map(str::to_string);
    Ok((parsed.format("%Y-%m-%d").to_string(), weekday))
}

fn warn_weekday_mismatch(warnings: &mut Vec<String>, line: usize, date: &str, name: &str) {
    let actual = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .map(|parsed| parsed.weekday().number_from_monday());
    match spanish_weekday_number(name) {
        Some(expected) if Some(expected) == actual => {}
        Some(_) => warnings.push(format!(
            "line {line}: weekday '{name}' does not match {date}"
        )),
        None => warnings.push(format!(
            "line {line}: unrecognized weekday '{name}' (ignored)"
        )),
    }
}

fn spanish_weekday_number(name: &str) -> Option<u32> {
    match name.trim().to_lowercase().as_str() {
        "lunes" => Some(1),
        "martes" => Some(2),
        "miércoles" | "miercoles" => Some(3),
        "jueves" => Some(4),
        "viernes" => Some(5),
        "sábado" | "sabado" => Some(6),
        "domingo" => Some(7),
        _ => None,
    }
}

/// Parse the remainder of a `- [ ] N. Description | Category` line.
fn parse_todo_line(rest: &str) -> Result<(bool, u32, String, String), String> {
    let (is_done, after_mark) = parse_checkbox(rest)?;
    let (priority_raw, after_priority) = after_mark
        .split_once(". ")
        .ok_or_else(|| "priority must look like 'N. ' after the checkbox".to_string())?;
    if priority_raw.is_empty() || !priority_raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("priority must be a positive integer".to_string());
    }
    let priority: u32 = priority_raw
        .parse()
        .map_err(|_| "priority must be a positive integer".to_string())?;
    if priority == 0 {
        return Err("priority must be a positive integer".to_string());
    }

    // The category is the last pipe-separated field, so descriptions may
    // contain pipes without losing their category.
    let (description, category) = match after_priority.rsplit_once('|') {
        Some((description, category)) => (description.trim(), category.trim()),
        None => (after_priority.trim(), ""),
    };
    if description.is_empty() {
        return Err("TODO description must not be empty".to_string());
    }

    Ok((
        is_done,
        priority,
        description.to_string(),
        category.to_string(),
    ))
}

fn parse_checkbox(rest: &str) -> Result<(bool, &str), String> {
    let bytes = rest.as_bytes();
    if bytes.len() < 4 || bytes[0] != b'[' || bytes[2] != b']' || bytes[3] != b' ' {
        return Err("TODO line must start with '- [ ]', '- [x]' or '- [X]'".to_string());
    }
    let is_done = match bytes[1] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return Err("TODO line must start with '- [ ]', '- [x]' or '- [X]'".to_string()),
    };
    Ok((is_done, &rest[4..]))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::data::error::RepositoryError;
    use crate::data::memory_repository::{MemoryCategoryRepository, MemoryTodoRepository};
    use crate::data::traits::TodoRepository;

    /// Counts bulk vs single writes so tests can prove an imported date is
    /// written with one `save_many` call (015-05).
    #[derive(Clone, Default)]
    struct CountingTodoRepository {
        inner: MemoryTodoRepository,
        save_calls: Arc<AtomicUsize>,
        save_many_calls: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl TodoRepository for CountingTodoRepository {
        async fn get(&self, date: &str, priority: u32) -> Option<Todo> {
            self.inner.get(date, priority).await
        }

        async fn list_for_date(&self, date: &str) -> Vec<Todo> {
            self.inner.list_for_date(date).await
        }

        async fn save(&self, todo: &Todo) -> Result<(), String> {
            self.save_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.save(todo).await
        }

        async fn save_many(&self, todos: &[Todo]) -> Result<(), String> {
            self.save_many_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.save_many(todos).await
        }

        async fn delete_for_date(&self, date: &str) -> Result<(), String> {
            self.inner.delete_for_date(date).await
        }

        async fn set_done(&self, date: &str, priority: u32, done: bool) -> Result<(), String> {
            self.inner.set_done(date, priority, done).await
        }

        async fn allocate_added_priority(&self, date: &str) -> u32 {
            self.inner.allocate_added_priority(date).await
        }

        async fn allocate_ids(&self, count: usize) -> Result<Vec<u64>, String> {
            self.inner.allocate_ids(count).await
        }

        async fn has_recorded(&self, date: &str) -> bool {
            self.inner.has_recorded(date).await
        }

        async fn list_all(&self) -> Result<Vec<Todo>, RepositoryError> {
            self.inner.list_all().await
        }
    }

    const SAMPLE: &str = "\
# TODOS 202507

---

## 20250701 - Martes

- [x] 1. Trabajar en Alerts | Laboral
- [ ] 2. Trabajar en tooling | Laboral
- [x] 3. [[Ejercicio]] | Salud
- [x] 4. Ir por Erin | Familiar
- [ ] 5. Leer [[Rust]]book | Educación
- [ ] 6. Leer Tesis | Educación
";

    fn file(name: &str, content: &str) -> ImportFile {
        ImportFile {
            name: name.to_string(),
            content: content.to_string(),
        }
    }

    #[test]
    fn parses_the_sample_month_with_states_and_categories() {
        let parsed = parse_file(SAMPLE).unwrap();
        assert_eq!(parsed.month.as_deref(), Some("2025-07"));
        assert_eq!(parsed.days.len(), 1);
        let day = parsed.days.get("2025-07-01").unwrap();
        assert_eq!(day.len(), 6);
        assert!(day[0].is_done);
        assert_eq!(day[0].todo, "Trabajar en Alerts");
        assert_eq!(day[0].category, "Laboral");
        assert_eq!(day[0].weekday, 2);
        assert!(!day[1].is_done);
        assert_eq!(day[4].todo, "Leer [[Rust]]book");
        assert_eq!(
            parsed.categories.into_iter().collect::<Vec<_>>(),
            vec![
                "Educación".to_string(),
                "Familiar".to_string(),
                "Laboral".to_string(),
                "Salud".to_string(),
            ]
        );
    }

    #[test]
    fn accepts_a_utf8_bom_before_the_month_heading() {
        let content = format!("\u{feff}{SAMPLE}");
        let parsed = parse_file(&content).unwrap();
        assert_eq!(parsed.month.as_deref(), Some("2025-07"));
        assert_eq!(parsed.days.len(), 1);
    }

    #[test]
    fn accepts_uppercase_x_non_contiguous_priorities_and_optional_categories() {
        let content = "\
# TODOS 202602
## 20260210 - Martes
- [X] 1. Uno
- [ ] 5. Cinco | Personal
";
        let parsed = parse_file(content).unwrap();
        let day = parsed.days.get("2026-02-10").unwrap();
        assert!(day[0].is_done);
        assert_eq!(day[0].category, "");
        assert_eq!(day[1].priority, 5);
        assert_eq!(day[1].category, "Personal");
    }

    #[test]
    fn rejects_malformed_todos_with_line_numbers() {
        let content = "\
# TODOS 202602
## 20260210 - Martes
- [ ] 1. Valid | Personal
- [!] 2. Bad checkbox | Personal
";
        let errors = parse_file(content).unwrap_err();
        assert!(errors.iter().any(|error| error.contains("line 4")));
        assert!(!errors.is_empty());
    }

    #[test]
    fn rejects_duplicate_priorities_on_the_same_day() {
        let content = "\
# TODOS 202602
## 20260210 - Martes
- [ ] 2. First | Personal
- [ ] 2. Second | Personal
";
        let errors = parse_file(content).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.contains("duplicate priority 2"))
        );
    }

    #[test]
    fn rejects_a_day_without_todos() {
        let content = "# TODOS 202602\n## 20260210 - Martes\n";
        let errors = parse_file(content).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.contains("has no TODO lines"))
        );
    }

    #[test]
    fn warns_about_a_weekday_mismatch_but_imports_the_day() {
        let content = "\
# TODOS 202507
## 20250701 - Lunes
- [ ] 1. Uno | Personal
";
        let parsed = parse_file(content).unwrap();
        assert!(
            parsed
                .warnings
                .iter()
                .any(|warning| warning.contains("does not match"))
        );
        assert!(parsed.days.contains_key("2025-07-01"));
    }

    #[test]
    fn a_description_can_contain_a_pipe() {
        let content = "\
# TODOS 202507
## 20250701 - Martes
- [ ] 1. Revisar A | B | Personal
";
        let parsed = parse_file(content).unwrap();
        let todo = &parsed.days.get("2025-07-01").unwrap()[0];
        assert_eq!(todo.todo, "Revisar A | B");
        assert_eq!(todo.category, "Personal");
    }

    #[tokio::test]
    async fn imports_files_and_replaces_only_the_imported_dates() {
        let todos = MemoryTodoRepository::default();
        let categories = MemoryCategoryRepository::default();
        todos
            .save(&Todo::new("2025-07-01", "Old value", 99, false, "Old").unwrap())
            .await
            .unwrap();
        todos
            .save(&Todo::new("2025-06-30", "Keep me", 1, true, "Personal").unwrap())
            .await
            .unwrap();

        let summary = import_files(&todos, &categories, &[file("july.md", SAMPLE)])
            .await
            .unwrap();
        assert_eq!(summary.imported_files(), 1);
        assert_eq!(summary.rejected_files(), 0);
        assert_eq!(summary.days_imported(), 1);
        assert_eq!(summary.todos_imported(), 6);
        assert_eq!(summary.categories_added(), 4);

        let imported = todos.list_for_date("2025-07-01").await;
        assert_eq!(imported.len(), 6);
        assert!(!imported.iter().any(|todo| todo.todo == "Old value"));
        let untouched = todos.list_for_date("2025-06-30").await;
        assert_eq!(untouched.len(), 1);
        assert_eq!(untouched[0].todo, "Keep me");
        assert!(categories.contains("Salud").await);
    }

    /// 017-01: imported TODOs always start at zero minutes.
    #[tokio::test]
    async fn imported_todos_start_at_zero_minutes() {
        let todos = MemoryTodoRepository::default();
        let categories = MemoryCategoryRepository::default();
        import_files(&todos, &categories, &[file("july.md", SAMPLE)])
            .await
            .unwrap();

        let imported = todos.list_for_date("2025-07-01").await;
        assert_eq!(imported.len(), 6);
        assert!(imported.iter().all(|todo| todo.time_minutes == 0));
    }

    #[tokio::test]
    async fn a_rejected_file_writes_nothing() {
        let todos = MemoryTodoRepository::default();
        let categories = MemoryCategoryRepository::default();
        let content = "\
# TODOS 202507
## 20250701 - Martes
- [ ] 1. Valid | Nueva
- [ ] zero. Broken | Nueva
";
        let summary = import_files(&todos, &categories, &[file("broken.md", content)])
            .await
            .unwrap();
        assert_eq!(summary.rejected_files(), 1);
        assert_eq!(summary.days_imported(), 0);
        assert!(todos.list_for_date("2025-07-01").await.is_empty());
        assert!(!categories.contains("Nueva").await);
    }

    /// 015-05: a multi-TODO date is written with one bulk call, not one
    /// `save` per TODO.
    #[tokio::test]
    async fn a_multi_todo_date_is_written_with_one_bulk_call() {
        let counting = CountingTodoRepository::default();
        let categories = MemoryCategoryRepository::default();

        let summary = import_files(&counting, &categories, &[file("july.md", SAMPLE)])
            .await
            .unwrap();

        assert_eq!(summary.todos_imported(), 6);
        assert_eq!(counting.save_many_calls.load(Ordering::SeqCst), 1);
        assert_eq!(counting.save_calls.load(Ordering::SeqCst), 0);
        assert_eq!(counting.inner.list_for_date("2025-07-01").await.len(), 6);
    }

    #[tokio::test]
    async fn imports_at_most_three_files() {
        let todos = MemoryTodoRepository::default();
        let categories = MemoryCategoryRepository::default();
        assert_eq!(
            import_files(&todos, &categories, &[]).await,
            Err(ImportRequestError::NoFiles)
        );
        let files = vec![file("a.md", SAMPLE); 4];
        assert_eq!(
            import_files(&todos, &categories, &files).await,
            Err(ImportRequestError::TooManyFiles)
        );
    }
}
