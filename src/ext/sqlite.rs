//! SQLite / Database Explorer built-in extension:
//! - Auto-discovers `.db`, `.sqlite`, `.sqlite3` files in the workspace + custom pinned paths.
//! - Inspects tables, views, indexes, row counts, and column schemas (PK / NOT NULL / type).
//! - Center SQL Query Workbench with `Ctrl+Enter` execution, interactive tabular grid,
//!   read-only safety mode, query history, and CSV export.
//! - Uses `sqlite3` CLI with automatic fallback to `python3`'s built-in `sqlite3` module
//!   through `process::capture` (strict timeouts & output budgets).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, Margin, Ui, Vec2};
use serde_json::Value;

use crate::app::OxideApp;
use crate::ext::ui_shared::{
    badge_pill, card_border, card_fill, card_frame, empty_state, filter_chip, format_bytes,
    hairline, icon_btn, pill_button, search_input, section_header, truncate_str, with_alpha,
    workbench_header,
};
use crate::icons::{self, ci};
use crate::process::{self, Limits};

const SQLITE_LIMITS: Limits = Limits {
    timeout: Duration::from_secs(15),
    stdout: 4 * 1024 * 1024,
    stderr: 256 * 1024,
};

#[derive(Clone, Debug)]
pub struct ColumnInfo {
    pub name: String,
    pub col_type: String,
    pub not_null: bool,
    pub is_pk: bool,
}

#[derive(Clone, Debug)]
pub struct TableInfo {
    pub name: String,
    pub kind: String, // "table" or "view"
    pub sql: String,
    pub row_count: Option<i64>,
    pub columns: Vec<ColumnInfo>,
}

#[derive(Clone, Debug, Default)]
pub struct DbSchema {
    pub tables: Vec<TableInfo>,
    pub indexes: Vec<(String, String)>, // (index_name, table_name)
}

#[derive(Clone, Debug)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub elapsed_ms: u64,
    pub message: Option<String>,
}

enum Req {
    Schema {
        db: PathBuf,
    },
    Query {
        db: PathBuf,
        sql: String,
        read_only: bool,
    },
}

enum Res {
    Schema {
        db: PathBuf,
        schema: Result<DbSchema, String>,
    },
    Query {
        db: PathBuf,
        sql: String,
        result: Result<QueryResult, String>,
    },
}

pub struct SqliteState {
    pub workspace_dbs: Vec<PathBuf>,
    pub pinned_dbs: Vec<PathBuf>,
    scanned_root: Option<PathBuf>,

    pub active_db: Option<PathBuf>,
    pub schemas: HashMap<PathBuf, Result<DbSchema, String>>,
    pub schema_loading: Option<PathBuf>,
    pub expanded_tables: std::collections::HashSet<(PathBuf, String)>,

    pub add_path_open: bool,
    pub add_path_input: String,
    pub filter_query: String,

    pub sql_input: String,
    pub read_only: bool,
    pub query_running: bool,
    pub query_result: Option<Result<QueryResult, String>>,
    pub query_history: Vec<String>,

    worker: crate::ext::LazyWorker<Req, Res>,
}

fn handle_sqlite_req(req: Req) -> Res {
    match req {
        Req::Schema { db } => Res::Schema {
            schema: fetch_schema(&db),
            db,
        },
        Req::Query { db, sql, read_only } => Res::Query {
            result: execute_query(&db, &sql, read_only),
            db,
            sql,
        },
    }
}

impl SqliteState {
    pub fn new(ctx: egui::Context) -> Self {
        let worker = crate::ext::LazyWorker::new("oxide-ext-sqlite", ctx, handle_sqlite_req);
        Self {
            workspace_dbs: Vec::new(),
            pinned_dbs: Vec::new(),
            scanned_root: None,
            active_db: None,
            schemas: HashMap::new(),
            schema_loading: None,
            expanded_tables: std::collections::HashSet::new(),
            add_path_open: false,
            add_path_input: String::new(),
            filter_query: String::new(),
            sql_input:
                "SELECT name, type FROM sqlite_master WHERE type IN ('table','view') ORDER BY name;"
                    .to_string(),
            read_only: false,
            query_running: false,
            query_result: None,
            query_history: Vec::new(),
            worker,
        }
    }

    pub fn poll(&mut self) {
        while let Some(res) = self.worker.try_recv() {
            match res {
                Res::Schema { db, schema } => {
                    if self.schema_loading.as_ref() == Some(&db) {
                        self.schema_loading = None;
                    }
                    if self.schemas.len() >= 16 {
                        self.schemas.clear();
                    }
                    self.schemas.insert(db, schema);
                }
                Res::Query { db, sql, result } => {
                    if self.active_db.as_ref() != Some(&db) {
                        continue;
                    }
                    self.query_running = false;
                    if result.is_ok() {
                        self.query_history.retain(|s| s != &sql);
                        self.query_history.insert(0, sql);
                        self.query_history.truncate(25);
                    }
                    self.query_result = Some(result);
                }
            }
        }
    }

    pub fn scan_workspace(&mut self, root: &Path, force: bool) {
        if !force && self.scanned_root.as_deref() == Some(root) {
            return;
        }
        self.scanned_root = Some(root.to_path_buf());
        self.workspace_dbs = discover_sqlite_files(root);
        if self.active_db.is_none() {
            if let Some(first) = self.all_dbs().into_iter().next() {
                self.select_db(first, false);
            }
        }
    }

    pub fn mark_demo_scanned(&mut self, root: PathBuf) {
        self.scanned_root = Some(root);
    }

    pub fn all_dbs(&self) -> Vec<PathBuf> {
        let mut all = self.workspace_dbs.clone();
        for p in &self.pinned_dbs {
            if !all.contains(p) {
                all.push(p.clone());
            }
        }
        all
    }

    pub fn select_db(&mut self, db: PathBuf, force: bool) {
        self.active_db = Some(db.clone());
        if force || !self.schemas.contains_key(&db) {
            self.schema_loading = Some(db.clone());
            self.worker.send(Req::Schema { db });
        }
    }

    pub fn run_query(&mut self, db: PathBuf, sql: String) {
        let trimmed = sql.trim().to_string();
        if trimmed.is_empty() || self.query_running {
            return;
        }
        self.active_db = Some(db.clone());
        self.sql_input = trimmed.clone();
        self.query_running = true;
        self.query_result = None;
        self.worker.send(Req::Query {
            db,
            sql: trimmed,
            read_only: self.read_only,
        });
    }
}

/// Resolve `python3` or `python` on PATH (for cross-platform stdlib sqlite3 bridge).
fn python_bin() -> Option<&'static str> {
    if crate::ext::docker::which_cli("python3") {
        Some("python3")
    } else if crate::ext::docker::which_cli("python") {
        Some("python")
    } else {
        None
    }
}

#[cfg(test)]
fn has_engine() -> bool {
    crate::ext::docker::which_cli("sqlite3") || python_bin().is_some()
}

fn discover_sqlite_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let walker = ignore::WalkBuilder::new(root).max_depth(Some(5)).build();
    for entry in walker.flatten().take(1000) {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "db" | "sqlite" | "sqlite3" | "db3") {
            found.push(p.to_path_buf());
        }
    }
    found.sort();
    found
}

const PY_BRIDGE: &str = r#"
import json, sqlite3, sys, time
db_path, sql, ro = sys.argv[1], sys.argv[2], sys.argv[3] == "1"
t0 = time.perf_counter()
uri = f"file:{db_path}?mode=ro" if ro else db_path
con = sqlite3.connect(uri, uri=ro)
try:
    cur = con.cursor()
    cur.execute(sql)
    cols = [d[0] for d in cur.description] if cur.description else []
    rows = []
    if cols:
        for r in cur.fetchmany(500):
            rows.append([None if v is None else str(v) for v in r])
    else:
        con.commit()
    ms = int(round((time.perf_counter() - t0) * 1000))
    print(json.dumps({
        "columns": cols,
        "rows": rows,
        "elapsed_ms": ms,
        "rowcount": cur.rowcount,
    }))
finally:
    con.close()
"#;

const PY_SCHEMA: &str = r#"
import json, sqlite3, sys
db_path = sys.argv[1]
con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
try:
    cur = con.cursor()
    cur.execute("SELECT name, type, COALESCE(sql, '') FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY type, name")
    tables = []
    for name, kind, sql in cur.fetchall():
        safe = name.replace('"', '""')
        cols = []
        try:
            for cid, cname, ctype, notnull, dflt, pk in cur.execute(f'PRAGMA table_info("{safe}")').fetchall():
                cols.append({"name": cname, "col_type": ctype or "", "not_null": bool(notnull), "is_pk": bool(pk)})
        except Exception:
            pass
        cnt = None
        if kind == "table":
            try:
                cnt = cur.execute(f'SELECT COUNT(*) FROM "{safe}"').fetchone()[0]
            except Exception:
                cnt = None
        tables.append({"name": name, "kind": kind, "sql": sql, "row_count": cnt, "columns": cols})
    cur.execute("SELECT name, tbl_name FROM sqlite_master WHERE type = 'index' AND name NOT LIKE 'sqlite_%' ORDER BY name")
    indexes = [[r[0], r[1]] for r in cur.fetchall()]
    print(json.dumps({"tables": tables, "indexes": indexes}))
finally:
    con.close()
"#;

fn fetch_schema(db: &Path) -> Result<DbSchema, String> {
    if !db.is_file() {
        return Err(format!("Database file not found: {}", db.display()));
    }
    if let Some(py) = python_bin() {
        let mut cmd = Command::new(py);
        cmd.arg("-c").arg(PY_SCHEMA).arg(db);
        let out = process::capture(&mut cmd, SQLITE_LIMITS)
            .map_err(|e| format!("Failed to inspect SQLite database: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        let v: Value =
            serde_json::from_slice(&out.stdout).map_err(|e| format!("Invalid schema JSON: {e}"))?;
        return Ok(parse_schema_value(&v));
    }

    // Fallback: direct `sqlite3 -json`
    let raw = run_sqlite3_json(
        db,
        "SELECT name, type, COALESCE(sql, '') AS sql FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY type, name;",
    )?;
    let mut tables = Vec::new();
    if let Some(arr) = raw.as_array() {
        for item in arr {
            let name = item["name"].as_str().unwrap_or_default().to_string();
            let kind = item["type"].as_str().unwrap_or("table").to_string();
            let sql = item["sql"].as_str().unwrap_or_default().to_string();
            let safe = name.replace('"', "\"\"");
            let mut columns = Vec::new();
            if let Ok(cval) = run_sqlite3_json(db, &format!("PRAGMA table_info(\"{safe}\");")) {
                if let Some(carr) = cval.as_array() {
                    for c in carr {
                        columns.push(ColumnInfo {
                            name: c["name"].as_str().unwrap_or_default().to_string(),
                            col_type: c["type"].as_str().unwrap_or_default().to_string(),
                            not_null: c["notnull"].as_i64().unwrap_or(0) != 0,
                            is_pk: c["pk"].as_i64().unwrap_or(0) != 0,
                        });
                    }
                }
            }
            tables.push(TableInfo {
                name,
                kind,
                sql,
                row_count: None,
                columns,
            });
        }
    }
    Ok(DbSchema {
        tables,
        indexes: Vec::new(),
    })
}

fn parse_schema_value(v: &Value) -> DbSchema {
    let mut tables = Vec::new();
    if let Some(arr) = v["tables"].as_array() {
        for t in arr {
            let mut columns = Vec::new();
            if let Some(carr) = t["columns"].as_array() {
                for c in carr {
                    columns.push(ColumnInfo {
                        name: c["name"].as_str().unwrap_or_default().to_string(),
                        col_type: c["col_type"].as_str().unwrap_or_default().to_string(),
                        not_null: c["not_null"].as_bool().unwrap_or(false),
                        is_pk: c["is_pk"].as_bool().unwrap_or(false),
                    });
                }
            }
            tables.push(TableInfo {
                name: t["name"].as_str().unwrap_or_default().to_string(),
                kind: t["kind"].as_str().unwrap_or("table").to_string(),
                sql: t["sql"].as_str().unwrap_or_default().to_string(),
                row_count: t["row_count"].as_i64(),
                columns,
            });
        }
    }
    let mut indexes = Vec::new();
    if let Some(arr) = v["indexes"].as_array() {
        for idx in arr {
            if let (Some(a), Some(b)) = (idx[0].as_str(), idx[1].as_str()) {
                indexes.push((a.to_string(), b.to_string()));
            }
        }
    }
    DbSchema { tables, indexes }
}

fn run_sqlite3_json(db: &Path, sql: &str) -> Result<Value, String> {
    let mut cmd = Command::new("sqlite3");
    cmd.arg("-json").arg(db).arg(sql);
    let out =
        process::capture(&mut cmd, SQLITE_LIMITS).map_err(|e| format!("sqlite3 failed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    serde_json::from_str(&text).map_err(|e| format!("JSON parse error: {e}"))
}

pub fn execute_query(db: &Path, sql: &str, read_only: bool) -> Result<QueryResult, String> {
    if let Some(py) = python_bin() {
        let mut cmd = Command::new(py);
        cmd.arg("-c")
            .arg(PY_BRIDGE)
            .arg(db)
            .arg(sql)
            .arg(if read_only { "1" } else { "0" });
        let out = process::capture(&mut cmd, SQLITE_LIMITS)
            .map_err(|e| format!("SQLite execution failed: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(err);
        }
        let v: Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| format!("Invalid query response: {e}"))?;
        let columns: Vec<String> = v["columns"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let rows: Vec<Vec<Option<String>>> = v["rows"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|row| {
                        row.as_array()
                            .map(|cells| {
                                cells
                                    .iter()
                                    .map(|c| c.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let elapsed_ms = v["elapsed_ms"].as_u64().unwrap_or(0);
        let rowcount = v["rowcount"].as_i64().unwrap_or(-1);
        let message = if columns.is_empty() {
            Some(if rowcount >= 0 {
                format!("Statement executed successfully ({rowcount} rows affected).")
            } else {
                "Statement executed successfully.".to_string()
            })
        } else {
            None
        };
        return Ok(QueryResult {
            columns,
            rows,
            elapsed_ms,
            message,
        });
    }

    let t0 = Instant::now();
    let val = run_sqlite3_json(db, sql)?;
    let elapsed_ms = t0.elapsed().as_millis() as u64;
    let mut columns = Vec::new();
    let mut rows = Vec::new();
    if let Some(arr) = val.as_array() {
        if let Some(first) = arr.first().and_then(Value::as_object) {
            columns = first.keys().cloned().collect();
        }
        for item in arr.iter().take(500) {
            let mut row = Vec::with_capacity(columns.len());
            for col in &columns {
                let cell = match item.get(col) {
                    None | Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(other) => Some(other.to_string()),
                };
                row.push(cell);
            }
            rows.push(row);
        }
    }
    let message = if columns.is_empty() {
        Some("Query returned 0 rows.".to_string())
    } else {
        None
    };
    Ok(QueryResult {
        columns,
        rows,
        elapsed_ms,
        message,
    })
}

/// Convert query results into RFC-4180 CSV text for 1-click export/copy.
pub fn query_result_to_csv(res: &QueryResult) -> String {
    let mut out = String::new();
    let escape = |s: &str| {
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    out.push_str(
        &res.columns
            .iter()
            .map(|c| escape(c))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for row in &res.rows {
        let line: Vec<String> = row
            .iter()
            .map(|c| escape(c.as_deref().unwrap_or("")))
            .collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

// ---------- Sidebar UI ----------

pub fn show_sidebar(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
        app.ext.sqlite.scan_workspace(&root, false);
    }

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            ui.horizontal(|ui| {
                icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::DATABASE,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("SQLITE EXPLORER")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, &theme, ci::REFRESH, "Rescan databases & reload schema", None)
                        .clicked()
                    {
                        if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
                            app.ext.sqlite.scan_workspace(&root, true);
                        }
                        if let Some(db) = app.ext.sqlite.active_db.clone() {
                            app.ext.sqlite.select_db(db, true);
                        }
                    }
                    if icon_btn(ui, &theme, ci::ADD, "Add database file path…", None).clicked() {
                        app.ext.sqlite.add_path_open = !app.ext.sqlite.add_path_open;
                    }
                    if icon_btn(
                        ui,
                        &theme,
                        ci::OPEN_PREVIEW,
                        "Open SQL Query Workbench",
                        Some(theme.accent),
                    )
                    .clicked()
                    {
                        app.ext.active_workbench = Some(crate::ext::WorkbenchView::Sqlite);
                    }
                });
            });

            if app.ext.sqlite.add_path_open {
                ui.horizontal(|ui| {
                    let iw = (ui.available_width() - 56.0).max(60.0);
                    let r = search_input(
                        ui,
                        &theme,
                        "sq-add-path",
                        &mut app.ext.sqlite.add_path_input,
                        "/path/to/data.sqlite",
                        Some(ci::DATABASE),
                        iw,
                    );
                    let add = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        || pill_button(
                            ui,
                            &theme,
                            "Add",
                            None,
                            true,
                            !app.ext.sqlite.add_path_input.trim().is_empty(),
                        )
                        .clicked();
                    if add {
                        let raw = app.ext.sqlite.add_path_input.trim();
                        let p = PathBuf::from(raw);
                        let resolved = if p.is_absolute() {
                            p
                        } else {
                            app.cwd().join(p)
                        };
                        if resolved.is_file() {
                            if !app.ext.sqlite.pinned_dbs.contains(&resolved) {
                                app.ext.sqlite.pinned_dbs.push(resolved.clone());
                            }
                            app.ext.sqlite.select_db(resolved, true);
                            app.ext.sqlite.add_path_input.clear();
                            app.ext.sqlite.add_path_open = false;
                            app.save_config();
                        } else {
                            app.status(format!("SQLite file not found: {}", resolved.display()));
                        }
                    }
                });
            }

            let dbs = app.ext.sqlite.all_dbs();
            if dbs.is_empty() {
                empty_state(
                    ui,
                    &theme,
                    ci::DATABASE,
                    "No SQLite Databases Found",
                    "Workspace `.db`, `.sqlite`, and `.sqlite3` files appear here automatically, or click + to attach any file.",
                );
                return;
            }

            let w = ui.available_width();
            search_input(
                ui,
                &theme,
                "sq-filter",
                &mut app.ext.sqlite.filter_query,
                "Filter tables & columns…",
                Some(ci::FILTER),
                w,
            );
            let q = app.ext.sqlite.filter_query.trim().to_lowercase();

            hairline(ui, &theme);

            egui::ScrollArea::vertical()
                .id_salt("sqlite-sidebar-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    for db in dbs {
                        let selected = app.ext.sqlite.active_db.as_ref() == Some(&db);
                        let name = db
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| db.display().to_string());
                        let size = std::fs::metadata(&db)
                            .map(|m| format_bytes(m.len()))
                            .unwrap_or_default();

                        egui::Frame::NONE
                            .fill(if selected {
                                with_alpha(theme.accent, if theme.dark { 0.14 } else { 0.09 })
                            } else {
                                card_fill(&theme)
                            })
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                if selected {
                                    with_alpha(theme.accent, 0.40)
                                } else {
                                    card_border(&theme)
                                },
                            ))
                            .corner_radius(7.0)
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            selected,
                                            egui::RichText::new(truncate_str(&name, 20))
                                                .strong()
                                                .size(12.0),
                                        )
                                        .clicked()
                                    {
                                        app.ext.sqlite.select_db(db.clone(), false);
                                    }
                                    ui.label(
                                        egui::RichText::new(size).size(10.0).color(theme.dim),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_btn(
                                                ui,
                                                &theme,
                                                ci::PLAY,
                                                "Open SQL Query Workbench",
                                                Some(theme.accent),
                                            )
                                            .clicked()
                                            {
                                                app.ext.sqlite.select_db(db.clone(), false);
                                                app.ext.active_workbench =
                                                    Some(crate::ext::WorkbenchView::Sqlite);
                                            }
                                        },
                                    );
                                });

                                if selected {
                                    if app.ext.sqlite.schema_loading.as_ref() == Some(&db) {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label(
                                                egui::RichText::new("Reading schema…")
                                                    .size(11.0)
                                                    .color(theme.dim),
                                            );
                                        });
                                    } else if let Some(schema_res) =
                                        app.ext.sqlite.schemas.get(&db).cloned()
                                    {
                                        match schema_res {
                                            Err(e) => {
                                                ui.colored_label(
                                                    theme.error,
                                                    truncate_str(&e, 140),
                                                );
                                            }
                                            Ok(schema) => {
                                                let tables: Vec<&TableInfo> = schema
                                                    .tables
                                                    .iter()
                                                    .filter(|t| {
                                                        q.is_empty()
                                                            || t.name.to_lowercase().contains(&q)
                                                            || t.columns.iter().any(|c| {
                                                                c.name.to_lowercase().contains(&q)
                                                            })
                                                    })
                                                    .collect();
                                                if tables.is_empty() {
                                                    ui.label(
                                                        egui::RichText::new("No matching tables.")
                                                            .size(11.0)
                                                            .color(theme.dim),
                                                    );
                                                }
                                                for tbl in tables {
                                                    let key = (db.clone(), tbl.name.clone());
                                                    let mut exp = app
                                                        .ext
                                                        .sqlite
                                                        .expanded_tables
                                                        .contains(&key);
                                                    let mut preview = false;
                                                    let mut show_ddl = false;
                                                    let hdr_title = if tbl.kind == "view" {
                                                        format!(
                                                            "{} (v)",
                                                            truncate_str(&tbl.name, 14)
                                                        )
                                                    } else {
                                                        truncate_str(&tbl.name, 18)
                                                    };
                                                    section_header(
                                                        ui,
                                                        &theme,
                                                        &format!("sq-tbl-{}", tbl.name),
                                                        Some(ci::TABLE),
                                                        &hdr_title,
                                                        tbl.row_count.map(|c| c.max(0) as usize),
                                                        &mut exp,
                                                        |ui| {
                                                            if icon_btn(
                                                                ui,
                                                                &theme,
                                                                ci::PLAY,
                                                                "Preview top 100 rows",
                                                                Some(theme.accent),
                                                            )
                                                            .clicked()
                                                            {
                                                                preview = true;
                                                            }
                                                            if !tbl.sql.is_empty()
                                                                && icon_btn(
                                                                    ui,
                                                                    &theme,
                                                                    ci::CODE,
                                                                    "Load CREATE SQL into workbench",
                                                                    None,
                                                                )
                                                                .clicked()
                                                            {
                                                                show_ddl = true;
                                                            }
                                                        },
                                                    );
                                                    if show_ddl {
                                                        app.ext.sqlite.sql_input = tbl.sql.clone();
                                                        app.ext.active_workbench =
                                                            Some(crate::ext::WorkbenchView::Sqlite);
                                                    }
                                                    if exp {
                                                        app.ext
                                                            .sqlite
                                                            .expanded_tables
                                                            .insert(key);
                                                        for col in &tbl.columns {
                                                            ui.horizontal(|ui| {
                                                                ui.add_space(18.0);
                                                                ui.label(
                                                                    egui::RichText::new(&col.name)
                                                                        .font(FontId::monospace(
                                                                            11.0,
                                                                        ))
                                                                        .color(theme.text),
                                                                );
                                                                if !col.col_type.is_empty() {
                                                                    ui.label(
                                                                        egui::RichText::new(
                                                                            &col.col_type,
                                                                        )
                                                                        .size(10.0)
                                                                        .color(theme.dim),
                                                                    );
                                                                }
                                                                if col.is_pk {
                                                                    badge_pill(
                                                                        ui,
                                                                        "PK",
                                                                        theme.warning,
                                                                        theme.dark,
                                                                    );
                                                                }
                                                                if col.not_null {
                                                                    badge_pill(
                                                                        ui,
                                                                        "NN",
                                                                        theme.dim,
                                                                        theme.dark,
                                                                    );
                                                                }
                                                            });
                                                        }
                                                    } else {
                                                        app.ext
                                                            .sqlite
                                                            .expanded_tables
                                                            .remove(&key);
                                                    }
                                                    if preview {
                                                        let safe =
                                                            tbl.name.replace('"', "\"\"");
                                                        let sql = format!(
                                                            "SELECT * FROM \"{safe}\" LIMIT 100;"
                                                        );
                                                        app.ext
                                                            .sqlite
                                                            .run_query(db.clone(), sql);
                                                        app.ext.active_workbench =
                                                            Some(crate::ext::WorkbenchView::Sqlite);
                                                    }
                                                }
                                                if !schema.indexes.is_empty() {
                                                    ui.add_space(4.0);
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "INDEXES ({})",
                                                            schema.indexes.len()
                                                        ))
                                                        .strong()
                                                        .size(10.0)
                                                        .color(theme.dim),
                                                    );
                                                    for (idx_name, tbl_name) in
                                                        schema.indexes.iter().take(20)
                                                    {
                                                        ui.label(
                                                            egui::RichText::new(format!(
                                                                "  {idx_name} ({tbl_name})"
                                                            ))
                                                            .font(FontId::monospace(10.5))
                                                            .color(theme.dim),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                    }
                });
        });
}

// ---------- Center Workbench UI ----------

pub fn show_workbench(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let db = app.ext.sqlite.active_db.clone();
    let subtitle = db
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Select a SQLite database from the sidebar".to_string());

    let mut copy_csv = false;
    if workbench_header(
        ui,
        &theme,
        ci::DATABASE,
        "SQLite Database Workbench",
        &subtitle,
        |ui| {
            let has_rows = app
                .ext
                .sqlite
                .query_result
                .as_ref()
                .is_some_and(|r| r.as_ref().is_ok_and(|q| !q.columns.is_empty()));
            if pill_button(ui, &theme, "Copy CSV", Some(ci::COPY), false, has_rows).clicked() {
                copy_csv = true;
            }
        },
    ) {
        app.ext.active_workbench = None;
        return;
    }

    if copy_csv {
        if let Some(Ok(res)) = &app.ext.sqlite.query_result {
            ui.ctx().copy_text(query_result_to_csv(res));
            app.status("Copied query results as CSV".into());
        }
    }

    let Some(db_path) = db else {
        egui::Frame::NONE
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                empty_state(
                    ui,
                    &theme,
                    ci::DATABASE,
                    "No Database Selected",
                    "Pick a `.db` or `.sqlite` file from the SQLite Explorer sidebar to run queries and inspect tables.",
                );
            });
        return;
    };

    egui::Frame::NONE
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

            // SQL editor + quick template pills
            let mut run = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                if app.ext.sqlite.query_running {
                    ui.spinner();
                } else if pill_button(ui, &theme, "Run Query (Ctrl+Enter)", Some(ci::PLAY), true, true)
                    .clicked()
                {
                    run = true;
                }
                if filter_chip(
                    ui,
                    &theme,
                    "Read-Only",
                    Some(theme.warning),
                    app.ext.sqlite.read_only,
                )
                .on_hover_text("Open SQLite in read-only mode to prevent accidental mutations")
                .clicked()
                {
                    app.ext.sqlite.read_only = !app.ext.sqlite.read_only;
                }
                if filter_chip(ui, &theme, "List Tables", None, false).clicked() {
                    app.ext.sqlite.sql_input =
                        "SELECT name, type, sql FROM sqlite_master WHERE type IN ('table','view') ORDER BY name;".into();
                    run = true;
                }
                if !app.ext.sqlite.query_history.is_empty() {
                    let hist = app.ext.sqlite.query_history.clone();
                    egui::ComboBox::from_id_salt("sq-history-combo")
                        .selected_text("History")
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for h in hist {
                                if ui
                                    .selectable_label(false, truncate_str(&h, 48))
                                    .clicked()
                                {
                                    app.ext.sqlite.sql_input = h;
                                }
                            }
                        });
                }
            });

            let sql_id = ui.id().with("sqlite-sql-editor");
            if ui.memory(|m| m.has_focus(sql_id))
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
            {
                run = true;
            }
            card_frame(&theme).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::TextEdit::multiline(&mut app.ext.sqlite.sql_input)
                        .id(sql_id)
                        .font(FontId::monospace(12.5))
                        .desired_width(f32::INFINITY)
                        .desired_rows(4)
                        .hint_text("SELECT * FROM users LIMIT 100;"),
                );
            });

            if run {
                let sql = app.ext.sqlite.sql_input.clone();
                app.ext.sqlite.run_query(db_path.clone(), sql);
            }

            hairline(ui, &theme);

            // Results Data Grid
            if app.ext.sqlite.query_running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Executing SQL query…");
                });
                return;
            }

            match app.ext.sqlite.query_result.clone() {
                None => empty_state(
                    ui,
                    &theme,
                    ci::TABLE,
                    "Ready to Query",
                    "Write any SQL statement above and press Ctrl+Enter, or click ▶ on a table in the sidebar.",
                ),
                Some(Err(err)) => {
                    card_frame(&theme).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.colored_label(theme.error, err);
                    });
                }
                Some(Ok(res)) => {
                    ui.horizontal(|ui| {
                        badge_pill(
                            ui,
                            &format!("{} rows", res.rows.len()),
                            theme.git_added,
                            theme.dark,
                        );
                        badge_pill(
                            ui,
                            &format!("{} cols", res.columns.len()),
                            theme.dim,
                            theme.dark,
                        );
                        badge_pill(
                            ui,
                            &format!("{} ms", res.elapsed_ms),
                            theme.accent,
                            theme.dark,
                        );
                    });
                    if let Some(msg) = &res.message {
                        ui.label(egui::RichText::new(msg).size(12.0).color(theme.dim));
                    }
                    if !res.columns.is_empty() {
                        egui::ScrollArea::both()
                            .id_salt("sqlite-grid-scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Grid::new("sqlite-data-grid")
                                    .striped(true)
                                    .spacing(Vec2::new(14.0, 5.0))
                                    .show(ui, |ui| {
                                        for col in &res.columns {
                                            ui.label(
                                                egui::RichText::new(col)
                                                    .strong()
                                                    .font(FontId::monospace(11.5))
                                                    .color(theme.accent),
                                            );
                                        }
                                        ui.end_row();
                                        for row in &res.rows {
                                            for cell in row {
                                                match cell {
                                                    None => {
                                                        ui.label(
                                                            egui::RichText::new("NULL")
                                                                .italics()
                                                                .font(FontId::monospace(11.0))
                                                                .color(Color32::from_rgba_unmultiplied(
                                                                    theme.dim.r(),
                                                                    theme.dim.g(),
                                                                    theme.dim.b(),
                                                                    170,
                                                                )),
                                                        );
                                                    }
                                                    Some(val) => {
                                                        let preview = truncate_str(val, 80);
                                                        if ui
                                                            .add(
                                                                egui::Label::new(
                                                                    egui::RichText::new(preview)
                                                                        .font(FontId::monospace(
                                                                            11.5,
                                                                        ))
                                                                        .color(theme.text),
                                                                )
                                                                .sense(egui::Sense::click()),
                                                            )
                                                            .on_hover_text(format!(
                                                                "{val}\n(Click to copy)"
                                                            ))
                                                            .clicked()
                                                        {
                                                            ui.ctx().copy_text(val.clone());
                                                            app.status("Copied cell value".into());
                                                        }
                                                    }
                                                }
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_export_escapes_commas_and_quotes() {
        let res = QueryResult {
            columns: vec!["id".into(), "note".into()],
            rows: vec![
                vec![Some("1".into()), Some("hello, \"world\"".into())],
                vec![Some("2".into()), None],
            ],
            elapsed_ms: 2,
            message: None,
        };
        let csv = query_result_to_csv(&res);
        assert_eq!(csv, "id,note\n1,\"hello, \"\"world\"\"\"\n2,\n");
    }

    #[test]
    fn queries_real_temp_sqlite_db() {
        if !has_engine() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("oxide-sqlite-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let db = dir.join("sample.sqlite");
        let _ = std::fs::remove_file(&db);

        let r1 = execute_query(
            &db,
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
            false,
        );
        assert!(r1.is_ok(), "create table failed: {r1:?}");
        let r2 = execute_query(
            &db,
            "INSERT INTO users (id, name) VALUES (1, 'Ada'), (2, 'Grace');",
            false,
        );
        assert!(r2.is_ok(), "insert failed: {r2:?}");
        let schema = fetch_schema(&db).unwrap();
        assert_eq!(schema.tables.len(), 1);
        assert_eq!(schema.tables[0].name, "users");
        assert_eq!(schema.tables[0].columns.len(), 2);
        assert!(schema.tables[0].columns[0].is_pk);

        let q = execute_query(&db, "SELECT id, name FROM users ORDER BY id;", true).unwrap();
        assert_eq!(q.columns, vec!["id", "name"]);
        assert_eq!(q.rows.len(), 2);
        assert_eq!(q.rows[0][1].as_deref(), Some("Ada"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
