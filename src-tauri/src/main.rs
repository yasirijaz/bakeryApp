// No separate console host on Windows in release (avoids an extra “CMD” window tied to the GUI).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod google_drive;

use parking_lot::Mutex;
use rusqlite::backup::Backup;
use rusqlite::OpenFlags;
use rusqlite::OptionalExtension;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use tauri::Manager;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use url::Url;
use uuid::Uuid;

pub(crate) struct AppDb {
    db_path: PathBuf,
    backups_dir: PathBuf,
    images_dir: PathBuf,
    conn: Mutex<Connection>,
}

#[derive(Debug, Serialize)]
struct User {
    id: String,
    username: String,
    display_name: String,
    role: String,
    active: bool,
}

#[derive(Debug, Serialize, Clone)]
struct ProductVariant {
    id: String,
    product_id: String,
    /// Physical amount for this option (product `unit_type`; for `unit`, grams per piece).
    weight: Option<f64>,
    price: f64,
    cost: f64,
    stock: f64,
    low_stock: f64,
    barcode: Option<String>,
    sort_order: i64,
    active: bool,
}

#[derive(Debug, Serialize, Clone)]
struct Product {
    id: String,
    name: String,
    category: String,
    unit_type: String,
    /// Absolute path to a local image file (managed under app data).
    image_path: Option<String>,
    active: bool,
    /// Weight/price options (e.g. 0.5 lb, 1 lb, 2 lb for one cake product).
    variants: Vec<ProductVariant>,
}

#[derive(Debug, Serialize)]
struct RawMaterial {
    id: String,
    name: String,
    unit: String,
    cost_per_unit: f64,
    stock: f64,
    low_stock: f64,
    active: bool,
}

#[derive(Debug, Serialize)]
struct RecipeIngredient {
    material_id: String,
    material_name: String,
    unit: String,
    quantity: f64,
    cost_per_unit: f64,
}

#[derive(Debug, Serialize)]
struct Recipe {
    id: String,
    product_id: String,
    product_name: String,
    yield_qty: f64,
    ingredients: Vec<RecipeIngredient>,
}

#[derive(Debug, Serialize)]
struct Sale {
    id: String,
    invoice_no: String,
    created_at: String,
    subtotal: f64,
    discount: f64,
    total: f64,
    payment_method: String,
    cashier: String,
    customer_name: Option<String>,
    customer_phone: Option<String>,
    voided_at: Option<String>,
    void_reason: Option<String>,
    voided_by: Option<String>,
    items: Vec<SaleLine>,
}

#[derive(Debug, Serialize)]
struct SaleLine {
    product_id: String,
    product_variant_id: Option<String>,
    product_name: String,
    quantity: f64,
    unit_price: f64,
    discount: f64,
    line_total: f64,
}

#[derive(Debug, Serialize)]
struct InventoryMovement {
    id: String,
    item_type: String,
    item_id: String,
    item_name: String,
    direction: String,
    quantity: f64,
    reason: String,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct WasteEntry {
    id: String,
    item_type: String,
    item_id: String,
    item_name: String,
    quantity: f64,
    reason: String,
    cost_loss: f64,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct Expense {
    id: String,
    category: String,
    amount: f64,
    note: String,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct ProductionBatch {
    id: String,
    product_id: String,
    product_name: String,
    quantity: f64,
    total_cost: f64,
    notes: String,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct AppData {
    users: Vec<User>,
    products: Vec<Product>,
    raw_materials: Vec<RawMaterial>,
    recipes: Vec<Recipe>,
    recent_sales: Vec<Sale>,
    movements: Vec<InventoryMovement>,
    waste_entries: Vec<WasteEntry>,
    expenses: Vec<Expense>,
    production_batches: Vec<ProductionBatch>,
}

#[derive(Debug, Deserialize)]
struct LoginInput {
    username: String,
    password: String,
}

#[derive(Debug, Deserialize)]
struct CreateStaffInput {
    actor: ActorInput,
    username: String,
    display_name: String,
    password: String,
    /// `manager` or `salesman` (admin cannot be created here).
    role: String,
}

#[derive(Debug, Deserialize)]
struct UpdateUserInput {
    actor: ActorInput,
    id: String,
    display_name: String,
    /// For staff accounts: `manager` or `salesman`. Omit to keep the current role. Ignored for admins.
    role: Option<String>,
    /// New password, or empty / omitted to leave unchanged.
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeactivateUserInput {
    actor: ActorInput,
    id: String,
}

#[derive(Debug, Deserialize)]
struct ChangeOwnPasswordInput {
    actor: ActorInput,
    current_password: String,
    new_password: String,
}

#[derive(Debug, Deserialize)]
struct ActorInput {
    user_id: String,
    role: String,
}

#[derive(Debug, Deserialize)]
struct AppDataInput {
    actor: ActorInput,
}

#[derive(Debug, Deserialize)]
struct SaleInputItem {
    product_variant_id: String,
    quantity: f64,
    discount: f64,
}

#[derive(Debug, Deserialize)]
struct SaleInput {
    actor: ActorInput,
    items: Vec<SaleInputItem>,
    discount: f64,
    payment_method: String,
    customer_name: Option<String>,
    customer_phone: Option<String>,
    cashier: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VoidSaleInput {
    actor: ActorInput,
    sale_id: String,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProductionInput {
    actor: ActorInput,
    product_id: String,
    /// When omitted, stock is added to the first active variant (by sort order).
    product_variant_id: Option<String>,
    quantity: f64,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StockInInput {
    actor: ActorInput,
    item_type: String,
    item_id: String,
    quantity: f64,
    cost_per_unit: Option<f64>,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WasteInput {
    actor: ActorInput,
    item_type: String,
    item_id: String,
    quantity: f64,
    reason: String,
}

#[derive(Debug, Deserialize)]
struct ExpenseInput {
    actor: ActorInput,
    category: String,
    amount: f64,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProductVariantInput {
    id: Option<String>,
    weight: Option<f64>,
    price: f64,
    cost: f64,
    stock: f64,
    low_stock: f64,
    barcode: Option<String>,
    sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct ProductInput {
    actor: ActorInput,
    name: String,
    category: String,
    unit_type: String,
    variants: Vec<ProductVariantInput>,
}

#[derive(Debug, Deserialize)]
struct ProductUpdateInput {
    actor: ActorInput,
    id: String,
    name: String,
    category: String,
    unit_type: String,
    variants: Vec<ProductVariantInput>,
}

#[derive(Debug, Deserialize)]
struct RawMaterialInput {
    actor: ActorInput,
    name: String,
    unit: String,
    cost_per_unit: f64,
    stock: f64,
    low_stock: f64,
}

#[derive(Debug, Deserialize)]
struct RawMaterialUpdateInput {
    actor: ActorInput,
    id: String,
    name: String,
    unit: String,
    cost_per_unit: f64,
    stock: f64,
    low_stock: f64,
}

#[derive(Debug, Deserialize)]
struct DeleteInput {
    actor: ActorInput,
    id: String,
}

#[derive(Debug, Deserialize)]
struct SetProductImageInput {
    actor: ActorInput,
    product_id: String,
    /// Absolute path to a file chosen in the file dialog (or dropped path).
    source_path: String,
}

fn now() -> String {
    OffsetDateTime::now_utc().format(&Rfc3339).unwrap()
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn password_hash(password: &str) -> String {
    let digest = Sha256::digest(password.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn normalize_text(value: String, label: &str) -> Result<String, String> {
    let trimmed = value.trim().to_string();
    if trimmed.is_empty() {
        return Err(format!("{label} is required"));
    }
    Ok(trimmed)
}

fn require_roles(conn: &Connection, actor: &ActorInput, allowed: &[&str]) -> Result<User, String> {
    let user = conn
        .query_row(
            r#"
            SELECT id, username, display_name, role, active
            FROM users
            WHERE id = ?1 AND active = 1
            "#,
            params![actor.user_id],
            user_from_row,
        )
        .map_err(|_| "Login required".to_string())?;

    if user.role != actor.role {
        return Err("Session role mismatch. Please log in again.".into());
    }

    if !allowed.iter().any(|role| *role == user.role) {
        return Err("You do not have permission for this action".into());
    }

    Ok(user)
}

fn normalize_qty(value: f64, label: &str) -> Result<f64, String> {
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("{label} must be greater than zero"));
    }
    Ok((value * 1000.0).round() / 1000.0)
}

fn normalize_non_negative(value: f64, label: &str) -> Result<f64, String> {
    if !value.is_finite() || value < 0.0 {
        return Err(format!("{label} must be zero or greater"));
    }
    Ok((value * 1000.0).round() / 1000.0)
}

fn normalize_optional_item_weight(v: Option<f64>) -> Result<Option<f64>, String> {
    match v {
        None => Ok(None),
        Some(x) if !x.is_finite() => Err("Item weight must be a valid number".into()),
        Some(x) if x < 0.0 => Err("Item weight cannot be negative".into()),
        Some(x) if x <= f64::EPSILON => Ok(None),
        Some(x) => Ok(Some((x * 1000.0).round() / 1000.0)),
    }
}

impl AppDb {
    fn connect(app: &tauri::AppHandle) -> Result<Self, String> {
        let data_dir = app.path().app_data_dir().map_err(|err| err.to_string())?;
        fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
        let db_path = data_dir.join("bakery-pos.sqlite");
        let backups_dir = data_dir.join("backups");
        let images_dir = data_dir.join("product_images");
        fs::create_dir_all(&backups_dir).map_err(|err| err.to_string())?;
        fs::create_dir_all(&images_dir).map_err(|err| err.to_string())?;
        let conn = Connection::open(&db_path).map_err(|err| err.to_string())?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|err| err.to_string())?;
        migrate(&conn)?;
        seed(&conn)?;
        Ok(Self {
            db_path,
            backups_dir,
            images_dir,
            conn: Mutex::new(conn),
        })
    }

    fn backup_to_path(&self, dest: &Path) -> Result<(), String> {
        let g = self.conn.lock();
        let mut dest_conn = Connection::open(dest).map_err(|e| e.to_string())?;
        let backup = Backup::new(&*g, &mut dest_conn).map_err(|e| e.to_string())?;
        backup
            .run_to_completion(5, Duration::from_millis(200), None)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn get_kv(&self, key: &str) -> Result<Option<String>, String> {
        let c = self.conn.lock();
        let mut s = c
            .prepare("SELECT value FROM app_kv WHERE key = ?1")
            .map_err(|e| e.to_string())?;
        s.query_row([key], |row| row.get(0))
            .optional()
            .map_err(|e| e.to_string())
    }

    pub(crate) fn set_kv(&self, key: &str, value: &str) -> Result<(), String> {
        let c = self.conn.lock();
        c.execute(
            "INSERT INTO app_kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn remove_kv(&self, key: &str) -> Result<(), String> {
        let c = self.conn.lock();
        c.execute("DELETE FROM app_kv WHERE key = ?1", params![key])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn validate_sqlite_backup_file(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("The selected file does not exist or is not a file.".to_string());
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Not a valid SQLite file: {e}"))?;
    conn.query_row("SELECT 1 FROM users LIMIT 1", [], |_| Ok(()))
        .map_err(|_| {
            "This file does not look like a Bakery POS database (no users).".to_string()
        })?;
    Ok(())
}

/// Safe filename: `2026-04-25-143022`
pub(crate) fn backup_timestamp() -> String {
    let t = OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}-{:02}{:02}{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

const AUTO_BACKUP_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_BACKUP_FILES: usize = 20;

fn prune_old_backups(dir: &Path, keep: usize) -> Result<(), String> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "sqlite"))
        .filter_map(|p| {
            p.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .map(|t| (t, p))
        })
        .collect();
    files.sort_by_key(|(t, _)| *t);
    let to_remove = files.len().saturating_sub(keep);
    for (_, path) in files.into_iter().take(to_remove) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

/// Runs at startup: if the newest automatic backup in `backups/` is older than 24h, create one and trim old files.
fn maybe_run_auto_backup(db: &AppDb) -> Result<(), String> {
    let mut mtime: Option<std::time::SystemTime> = None;
    if let Ok(dir) = fs::read_dir(&db.backups_dir) {
        for e in dir.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.extension() != Some(std::ffi::OsStr::new("sqlite")) {
                continue;
            }
            if let Ok(meta) = p.metadata() {
                if let Ok(t) = meta.modified() {
                    mtime = Some(match mtime {
                        None => t,
                        Some(a) if t > a => t,
                        Some(a) => a,
                    });
                }
            }
        }
    }
    let need = match mtime {
        None => true,
        Some(t) => t.elapsed().map(|a| a > AUTO_BACKUP_MAX_AGE).unwrap_or(true),
    };
    if !need {
        return Ok(());
    }
    let dest = db
        .backups_dir
        .join(format!("bakery-pos-auto-{}.sqlite", backup_timestamp()));
    db.backup_to_path(&dest)?;
    prune_old_backups(&db.backups_dir, MAX_BACKUP_FILES)?;
    Ok(())
}

fn system_time_rfc3339(t: std::time::SystemTime) -> String {
    let d = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    if let Some(offset) = OffsetDateTime::UNIX_EPOCH.checked_add(time::Duration::new(
        d.as_secs() as i64,
        d.subsec_nanos() as i32,
    )) {
        return offset.format(&Rfc3339).unwrap_or_default();
    }
    String::new()
}

#[derive(Serialize)]
struct BackupPathsInfo {
    database_path: String,
    backups_folder: String,
}

#[derive(Serialize)]
struct BackupCreatedInfo {
    path: String,
    filename: String,
    bytes: u64,
}

#[derive(Serialize)]
struct BackupListItem {
    path: String,
    filename: String,
    bytes: u64,
    modified: String,
}

#[derive(Deserialize)]
struct RestorePathInput {
    actor: ActorInput,
    source_path: String,
}

#[derive(Deserialize)]
struct ExportBackupInput {
    actor: ActorInput,
    dest_path: String,
}

#[tauri::command]
fn get_backup_paths(
    input: AppDataInput,
    db: tauri::State<AppDb>,
) -> Result<BackupPathsInfo, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    drop(conn);
    Ok(BackupPathsInfo {
        database_path: db.db_path.to_string_lossy().into(),
        backups_folder: db.backups_dir.to_string_lossy().into(),
    })
}

#[tauri::command]
fn create_backup_file(
    input: AppDataInput,
    db: tauri::State<AppDb>,
) -> Result<BackupCreatedInfo, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    drop(conn);
    let filename = format!("bakery-pos-{}.sqlite", backup_timestamp());
    let dest = db.backups_dir.join(&filename);
    db.backup_to_path(&dest)?;
    let bytes = fs::metadata(&dest).map_err(|e| e.to_string())?.len();
    prune_old_backups(&db.backups_dir, MAX_BACKUP_FILES)?;
    Ok(BackupCreatedInfo {
        path: dest.to_string_lossy().into(),
        filename,
        bytes,
    })
}

#[tauri::command]
fn list_backup_files(
    input: AppDataInput,
    db: tauri::State<AppDb>,
) -> Result<Vec<BackupListItem>, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    drop(conn);
    let mut out = Vec::new();
    for e in fs::read_dir(&db.backups_dir).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let p = e.path();
        if p.extension() != Some(std::ffi::OsStr::new("sqlite")) {
            continue;
        }
        let meta = p.metadata().map_err(|e| e.to_string())?;
        let mod_time = meta.modified().map_err(|e| e.to_string())?;
        out.push(BackupListItem {
            path: p.to_string_lossy().into(),
            filename: p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("backup.sqlite")
                .to_string(),
            bytes: meta.len(),
            modified: system_time_rfc3339(mod_time),
        });
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    Ok(out)
}

#[tauri::command]
fn export_backup_to_path(
    input: ExportBackupInput,
    db: tauri::State<AppDb>,
) -> Result<BackupCreatedInfo, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    drop(conn);
    let dest = PathBuf::from(input.dest_path.trim());
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    db.backup_to_path(&dest)?;
    let filename = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("bakery-pos.sqlite")
        .to_string();
    let bytes = fs::metadata(&dest).map_err(|e| e.to_string())?.len();
    Ok(BackupCreatedInfo {
        path: dest.to_string_lossy().into(),
        filename,
        bytes,
    })
}

#[derive(Serialize)]
struct GoogleDriveStatus {
    connected: bool,
    auto_backup: bool,
    last_backup: Option<String>,
    has_client_in_env: bool,
    has_client_in_db: bool,
}

fn google_creds_in_env() -> bool {
    let id = std::env::var("BAKERY_GOOGLE_OAUTH_CLIENT_ID")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let sec = std::env::var("BAKERY_GOOGLE_OAUTH_CLIENT_SECRET")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    id && sec
}

#[tauri::command]
fn get_google_drive_status(
    input: AppDataInput,
    db: tauri::State<AppDb>,
) -> Result<GoogleDriveStatus, String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    let has_db_id = db
        .get_kv(google_drive::K_CLIENT_ID)
        .ok()
        .flatten()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let has_db_sec = db
        .get_kv(google_drive::K_CLIENT_SECRET)
        .ok()
        .flatten()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let connected = db
        .get_kv(google_drive::K_REFRESH)
        .ok()
        .flatten()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let auto = db
        .get_kv(google_drive::K_AUTO)
        .ok()
        .flatten()
        .map(|s| s == "1")
        .unwrap_or(false);
    let last = db
        .get_kv(google_drive::K_LAST_BACKUP)
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(GoogleDriveStatus {
        connected,
        auto_backup: auto,
        last_backup: last,
        has_client_in_env: google_creds_in_env(),
        has_client_in_db: has_db_id && has_db_sec,
    })
}

#[derive(Deserialize)]
struct GoogleOAuthCredsInput {
    actor: ActorInput,
    client_id: String,
    client_secret: String,
}

#[tauri::command]
fn set_google_oauth_client(
    input: GoogleOAuthCredsInput,
    db: tauri::State<AppDb>,
) -> Result<(), String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    if !google_creds_in_env() {
        if input.client_id.trim().is_empty() {
            db.remove_kv(google_drive::K_CLIENT_ID)?;
        } else {
            db.set_kv(google_drive::K_CLIENT_ID, input.client_id.trim())?;
        }
        if !input.client_secret.trim().is_empty() {
            db.set_kv(google_drive::K_CLIENT_SECRET, input.client_secret.trim())?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct GoogleDriveAutoInput {
    actor: ActorInput,
    enabled: bool,
}

#[tauri::command]
fn set_google_drive_auto(
    input: GoogleDriveAutoInput,
    db: tauri::State<AppDb>,
) -> Result<(), String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    db.set_kv(google_drive::K_AUTO, if input.enabled { "1" } else { "0" })?;
    Ok(())
}

#[tauri::command]
fn google_drive_connect(input: AppDataInput, db: tauri::State<AppDb>) -> Result<String, String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    let db_ref: &AppDb = &*db;
    google_drive::run_oauth_flow_sync(db_ref)
}

#[tauri::command]
fn google_drive_disconnect(input: AppDataInput, db: tauri::State<AppDb>) -> Result<(), String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    let _ = db.remove_kv(google_drive::K_REFRESH);
    let _ = db.set_kv(google_drive::K_AUTO, "0");
    let _ = db.remove_kv(google_drive::K_LAST_BACKUP);
    Ok(())
}

#[tauri::command]
fn google_drive_backup_now(
    app: tauri::AppHandle,
    input: AppDataInput,
    db: tauri::State<AppDb>,
) -> Result<String, String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    let name = google_drive::upload_db_backup(&*db, &app)?;
    Ok(name)
}

#[tauri::command]
fn restore_from_backup_path(
    input: RestorePathInput,
    db: tauri::State<AppDb>,
) -> Result<(), String> {
    {
        let conn = db.conn.lock();
        require_roles(&conn, &input.actor, &["admin"])?;
    }
    let source = PathBuf::from(input.source_path.trim());
    validate_sqlite_backup_file(&source)?;
    {
        let mut g = db.conn.lock();
        let mem = Connection::open(":memory:").map_err(|e| e.to_string())?;
        let old = std::mem::replace(&mut *g, mem);
        drop(old);
    }
    fs::copy(&source, &db.db_path).map_err(|e| e.to_string())?;
    {
        let mut g = db.conn.lock();
        let new_conn = Connection::open(&db.db_path).map_err(|e| e.to_string())?;
        new_conn
            .pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| e.to_string())?;
        migrate(&new_conn)?;
        seed(&new_conn)?;
        *g = new_conn;
    }
    Ok(())
}

fn migrate(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS products (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            category TEXT NOT NULL,
            unit_type TEXT NOT NULL,
            price REAL NOT NULL,
            cost REAL NOT NULL DEFAULT 0,
            stock REAL NOT NULL DEFAULT 0,
            low_stock REAL NOT NULL DEFAULT 0,
            barcode TEXT,
            active INTEGER NOT NULL DEFAULT 1
        );

        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            username TEXT NOT NULL UNIQUE,
            display_name TEXT NOT NULL,
            role TEXT NOT NULL CHECK(role IN ('admin', 'manager', 'salesman')),
            password_hash TEXT NOT NULL,
            active INTEGER NOT NULL DEFAULT 1
        );

        CREATE TABLE IF NOT EXISTS raw_materials (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            unit TEXT NOT NULL,
            cost_per_unit REAL NOT NULL DEFAULT 0,
            stock REAL NOT NULL DEFAULT 0,
            low_stock REAL NOT NULL DEFAULT 0,
            active INTEGER NOT NULL DEFAULT 1
        );

        CREATE TABLE IF NOT EXISTS recipes (
            id TEXT PRIMARY KEY,
            product_id TEXT NOT NULL UNIQUE,
            yield_qty REAL NOT NULL DEFAULT 1,
            FOREIGN KEY(product_id) REFERENCES products(id)
        );

        CREATE TABLE IF NOT EXISTS recipe_items (
            recipe_id TEXT NOT NULL,
            material_id TEXT NOT NULL,
            quantity REAL NOT NULL,
            PRIMARY KEY(recipe_id, material_id),
            FOREIGN KEY(recipe_id) REFERENCES recipes(id) ON DELETE CASCADE,
            FOREIGN KEY(material_id) REFERENCES raw_materials(id)
        );

        CREATE TABLE IF NOT EXISTS sales (
            id TEXT PRIMARY KEY,
            invoice_no TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL,
            subtotal REAL NOT NULL,
            discount REAL NOT NULL,
            total REAL NOT NULL,
            payment_method TEXT NOT NULL,
            cashier TEXT NOT NULL,
            customer_name TEXT,
            customer_phone TEXT
        );

        CREATE TABLE IF NOT EXISTS sale_items (
            id TEXT PRIMARY KEY,
            sale_id TEXT NOT NULL,
            product_id TEXT NOT NULL,
            product_name TEXT NOT NULL,
            quantity REAL NOT NULL,
            unit_price REAL NOT NULL,
            discount REAL NOT NULL,
            line_total REAL NOT NULL,
            FOREIGN KEY(sale_id) REFERENCES sales(id) ON DELETE CASCADE,
            FOREIGN KEY(product_id) REFERENCES products(id)
        );

        CREATE TABLE IF NOT EXISTS inventory_movements (
            id TEXT PRIMARY KEY,
            item_type TEXT NOT NULL,
            item_id TEXT NOT NULL,
            direction TEXT NOT NULL,
            quantity REAL NOT NULL,
            reason TEXT NOT NULL,
            reference_id TEXT,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS production_batches (
            id TEXT PRIMARY KEY,
            product_id TEXT NOT NULL,
            quantity REAL NOT NULL,
            total_cost REAL NOT NULL,
            notes TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            FOREIGN KEY(product_id) REFERENCES products(id)
        );

        CREATE TABLE IF NOT EXISTS waste_entries (
            id TEXT PRIMARY KEY,
            item_type TEXT NOT NULL,
            item_id TEXT NOT NULL,
            quantity REAL NOT NULL,
            reason TEXT NOT NULL,
            cost_loss REAL NOT NULL,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS expenses (
            id TEXT PRIMARY KEY,
            category TEXT NOT NULL,
            amount REAL NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_sales_created_at ON sales(created_at);
        CREATE INDEX IF NOT EXISTS idx_inventory_movements_created_at ON inventory_movements(created_at);

        CREATE TABLE IF NOT EXISTS app_kv (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        "#,
    )
    .map_err(|err| err.to_string())?;

    ensure_column(conn, "sales", "voided_at", "TEXT")?;
    ensure_column(conn, "sales", "void_reason", "TEXT")?;
    ensure_column(conn, "sales", "voided_by", "TEXT")?;
    ensure_column(
        conn,
        "raw_materials",
        "active",
        "INTEGER NOT NULL DEFAULT 1",
    )?;
    ensure_column(conn, "products", "image_path", "TEXT")?;
    ensure_column(conn, "products", "item_weight", "REAL")?;
    ensure_column(conn, "sale_items", "product_variant_id", "TEXT")?;
    ensure_column(conn, "sale_items", "product_variant_label", "TEXT")?;

    conn.execute(
        r#"
        CREATE TABLE IF NOT EXISTS product_variants (
            id TEXT PRIMARY KEY,
            product_id TEXT NOT NULL,
            weight REAL,
            price REAL NOT NULL,
            cost REAL NOT NULL DEFAULT 0,
            stock REAL NOT NULL DEFAULT 0,
            low_stock REAL NOT NULL DEFAULT 0,
            barcode TEXT,
            sort_order INTEGER NOT NULL DEFAULT 0,
            active INTEGER NOT NULL DEFAULT 1,
            FOREIGN KEY(product_id) REFERENCES products(id)
        )
        "#,
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn ensure_column(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|err| err.to_string())?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;

    if !columns.iter().any(|existing| existing == column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )
        .map_err(|err| err.to_string())?;
    }

    Ok(())
}

fn seed(conn: &Connection) -> Result<(), String> {
    let users = [
        ("u-admin", "admin", "Admin", "admin", "admin123"),
        ("u-manager", "manager", "Manager", "manager", "manager123"),
        ("u-salesman", "salesman", "Salesman", "salesman", "sales123"),
    ];

    for user in users {
        conn.execute(
            r#"
            INSERT OR IGNORE INTO users
                (id, username, display_name, role, password_hash)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
            params![user.0, user.1, user.2, user.3, password_hash(user.4)],
        )
        .map_err(|err| err.to_string())?;
    }

    let products = [
        (
            "p-chocolate-cake",
            "Chocolate Cake",
            "Cakes",
            "kg",
            1850.0,
            760.0,
            5.0,
            2.0,
            "CAKE-CHOCO",
        ),
        (
            "p-vanilla-cake",
            "Vanilla Cake",
            "Cakes",
            "kg",
            1650.0,
            680.0,
            4.0,
            2.0,
            "CAKE-VAN",
        ),
        (
            "p-cream-roll",
            "Cream Roll",
            "Pastries",
            "unit",
            140.0,
            62.0,
            36.0,
            10.0,
            "ROLL-CREAM",
        ),
        (
            "p-bread",
            "Milk Bread",
            "Bread",
            "unit",
            180.0,
            86.0,
            28.0,
            8.0,
            "BREAD-MILK",
        ),
        (
            "p-biscuits",
            "Butter Biscuits",
            "Biscuits",
            "kg",
            950.0,
            410.0,
            9.0,
            3.0,
            "BISC-BUTTER",
        ),
    ];

    for product in products {
        conn.execute(
            r#"
            INSERT OR IGNORE INTO products
                (id, name, category, unit_type, price, cost, stock, low_stock, barcode)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            "#,
            params![
                product.0, product.1, product.2, product.3, product.4, product.5, product.6,
                product.7, product.8
            ],
        )
        .map_err(|err| err.to_string())?;
    }

    let materials = [
        ("m-flour", "Flour", "kg", 165.0, 80.0, 20.0),
        ("m-sugar", "Sugar", "kg", 185.0, 45.0, 15.0),
        ("m-eggs", "Eggs", "unit", 32.0, 220.0, 60.0),
        ("m-cream", "Cream", "kg", 920.0, 12.0, 4.0),
        ("m-chocolate", "Chocolate", "kg", 1450.0, 10.0, 3.0),
        ("m-butter", "Butter", "kg", 1250.0, 11.0, 3.0),
        ("m-yeast", "Yeast", "kg", 900.0, 5.0, 1.0),
    ];

    for material in materials {
        conn.execute(
            r#"
            INSERT OR IGNORE INTO raw_materials
                (id, name, unit, cost_per_unit, stock, low_stock)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
            params![material.0, material.1, material.2, material.3, material.4, material.5],
        )
        .map_err(|err| err.to_string())?;
    }

    let recipes = [
        ("r-chocolate-cake", "p-chocolate-cake", 1.0),
        ("r-vanilla-cake", "p-vanilla-cake", 1.0),
        ("r-bread", "p-bread", 10.0),
        ("r-biscuits", "p-biscuits", 1.0),
    ];

    for recipe in recipes {
        conn.execute(
            "INSERT OR IGNORE INTO recipes (id, product_id, yield_qty) VALUES (?1, ?2, ?3)",
            params![recipe.0, recipe.1, recipe.2],
        )
        .map_err(|err| err.to_string())?;
    }

    let recipe_items = [
        ("r-chocolate-cake", "m-flour", 0.2),
        ("r-chocolate-cake", "m-eggs", 3.0),
        ("r-chocolate-cake", "m-sugar", 0.25),
        ("r-chocolate-cake", "m-cream", 0.2),
        ("r-chocolate-cake", "m-chocolate", 0.08),
        ("r-vanilla-cake", "m-flour", 0.22),
        ("r-vanilla-cake", "m-eggs", 3.0),
        ("r-vanilla-cake", "m-sugar", 0.22),
        ("r-vanilla-cake", "m-cream", 0.25),
        ("r-bread", "m-flour", 3.0),
        ("r-bread", "m-sugar", 0.4),
        ("r-bread", "m-butter", 0.25),
        ("r-bread", "m-yeast", 0.04),
        ("r-biscuits", "m-flour", 0.55),
        ("r-biscuits", "m-sugar", 0.18),
        ("r-biscuits", "m-butter", 0.22),
    ];

    for item in recipe_items {
        conn.execute(
            "INSERT OR IGNORE INTO recipe_items (recipe_id, material_id, quantity) VALUES (?1, ?2, ?3)",
            params![item.0, item.1, item.2],
        )
        .map_err(|err| err.to_string())?;
    }

    backfill_product_variants(conn)?;
    Ok(())
}

fn product_variant_from_row(row: &rusqlite::Row) -> rusqlite::Result<ProductVariant> {
    Ok(ProductVariant {
        id: row.get(0)?,
        product_id: row.get(1)?,
        weight: row.get::<_, Option<f64>>(2)?,
        price: row.get(3)?,
        cost: row.get(4)?,
        stock: row.get(5)?,
        low_stock: row.get(6)?,
        barcode: row.get::<_, Option<String>>(7)?,
        sort_order: row.get::<_, i64>(8)?,
        active: row.get::<_, i64>(9)? == 1,
    })
}

fn list_variants_for_product(
    conn: &Connection,
    product_id: &str,
    only_active: bool,
) -> Result<Vec<ProductVariant>, String> {
    let sql = if only_active {
        "SELECT id, product_id, weight, price, cost, stock, low_stock, barcode, sort_order, active FROM product_variants WHERE product_id = ?1 AND active = 1 ORDER BY sort_order, rowid"
    } else {
        "SELECT id, product_id, weight, price, cost, stock, low_stock, barcode, sort_order, active FROM product_variants WHERE product_id = ?1 ORDER BY sort_order, rowid"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![product_id], product_variant_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

fn load_product(
    conn: &Connection,
    product_id: &str,
    variants_active_only: bool,
) -> Result<Product, String> {
    let (id, name, category, unit_type, image_path, active) = conn
        .query_row(
            "SELECT id, name, category, unit_type, image_path, active FROM products WHERE id = ?1 AND active = 1",
            params![product_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)? == 1,
                ))
            },
        )
        .map_err(|_| "Product not found".to_string())?;
    let variants = list_variants_for_product(conn, &id, variants_active_only)?;
    Ok(Product {
        id,
        name,
        category,
        unit_type,
        image_path,
        active,
        variants,
    })
}

fn line_label_for_variant(unit_type: &str, weight: Option<f64>, product_name: &str) -> String {
    let cap = weight_caption(unit_type, weight);
    if cap.is_empty() {
        return product_name.to_string();
    }
    format!("{product_name} — {cap}")
}

fn weight_caption(unit_type: &str, weight: Option<f64>) -> String {
    let w = match weight {
        Some(x) if x > 0.0 => x,
        _ => return String::new(),
    };
    match unit_type {
        "unit" | "g" => format!("{w:.0} g"),
        "kg" => format!("{w} kg"),
        "lb" => format!("{w} lb"),
        o => format!("{w} {o}"),
    }
}

fn find_variant_for_sale(
    conn: &Connection,
    variant_id: &str,
) -> Result<(String, String, String, ProductVariant), String> {
    let v: ProductVariant = conn
        .query_row(
            r#"
            SELECT id, product_id, weight, price, cost, stock, low_stock, barcode, sort_order, active
            FROM product_variants
            WHERE id = ?1 AND active = 1
            "#,
            params![variant_id],
            product_variant_from_row,
        )
        .map_err(|_| "Product size/weight option not found or inactive".to_string())?;
    let (pname, punit, pid): (String, String, String) = conn
        .query_row(
            "SELECT name, unit_type, id FROM products WHERE id = ?1 AND active = 1",
            params![v.product_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| "Product not found".to_string())?;
    debug_assert_eq!(pid, v.product_id);
    Ok((pname, punit, v.product_id.clone(), v))
}

/// One-time: copy product row price/stock into `product_variants` when the table is empty.
fn backfill_product_variants(conn: &Connection) -> Result<(), String> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM product_variants", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if count > 0 {
        return Ok(());
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, item_weight, price, cost, stock, low_stock, barcode FROM products WHERE active = 1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<f64>>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (product_id, weight, price, cost, stock, low_stock, barcode) in rows {
        let vid = new_id();
        conn.execute(
            r#"
            INSERT INTO product_variants
                (id, product_id, weight, price, cost, stock, low_stock, barcode, sort_order, active)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 1)
            "#,
            params![vid, product_id, weight, price, cost, stock, low_stock, barcode],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn get_app_data(input: AppDataInput, db: tauri::State<AppDb>) -> Result<AppData, String> {
    let conn = db.conn.lock();
    let user = require_roles(&conn, &input.actor, &["admin", "manager", "salesman"])?;
    if user.role == "salesman" {
        return Ok(AppData {
            users: Vec::new(),
            products: list_products(&conn)?,
            raw_materials: Vec::new(),
            recipes: Vec::new(),
            recent_sales: Vec::new(),
            movements: Vec::new(),
            waste_entries: Vec::new(),
            expenses: Vec::new(),
            production_batches: Vec::new(),
        });
    }

    Ok(AppData {
        users: list_users(&conn)?,
        products: list_products(&conn)?,
        raw_materials: list_raw_materials(&conn)?,
        recipes: list_recipes(&conn)?,
        recent_sales: list_recent_sales(&conn)?,
        movements: list_movements(&conn)?,
        waste_entries: list_waste_entries(&conn)?,
        expenses: list_expenses(&conn)?,
        production_batches: list_production_batches(&conn)?,
    })
}

#[tauri::command]
fn login(input: LoginInput, db: tauri::State<AppDb>) -> Result<User, String> {
    let username = input.username.trim().to_lowercase();
    if username.is_empty() || input.password.is_empty() {
        return Err("Username and password are required".into());
    }

    let conn = db.conn.lock();
    let user = conn
        .query_row(
            r#"
            SELECT id, username, display_name, role, active
            FROM users
            WHERE lower(username) = ?1 AND password_hash = ?2 AND active = 1
            "#,
            params![username, password_hash(&input.password)],
            user_from_row,
        )
        .map_err(|_| "Invalid username or password".to_string())?;

    Ok(user)
}

#[tauri::command]
fn create_staff(input: CreateStaffInput, db: tauri::State<AppDb>) -> Result<User, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;

    let role = input.role.trim().to_lowercase();
    if role != "manager" && role != "salesman" {
        return Err("Staff role must be manager or salesman".into());
    }

    let username = input.username.trim().to_lowercase();
    if username.is_empty() {
        return Err("Username is required".into());
    }
    if input.password.is_empty() {
        return Err("Password is required".into());
    }
    if input.password.len() < 4 {
        return Err("Password must be at least 4 characters".into());
    }
    let display_name = normalize_text(input.display_name, "Display name")?;

    let existing: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM users WHERE lower(username) = ?1",
            params![username],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if existing > 0 {
        return Err("That username is already in use".into());
    }

    let id = new_id();
    let hash = password_hash(&input.password);
    conn.execute(
        r#"
        INSERT INTO users (id, username, display_name, role, password_hash, active)
        VALUES (?1, ?2, ?3, ?4, ?5, 1)
        "#,
        params![id, username, display_name, role, hash],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        r#"
        SELECT id, username, display_name, role, active
        FROM users
        WHERE id = ?1
        "#,
        params![id],
        user_from_row,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_user(input: UpdateUserInput, db: tauri::State<AppDb>) -> Result<User, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;

    let id = normalize_text(input.id, "User id")?;
    let display_name = normalize_text(input.display_name, "Display name")?;

    let target: User = conn
        .query_row(
            "SELECT id, username, display_name, role, active FROM users WHERE id = ?1 AND active = 1",
            params![id],
            user_from_row,
        )
        .map_err(|_| "User not found or inactive".to_string())?;

    let new_role = if target.role == "admin" {
        if let Some(ref r) = input.role {
            let rr = r.trim().to_lowercase();
            if !rr.is_empty() && rr != "admin" {
                return Err(
                    "An admin’s role cannot be changed here. Create a second admin first if you need to transfer access."
                        .into(),
                );
            }
        }
        "admin".to_string()
    } else if let Some(ref r) = input.role {
        let rr = r.trim().to_lowercase();
        if rr.is_empty() {
            target.role.clone()
        } else if rr == "manager" || rr == "salesman" {
            rr
        } else {
            return Err("Role must be manager or salesman for staff accounts".into());
        }
    } else {
        target.role.clone()
    };

    let new_pw: Option<String> = input
        .password
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref pw) = new_pw {
        if pw.len() < 4 {
            return Err("Password must be at least 4 characters".into());
        }
        conn.execute(
            "UPDATE users SET display_name = ?1, role = ?2, password_hash = ?3 WHERE id = ?4",
            params![display_name, new_role, password_hash(pw), id],
        )
        .map_err(|e| e.to_string())?;
    } else {
        conn.execute(
            "UPDATE users SET display_name = ?1, role = ?2 WHERE id = ?3",
            params![display_name, new_role, id],
        )
        .map_err(|e| e.to_string())?;
    }

    conn.query_row(
        r#"
        SELECT id, username, display_name, role, active
        FROM users
        WHERE id = ?1
        "#,
        params![id],
        user_from_row,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn deactivate_user(input: DeactivateUserInput, db: tauri::State<AppDb>) -> Result<(), String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    let id = normalize_text(input.id, "User id")?;
    if id == input.actor.user_id {
        return Err("You cannot deactivate your own account".into());
    }

    let target_role: String = conn
        .query_row(
            "SELECT role FROM users WHERE id = ?1 AND active = 1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|_| "User not found or already inactive".to_string())?;
    if target_role == "admin" {
        let admin_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM users WHERE active = 1 AND role = 'admin'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if admin_count <= 1 {
            return Err("Cannot remove the only active admin".into());
        }
    }

    let n = conn
        .execute(
            "UPDATE users SET active = 0 WHERE id = ?1 AND active = 1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("User not found".into());
    }
    Ok(())
}

#[tauri::command]
fn change_own_password(
    input: ChangeOwnPasswordInput,
    db: tauri::State<AppDb>,
) -> Result<(), String> {
    let conn = db.conn.lock();
    let user = require_roles(&conn, &input.actor, &["admin", "manager", "salesman"])?;
    if user.id != input.actor.user_id {
        return Err("Session mismatch. Please sign in again.".into());
    }
    if input.new_password.len() < 4 {
        return Err("New password must be at least 4 characters".into());
    }
    if input.new_password == input.current_password {
        return Err("New password must be different from the current one".into());
    }
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM users WHERE id = ?1 AND password_hash = ?2 AND active = 1",
            params![user.id, password_hash(&input.current_password)],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if ok == 0 {
        return Err("Current password is incorrect".into());
    }
    conn.execute(
        "UPDATE users SET password_hash = ?1 WHERE id = ?2",
        params![password_hash(&input.new_password), user.id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn create_product(input: ProductInput, db: tauri::State<AppDb>) -> Result<Product, String> {
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;

    if input.variants.is_empty() {
        return Err("Add at least one size/weight option (variant) for this product".into());
    }

    let name = normalize_text(input.name, "Product name")?;
    let category = normalize_text(input.category, "Category")?;
    let unit_type = normalize_text(input.unit_type, "Unit type")?;
    let product_id = new_id();
    let now_ts = now();

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute(
        r#"
        INSERT INTO products
            (id, name, category, unit_type, price, cost, stock, low_stock, barcode, image_path, item_weight, active)
        VALUES (?1, ?2, ?3, ?4, 0, 0, 0, 0, NULL, NULL, NULL, 1)
        "#,
        params![product_id, name, category, unit_type],
    )
    .map_err(|err| err.to_string())?;

    for (i, v) in input.variants.iter().enumerate() {
        let price = normalize_qty(v.price, "Variant price")?;
        let cost = normalize_non_negative(v.cost, "Variant cost")?;
        let stock = normalize_non_negative(v.stock, "Variant stock")?;
        let low_stock = normalize_non_negative(v.low_stock, "Variant low stock")?;
        let weight = normalize_optional_item_weight(v.weight)?;
        let barcode = v.barcode.as_ref().and_then(|s| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        });
        let sort_order = v.sort_order.unwrap_or(i as i32) as i64;
        let vid = new_id();
        tx.execute(
            r#"
            INSERT INTO product_variants
                (id, product_id, weight, price, cost, stock, low_stock, barcode, sort_order, active)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)
            "#,
            params![vid, product_id, weight, price, cost, stock, low_stock, barcode, sort_order],
        )
        .map_err(|err| err.to_string())?;

        if stock > 0.0 {
            tx.execute(
                r#"
                INSERT INTO inventory_movements
                    (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
                VALUES (?1, 'product_variant', ?2, 'in', ?3, 'new product opening stock', NULL, ?4)
                "#,
                params![new_id(), vid, stock, now_ts],
            )
            .map_err(|err| err.to_string())?;
        }
    }

    tx.commit().map_err(|err| err.to_string())?;
    load_product(&conn, &product_id, true)
}

#[tauri::command]
fn update_product(input: ProductUpdateInput, db: tauri::State<AppDb>) -> Result<Product, String> {
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;

    if input.variants.is_empty() {
        return Err("Keep at least one size/weight option for this product".into());
    }

    let id = normalize_text(input.id, "Product id")?;
    let name = normalize_text(input.name, "Product name")?;
    let category = normalize_text(input.category, "Category")?;
    let unit_type = normalize_text(input.unit_type, "Unit type")?;
    let now_ts = now();

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let changed = tx
        .execute(
            "UPDATE products SET name = ?1, category = ?2, unit_type = ?3 WHERE id = ?4 AND active = 1",
            params![name, category, unit_type, id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("Product not found".into());
    }

    let before = list_variants_for_product(&tx, &id, false)?;
    let before_stock: std::collections::HashMap<String, f64> =
        before.iter().map(|v| (v.id.clone(), v.stock)).collect();

    let mut keep_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (i, v) in input.variants.iter().enumerate() {
        let price = normalize_qty(v.price, "Variant price")?;
        let cost = normalize_non_negative(v.cost, "Variant cost")?;
        let stock = normalize_non_negative(v.stock, "Variant stock")?;
        let low_stock = normalize_non_negative(v.low_stock, "Variant low stock")?;
        let weight = normalize_optional_item_weight(v.weight)?;
        let barcode = v.barcode.as_ref().and_then(|s| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        });
        let sort_order = v.sort_order.unwrap_or(i as i32) as i64;

        if let Some(ref vid) = v.id {
            let vid = normalize_text(vid.clone(), "Variant id")?;
            if before.iter().any(|b| b.id == vid) {
                tx.execute(
                    r#"
                    UPDATE product_variants
                    SET weight = ?1, price = ?2, cost = ?3, stock = ?4, low_stock = ?5,
                        barcode = ?6, sort_order = ?7, active = 1
                    WHERE id = ?8 AND product_id = ?9
                    "#,
                    params![weight, price, cost, stock, low_stock, barcode, sort_order, vid, id],
                )
                .map_err(|e| e.to_string())?;

                if let Some(prev) = before_stock.get(&vid) {
                    let delta = stock - *prev;
                    if delta.abs() > f64::EPSILON {
                        tx.execute(
                            r#"
                            INSERT INTO inventory_movements
                                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
                            VALUES (?1, 'product_variant', ?2, ?3, ?4, 'product edit stock adjustment', NULL, ?5)
                            "#,
                            params![
                                new_id(),
                                &vid,
                                if delta > 0.0 { "in" } else { "out" },
                                delta.abs(),
                                now_ts
                            ],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
                keep_ids.insert(vid);
                continue;
            }
        }
        let nvid = new_id();
        tx.execute(
            r#"
            INSERT INTO product_variants
                (id, product_id, weight, price, cost, stock, low_stock, barcode, sort_order, active)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)
            "#,
            params![nvid, id, weight, price, cost, stock, low_stock, barcode, sort_order],
        )
        .map_err(|e| e.to_string())?;
        if stock > 0.0 {
            tx.execute(
                r#"
                INSERT INTO inventory_movements
                    (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
                VALUES (?1, 'product_variant', ?2, 'in', ?3, 'new variant opening stock', NULL, ?4)
                "#,
                params![new_id(), nvid, stock, now_ts],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    for v in &before {
        if !keep_ids.contains(&v.id) {
            tx.execute(
                "UPDATE product_variants SET active = 0 WHERE id = ?1 AND product_id = ?2",
                params![v.id, id],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    load_product(&conn, &id, true)
}

/// Resolves a path from the file dialog: plain path, or `file://` URL (some platforms).
fn path_from_user_file_input(src: &str) -> Result<PathBuf, String> {
    let t = src.trim();
    if t.is_empty() {
        return Err("Image path is required".into());
    }
    if t.len() >= 5 && t.as_bytes()[0..5].eq_ignore_ascii_case(b"file:") {
        let u = Url::parse(t).map_err(|e| e.to_string())?;
        u.to_file_path()
            .map_err(|_| "Could not resolve file URL to a local path".into())
    } else {
        Ok(PathBuf::from(t))
    }
}

fn product_image_extension(src: &Path) -> String {
    const ALLOWED: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp"];
    src.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .filter(|e| ALLOWED.iter().any(|a| *a == e.as_str()))
        .unwrap_or_else(|| "jpg".to_string())
}

#[tauri::command]
fn set_product_image(
    input: SetProductImageInput,
    db: tauri::State<AppDb>,
) -> Result<Product, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    let product_id = normalize_text(input.product_id, "Product id")?;
    let src = path_from_user_file_input(&input.source_path)?;
    if !src.is_file() {
        return Err("Could not read the image file.".into());
    }
    let previous = get_product_for_update(&conn, &product_id)?;
    let ext = product_image_extension(&src);
    let dest = db.images_dir.join(format!("{product_id}.{ext}"));
    fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    // Store a normal path string (avoid `\\?\` extended paths from canonicalize — they break asset protocol scope).
    let abs: String = dest.to_string_lossy().into_owned();
    let rows = conn
        .execute(
            "UPDATE products SET image_path = ?1 WHERE id = ?2 AND active = 1",
            params![&abs, product_id],
        )
        .map_err(|e| e.to_string())?;
    if rows == 0 {
        let _ = fs::remove_file(&dest);
        return Err("Product not found".into());
    }
    if let Some(old) = previous.image_path {
        if old != abs {
            let old_path = Path::new(&old);
            if old_path.is_file() {
                let _ = fs::remove_file(old_path);
            }
        }
    }
    get_product_for_update(&conn, &product_id)
}

#[tauri::command]
fn clear_product_image(input: DeleteInput, db: tauri::State<AppDb>) -> Result<Product, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    let id = normalize_text(input.id, "Product id")?;
    let previous = get_product_for_update(&conn, &id)?;
    conn.execute(
        "UPDATE products SET image_path = NULL WHERE id = ?1 AND active = 1",
        params![id],
    )
    .map_err(|e| e.to_string())?;
    if let Some(path) = previous.image_path {
        if Path::new(&path).is_file() {
            let _ = fs::remove_file(path);
        }
    }
    get_product_for_update(&conn, &id)
}

#[tauri::command]
fn delete_product(input: DeleteInput, db: tauri::State<AppDb>) -> Result<(), String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    let id = normalize_text(input.id, "Product id")?;
    let image = get_product_for_update(&conn, &id)?.image_path;
    conn.execute(
        "UPDATE product_variants SET active = 0 WHERE product_id = ?1",
        params![&id],
    )
    .map_err(|err| err.to_string())?;
    let changed = conn
        .execute(
            "UPDATE products SET active = 0 WHERE id = ?1 AND active = 1",
            params![id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("Product not found".into());
    }
    if let Some(path) = image {
        if Path::new(&path).is_file() {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

#[tauri::command]
fn create_raw_material(
    input: RawMaterialInput,
    db: tauri::State<AppDb>,
) -> Result<RawMaterial, String> {
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;

    let material = RawMaterial {
        id: new_id(),
        name: normalize_text(input.name, "Raw material name")?,
        unit: normalize_text(input.unit, "Unit")?,
        cost_per_unit: normalize_non_negative(input.cost_per_unit, "Cost per unit")?,
        stock: normalize_non_negative(input.stock, "Stock")?,
        low_stock: normalize_non_negative(input.low_stock, "Low stock alert")?,
        active: true,
    };

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute(
        r#"
        INSERT INTO raw_materials
            (id, name, unit, cost_per_unit, stock, low_stock, active)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
        "#,
        params![
            material.id,
            material.name,
            material.unit,
            material.cost_per_unit,
            material.stock,
            material.low_stock
        ],
    )
    .map_err(|err| err.to_string())?;

    if material.stock > 0.0 {
        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'raw_material', ?2, 'in', ?3, 'new raw material opening stock', NULL, ?4)
            "#,
            params![new_id(), material.id, material.stock, now()],
        )
        .map_err(|err| err.to_string())?;
    }

    tx.commit().map_err(|err| err.to_string())?;
    Ok(material)
}

#[tauri::command]
fn update_raw_material(
    input: RawMaterialUpdateInput,
    db: tauri::State<AppDb>,
) -> Result<RawMaterial, String> {
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;

    let material = RawMaterial {
        id: normalize_text(input.id, "Raw material id")?,
        name: normalize_text(input.name, "Raw material name")?,
        unit: normalize_text(input.unit, "Unit")?,
        cost_per_unit: normalize_non_negative(input.cost_per_unit, "Cost per unit")?,
        stock: normalize_non_negative(input.stock, "Stock")?,
        low_stock: normalize_non_negative(input.low_stock, "Low stock alert")?,
        active: true,
    };

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let previous_stock: f64 = tx
        .query_row(
            "SELECT stock FROM raw_materials WHERE id = ?1 AND active = 1",
            params![material.id],
            |row| row.get(0),
        )
        .map_err(|_| "Raw material not found".to_string())?;

    tx.execute(
        r#"
        UPDATE raw_materials
        SET name = ?1, unit = ?2, cost_per_unit = ?3, stock = ?4, low_stock = ?5
        WHERE id = ?6 AND active = 1
        "#,
        params![
            material.name,
            material.unit,
            material.cost_per_unit,
            material.stock,
            material.low_stock,
            material.id
        ],
    )
    .map_err(|err| err.to_string())?;

    let delta = material.stock - previous_stock;
    if delta.abs() > f64::EPSILON {
        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'raw_material', ?2, ?3, ?4, 'raw material edit stock adjustment', NULL, ?5)
            "#,
            params![
                new_id(),
                material.id,
                if delta > 0.0 { "in" } else { "out" },
                delta.abs(),
                now()
            ],
        )
        .map_err(|err| err.to_string())?;
    }

    tx.commit().map_err(|err| err.to_string())?;
    Ok(material)
}

#[tauri::command]
fn delete_raw_material(input: DeleteInput, db: tauri::State<AppDb>) -> Result<(), String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;
    let changed = conn
        .execute(
            "UPDATE raw_materials SET active = 0 WHERE id = ?1 AND active = 1",
            params![input.id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("Raw material not found".into());
    }
    Ok(())
}

#[tauri::command]
fn create_sale(input: SaleInput, db: tauri::State<AppDb>) -> Result<Sale, String> {
    if input.items.is_empty() {
        return Err("Add at least one item before checkout".into());
    }

    let mut conn = db.conn.lock();
    let user = require_roles(&conn, &input.actor, &["admin", "manager", "salesman"])?;
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let sale_id = new_id();
    let created_at = now();
    let invoice_no = next_invoice_no(&tx)?;
    let cashier = input.cashier.unwrap_or(user.display_name);
    let discount = input.discount.max(0.0);
    let mut subtotal = 0.0;
    let mut sale_lines = Vec::new();
    let mut line_drafts = Vec::new();

    for item in input.items {
        let quantity = normalize_qty(item.quantity, "Sale quantity")?;
        let (pname, punit, product_id, variant) =
            find_variant_for_sale(&*tx, &item.product_variant_id)?;
        if variant.stock + f64::EPSILON < quantity {
            return Err(format!(
                "Not enough stock for {}. Available: {} in this size",
                pname, variant.stock
            ));
        }
        let line_discount = item.discount.max(0.0);
        let gross = variant.price * quantity;
        let line_total = (gross - line_discount).max(0.0);
        subtotal += line_total;
        let display_name = line_label_for_variant(&punit, variant.weight, &pname);
        line_drafts.push((
            variant,
            product_id,
            punit,
            display_name,
            quantity,
            line_discount,
            line_total,
        ));
    }

    let total = (subtotal - discount).max(0.0);
    tx.execute(
        r#"
        INSERT INTO sales
            (id, invoice_no, created_at, subtotal, discount, total, payment_method, cashier, customer_name, customer_phone)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        "#,
        params![
            sale_id,
            invoice_no,
            created_at,
            subtotal,
            discount,
            total,
            input.payment_method,
            cashier,
            input.customer_name,
            input.customer_phone
        ],
    )
    .map_err(|err| err.to_string())?;

    for (variant, product_id, punit, display_name, quantity, line_discount, line_total) in
        line_drafts
    {
        let vlabel = weight_caption(&punit, variant.weight);
        tx.execute(
            "UPDATE product_variants SET stock = stock - ?1 WHERE id = ?2",
            params![quantity, variant.id],
        )
        .map_err(|err| err.to_string())?;

        tx.execute(
            r#"
            INSERT INTO sale_items
                (id, sale_id, product_id, product_variant_id, product_variant_label, product_name, quantity, unit_price, discount, line_total)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            "#,
            params![
                new_id(),
                sale_id,
                product_id,
                variant.id,
                vlabel,
                display_name,
                quantity,
                variant.price,
                line_discount,
                line_total
            ],
        )
        .map_err(|err| err.to_string())?;

        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'product_variant', ?2, 'out', ?3, 'sale', ?4, ?5)
            "#,
            params![new_id(), variant.id, quantity, sale_id, created_at],
        )
        .map_err(|err| err.to_string())?;

        sale_lines.push(SaleLine {
            product_id,
            product_variant_id: Some(variant.id),
            product_name: display_name,
            quantity,
            unit_price: variant.price,
            discount: line_discount,
            line_total,
        });
    }

    tx.commit().map_err(|err| err.to_string())?;

    Ok(Sale {
        id: sale_id,
        invoice_no,
        created_at,
        subtotal,
        discount,
        total,
        payment_method: input.payment_method,
        cashier,
        customer_name: input.customer_name,
        customer_phone: input.customer_phone,
        voided_at: None,
        void_reason: None,
        voided_by: None,
        items: sale_lines,
    })
}

#[tauri::command]
fn void_sale(input: VoidSaleInput, db: tauri::State<AppDb>) -> Result<Sale, String> {
    let reason_trim = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let mut conn = db.conn.lock();
    let user = require_roles(&conn, &input.actor, &["admin", "manager"])?;
    let void_at = now();
    let void_by = user.display_name.clone();
    {
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let voided: Option<String> = match tx
            .query_row(
                "SELECT voided_at FROM sales WHERE id = ?1",
                params![input.sale_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
        {
            None => return Err("Invoice not found".into()),
            Some(ats) => ats,
        };
        if voided.is_some() {
            return Err("This invoice is already voided".into());
        }
        let lines: Vec<(String, Option<String>, f64)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT product_id, product_variant_id, quantity FROM sale_items WHERE sale_id = ?1",
                )
                .map_err(|e| e.to_string())?;
            let v: Vec<(String, Option<String>, f64)> = stmt
                .query_map(params![input.sale_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, f64>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?;
            v
        };
        if lines.is_empty() {
            return Err("Invoice has no line items".into());
        }
        for (product_id, product_variant_id, quantity) in &lines {
            if let Some(vid) = product_variant_id
                .as_ref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                let changed = tx
                    .execute(
                        "UPDATE product_variants SET stock = stock + ?1 WHERE id = ?2",
                        params![quantity, vid],
                    )
                    .map_err(|e| e.to_string())?;
                if changed == 0 {
                    return Err(format!(
                        "Product variant {vid} is missing; cannot void this invoice safely"
                    ));
                }
                tx.execute(
                    r#"
                    INSERT INTO inventory_movements
                        (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
                    VALUES (?1, 'product_variant', ?2, 'in', ?3, 'invoice void', ?4, ?5)
                    "#,
                    params![new_id(), vid, quantity, input.sale_id, void_at],
                )
                .map_err(|e| e.to_string())?;
            } else {
                let changed = tx
                    .execute(
                        "UPDATE products SET stock = stock + ?1 WHERE id = ?2",
                        params![quantity, product_id],
                    )
                    .map_err(|e| e.to_string())?;
                if changed == 0 {
                    return Err(format!(
                        "Product {product_id} is missing; cannot void this invoice safely"
                    ));
                }
                tx.execute(
                    r#"
                    INSERT INTO inventory_movements
                        (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
                    VALUES (?1, 'product', ?2, 'in', ?3, 'invoice void', ?4, ?5)
                    "#,
                    params![new_id(), product_id, quantity, input.sale_id, void_at],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        let n = tx
            .execute(
                "UPDATE sales SET voided_at = ?1, void_reason = ?2, voided_by = ?3 WHERE id = ?4 AND voided_at IS NULL",
                params![
                    void_at,
                    reason_trim,
                    void_by,
                    input.sale_id
                ],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Could not void invoice (already voided or not found)".into());
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    load_sale_by_id(&conn, &input.sale_id)
}

fn load_sale_by_id(conn: &Connection, sale_id: &str) -> Result<Sale, String> {
    let row = conn
        .query_row(
            r#"
            SELECT id, invoice_no, created_at, subtotal, discount, total, payment_method, cashier, customer_name, customer_phone,
                   voided_at, void_reason, voided_by
            FROM sales
            WHERE id = ?1
            "#,
            params![sale_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, f64>(4)?,
                    row.get::<_, f64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, Option<String>>(11)?,
                    row.get::<_, Option<String>>(12)?,
                ))
            },
        )
        .map_err(|_| "Invoice not found".to_string())?;
    let items = list_sale_items(conn, sale_id)?;
    Ok(Sale {
        id: row.0,
        invoice_no: row.1,
        created_at: row.2,
        subtotal: row.3,
        discount: row.4,
        total: row.5,
        payment_method: row.6,
        cashier: row.7,
        customer_name: row.8,
        customer_phone: row.9,
        voided_at: row.10,
        void_reason: row.11,
        voided_by: row.12,
        items,
    })
}

#[tauri::command]
fn produce_batch(
    input: ProductionInput,
    db: tauri::State<AppDb>,
) -> Result<ProductionBatch, String> {
    let quantity = normalize_qty(input.quantity, "Production quantity")?;
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let recipe = get_recipe_for_product(&tx, &input.product_id)?;
    let product_name: String = tx
        .query_row(
            "SELECT name FROM products WHERE id = ?1",
            params![input.product_id],
            |row| row.get(0),
        )
        .map_err(|_| "Product not found".to_string())?;

    let multiplier = quantity / recipe.yield_qty;
    let mut total_cost = 0.0;
    let created_at = now();
    let batch_id = new_id();

    let variant_id: String = if let Some(ref v) = input.product_variant_id {
        let x = normalize_text(v.clone(), "Product variant id")?;
        let pid: String = tx
            .query_row(
                "SELECT product_id FROM product_variants WHERE id = ?1 AND active = 1",
                params![x],
                |r| r.get(0),
            )
            .map_err(|_| "Product size/weight not found or inactive".to_string())?;
        if pid != input.product_id {
            return Err("That size/weight does not belong to the selected product".into());
        }
        x
    } else {
        tx.query_row(
            "SELECT id FROM product_variants WHERE product_id = ?1 AND active = 1 ORDER BY sort_order, rowid LIMIT 1",
            params![input.product_id],
            |r| r.get(0),
        )
        .map_err(|_| "No active size/weight for this product — add variants in admin".to_string())?
    };

    for ingredient in recipe.ingredients {
        let required_qty = normalize_qty(ingredient.quantity * multiplier, "Recipe quantity")?;
        let current_stock: f64 = tx
            .query_row(
                "SELECT stock FROM raw_materials WHERE id = ?1",
                params![ingredient.material_id],
                |row| row.get(0),
            )
            .map_err(|err| err.to_string())?;

        if current_stock + f64::EPSILON < required_qty {
            return Err(format!(
                "Not enough {}. Required: {} {}, available: {} {}",
                ingredient.material_name,
                required_qty,
                ingredient.unit,
                current_stock,
                ingredient.unit
            ));
        }

        total_cost += required_qty * ingredient.cost_per_unit;
        tx.execute(
            "UPDATE raw_materials SET stock = stock - ?1 WHERE id = ?2",
            params![required_qty, ingredient.material_id],
        )
        .map_err(|err| err.to_string())?;
        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'raw_material', ?2, 'out', ?3, 'production', ?4, ?5)
            "#,
            params![
                new_id(),
                ingredient.material_id,
                required_qty,
                batch_id,
                created_at
            ],
        )
        .map_err(|err| err.to_string())?;
    }

    let unit_cost = if quantity > 0.0 {
        total_cost / quantity
    } else {
        0.0
    };
    tx.execute(
        "UPDATE product_variants SET stock = stock + ?1, cost = ?2 WHERE id = ?3",
        params![quantity, unit_cost, variant_id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        r#"
        INSERT INTO production_batches
            (id, product_id, quantity, total_cost, notes, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        "#,
        params![
            batch_id,
            input.product_id,
            quantity,
            total_cost,
            input.notes.clone().unwrap_or_default(),
            created_at
        ],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        r#"
        INSERT INTO inventory_movements
            (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
        VALUES (?1, 'product_variant', ?2, 'in', ?3, 'production', ?4, ?5)
        "#,
        params![new_id(), variant_id, quantity, batch_id, created_at],
    )
    .map_err(|err| err.to_string())?;

    tx.commit().map_err(|err| err.to_string())?;

    Ok(ProductionBatch {
        id: batch_id,
        product_id: input.product_id,
        product_name,
        quantity,
        total_cost,
        notes: input.notes.unwrap_or_default(),
        created_at,
    })
}

#[tauri::command]
fn record_stock_in(input: StockInInput, db: tauri::State<AppDb>) -> Result<(), String> {
    let quantity = normalize_qty(input.quantity, "Stock quantity")?;
    let item_type = input.item_type.as_str();
    let reason = input.reason.unwrap_or_else(|| "stock in".into());
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let created_at = now();

    match item_type {
        "raw_material" => {
            if let Some(cost_per_unit) = input.cost_per_unit {
                tx.execute(
                    "UPDATE raw_materials SET stock = stock + ?1, cost_per_unit = ?2 WHERE id = ?3 AND active = 1",
                    params![quantity, cost_per_unit.max(0.0), input.item_id],
                )
                .map_err(|err| err.to_string())?;
            } else {
                tx.execute(
                    "UPDATE raw_materials SET stock = stock + ?1 WHERE id = ?2 AND active = 1",
                    params![quantity, input.item_id],
                )
                .map_err(|err| err.to_string())?;
            }
        }
        "product" | "product_variant" => {
            let affected = tx
                .execute(
                    "UPDATE product_variants SET stock = stock + ?1 WHERE id = ?2 AND active = 1",
                    params![quantity, input.item_id],
                )
                .map_err(|err| err.to_string())?;
            if affected == 0 {
                return Err("Product size/weight (variant) not found or inactive".into());
            }
        }
        _ => {
            return Err("Stock item type must be raw_material, product, or product_variant".into())
        }
    };

    if item_type == "raw_material" && tx.changes() == 0 {
        return Err("Stock item not found".into());
    }

    let mov_item_type = if item_type == "raw_material" {
        "raw_material"
    } else {
        "product_variant"
    };
    tx.execute(
        r#"
        INSERT INTO inventory_movements
            (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
        VALUES (?1, ?2, ?3, 'in', ?4, ?5, NULL, ?6)
        "#,
        params![
            new_id(),
            mov_item_type,
            input.item_id,
            quantity,
            reason,
            created_at
        ],
    )
    .map_err(|err| err.to_string())?;

    tx.commit().map_err(|err| err.to_string())
}

#[tauri::command]
fn record_waste(input: WasteInput, db: tauri::State<AppDb>) -> Result<WasteEntry, String> {
    let quantity = normalize_qty(input.quantity, "Waste quantity")?;
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let created_at = now();
    let waste_id = new_id();

    let (item_name, cost_loss) = match input.item_type.as_str() {
        "raw_material" => {
            let material: RawMaterial = tx
                .query_row(
                    "SELECT id, name, unit, cost_per_unit, stock, low_stock, active FROM raw_materials WHERE id = ?1 AND active = 1",
                    params![input.item_id],
                    raw_material_from_row,
                )
                .map_err(|_| "Raw material not found".to_string())?;
            if material.stock + f64::EPSILON < quantity {
                return Err(format!("Not enough stock for {}", material.name));
            }
            tx.execute(
                "UPDATE raw_materials SET stock = stock - ?1 WHERE id = ?2",
                params![quantity, material.id],
            )
            .map_err(|err| err.to_string())?;
            (material.name, material.cost_per_unit * quantity)
        }
        "product" | "product_variant" => {
            let v: ProductVariant = tx
                .query_row(
                    r#"
                    SELECT v.id, v.product_id, v.weight, v.price, v.cost, v.stock, v.low_stock, v.barcode, v.sort_order, v.active
                    FROM product_variants v
                    WHERE v.id = ?1 AND v.active = 1
                    "#,
                    params![input.item_id],
                    product_variant_from_row,
                )
                .map_err(|_| "Product size/weight (variant) not found or inactive".to_string())?;
            let (pname, punit): (String, String) = tx
                .query_row(
                    "SELECT name, unit_type FROM products WHERE id = ?1",
                    params![v.product_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(|_| "Product not found".to_string())?;
            let item_name = line_label_for_variant(&punit, v.weight, &pname);
            if v.stock + f64::EPSILON < quantity {
                return Err(format!("Not enough stock for {item_name}"));
            }
            let changed = tx
                .execute(
                    "UPDATE product_variants SET stock = stock - ?1 WHERE id = ?2",
                    params![quantity, v.id],
                )
                .map_err(|err| err.to_string())?;
            if changed == 0 {
                return Err("Could not update variant stock".into());
            }
            (item_name, v.cost * quantity)
        }
        _ => {
            return Err("Waste item type must be product, product_variant, or raw_material".into())
        }
    };

    let waste_type = if input.item_type == "raw_material" {
        "raw_material"
    } else {
        "product_variant"
    };
    let waste_item_id = input.item_id.clone();
    tx.execute(
        r#"
        INSERT INTO waste_entries
            (id, item_type, item_id, quantity, reason, cost_loss, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#,
        params![
            waste_id,
            waste_type,
            waste_item_id,
            quantity,
            input.reason,
            cost_loss,
            created_at
        ],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        r#"
        INSERT INTO inventory_movements
            (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
        VALUES (?1, ?2, ?3, 'out', ?4, 'waste', ?5, ?6)
        "#,
        params![
            new_id(),
            waste_type,
            waste_item_id,
            quantity,
            waste_id,
            created_at
        ],
    )
    .map_err(|err| err.to_string())?;

    tx.commit().map_err(|err| err.to_string())?;

    Ok(WasteEntry {
        id: waste_id,
        item_type: if input.item_type == "raw_material" {
            "raw_material".to_string()
        } else {
            "product_variant".to_string()
        },
        item_id: waste_item_id,
        item_name,
        quantity,
        reason: input.reason,
        cost_loss,
        created_at,
    })
}

#[tauri::command]
fn record_expense(input: ExpenseInput, db: tauri::State<AppDb>) -> Result<Expense, String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin", "manager"])?;
    let amount = normalize_qty(input.amount, "Expense amount")?;
    let expense = Expense {
        id: new_id(),
        category: input.category.trim().to_string(),
        amount,
        note: input.note.unwrap_or_default(),
        created_at: now(),
    };

    if expense.category.is_empty() {
        return Err("Expense category is required".into());
    }

    conn.execute(
        "INSERT INTO expenses (id, category, amount, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            expense.id,
            expense.category,
            expense.amount,
            expense.note,
            expense.created_at
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(expense)
}

fn next_invoice_no(conn: &Connection) -> Result<String, String> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sales", [], |row| row.get(0))
        .map_err(|err| err.to_string())?;
    Ok(format!("INV-{:06}", count + 1))
}

fn get_product_for_update(conn: &Connection, product_id: &str) -> Result<Product, String> {
    load_product(conn, product_id, false)
}

fn get_recipe_for_product(conn: &Connection, product_id: &str) -> Result<Recipe, String> {
    let (id, yield_qty): (String, f64) = conn
        .query_row(
            "SELECT id, yield_qty FROM recipes WHERE product_id = ?1",
            params![product_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| "Recipe not found for this product".to_string())?;

    let product_name: String = conn
        .query_row(
            "SELECT name FROM products WHERE id = ?1",
            params![product_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;

    Ok(Recipe {
        id: id.clone(),
        product_id: product_id.to_string(),
        product_name,
        yield_qty,
        ingredients: list_recipe_ingredients(conn, &id)?,
    })
}

fn user_from_row(row: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User {
        id: row.get(0)?,
        username: row.get(1)?,
        display_name: row.get(2)?,
        role: row.get(3)?,
        active: row.get::<_, i64>(4)? == 1,
    })
}

fn raw_material_from_row(row: &rusqlite::Row) -> rusqlite::Result<RawMaterial> {
    Ok(RawMaterial {
        id: row.get(0)?,
        name: row.get(1)?,
        unit: row.get(2)?,
        cost_per_unit: row.get(3)?,
        stock: row.get(4)?,
        low_stock: row.get(5)?,
        active: row.get::<_, i64>(6)? == 1,
    })
}

fn list_users(conn: &Connection) -> Result<Vec<User>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, username, display_name, role, active
            FROM users
            WHERE active = 1
            ORDER BY
                CASE role
                    WHEN 'admin' THEN 1
                    WHEN 'manager' THEN 2
                    ELSE 3
                END,
                display_name
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], user_from_row)
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_products(conn: &Connection) -> Result<Vec<Product>, String> {
    let mut stmt = conn
        .prepare("SELECT id FROM products WHERE active = 1 ORDER BY category, name")
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for id in ids {
        out.push(load_product(conn, &id, true)?);
    }
    Ok(out)
}

fn list_raw_materials(conn: &Connection) -> Result<Vec<RawMaterial>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, name, unit, cost_per_unit, stock, low_stock, active
            FROM raw_materials
            WHERE active = 1
            ORDER BY name
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], raw_material_from_row)
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_recipe_ingredients(
    conn: &Connection,
    recipe_id: &str,
) -> Result<Vec<RecipeIngredient>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT rm.id, rm.name, rm.unit, ri.quantity, rm.cost_per_unit
            FROM recipe_items ri
            JOIN raw_materials rm ON rm.id = ri.material_id
            WHERE ri.recipe_id = ?1
            ORDER BY rm.name
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params![recipe_id], |row| {
            Ok(RecipeIngredient {
                material_id: row.get(0)?,
                material_name: row.get(1)?,
                unit: row.get(2)?,
                quantity: row.get(3)?,
                cost_per_unit: row.get(4)?,
            })
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_recipes(conn: &Connection) -> Result<Vec<Recipe>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT r.id, r.product_id, p.name, r.yield_qty
            FROM recipes r
            JOIN products p ON p.id = r.product_id
            WHERE p.active = 1
            ORDER BY p.name
            "#,
        )
        .map_err(|err| err.to_string())?;
    let recipe_rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
            ))
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;

    recipe_rows
        .into_iter()
        .map(|(id, product_id, product_name, yield_qty)| {
            Ok(Recipe {
                ingredients: list_recipe_ingredients(conn, &id)?,
                id,
                product_id,
                product_name,
                yield_qty,
            })
        })
        .collect()
}

fn list_recent_sales(conn: &Connection) -> Result<Vec<Sale>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, invoice_no, created_at, subtotal, discount, total, payment_method, cashier, customer_name, customer_phone,
                   voided_at, void_reason, voided_by
            FROM sales
            ORDER BY created_at DESC
            LIMIT 1000
            "#,
        )
        .map_err(|err| err.to_string())?;
    let sale_rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, Option<String>>(11)?,
                row.get::<_, Option<String>>(12)?,
            ))
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;

    sale_rows
        .into_iter()
        .map(
            |(
                id,
                invoice_no,
                created_at,
                subtotal,
                discount,
                total,
                payment_method,
                cashier,
                customer_name,
                customer_phone,
                voided_at,
                void_reason,
                voided_by,
            )| {
                Ok(Sale {
                    items: list_sale_items(conn, &id)?,
                    id,
                    invoice_no,
                    created_at,
                    subtotal,
                    discount,
                    total,
                    payment_method,
                    cashier,
                    customer_name,
                    customer_phone,
                    voided_at,
                    void_reason,
                    voided_by,
                })
            },
        )
        .collect()
}

fn list_sale_items(conn: &Connection, sale_id: &str) -> Result<Vec<SaleLine>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT product_id, product_variant_id, product_name, quantity, unit_price, discount, line_total
            FROM sale_items
            WHERE sale_id = ?1
            ORDER BY rowid
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params![sale_id], |row| {
            Ok(SaleLine {
                product_id: row.get(0)?,
                product_variant_id: row.get::<_, Option<String>>(1)?,
                product_name: row.get(2)?,
                quantity: row.get(3)?,
                unit_price: row.get(4)?,
                discount: row.get(5)?,
                line_total: row.get(6)?,
            })
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_movements(conn: &Connection) -> Result<Vec<InventoryMovement>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT im.id, im.item_type, im.item_id,
                   CASE im.item_type
                     WHEN 'product' THEN COALESCE(p.name, im.item_id)
                     WHEN 'product_variant' THEN COALESCE(
                       pv_prod.name || ' — ' || CASE pv_prod.unit_type
                         WHEN 'unit' THEN printf('%.0f g', COALESCE(pv.weight, 0))
                         WHEN 'g' THEN printf('%.0f g', COALESCE(pv.weight, 0))
                         WHEN 'kg' THEN printf('%s kg', COALESCE(printf('%g', pv.weight), ''))
                         WHEN 'lb' THEN printf('%s lb', COALESCE(printf('%g', pv.weight), ''))
                         ELSE printf('%g', COALESCE(pv.weight, 0))
                       END,
                       im.item_id
                     )
                     ELSE COALESCE(rm.name, im.item_id)
                   END AS item_name,
                   im.direction, im.quantity, im.reason, im.created_at
            FROM inventory_movements im
            LEFT JOIN products p ON p.id = im.item_id AND im.item_type = 'product'
            LEFT JOIN product_variants pv ON pv.id = im.item_id AND im.item_type = 'product_variant'
            LEFT JOIN products pv_prod ON pv_prod.id = pv.product_id
            LEFT JOIN raw_materials rm ON rm.id = im.item_id AND im.item_type = 'raw_material'
            ORDER BY im.created_at DESC
            LIMIT 40
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(InventoryMovement {
                id: row.get(0)?,
                item_type: row.get(1)?,
                item_id: row.get(2)?,
                item_name: row.get(3)?,
                direction: row.get(4)?,
                quantity: row.get(5)?,
                reason: row.get(6)?,
                created_at: row.get(7)?,
            })
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_waste_entries(conn: &Connection) -> Result<Vec<WasteEntry>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT w.id, w.item_type, w.item_id,
                   CASE w.item_type
                     WHEN 'product' THEN COALESCE(p.name, w.item_id)
                     WHEN 'product_variant' THEN COALESCE(
                       pvw.name || ' — ' || CASE pvw.unit_type
                         WHEN 'unit' THEN printf('%.0f g', COALESCE(pvwv.weight, 0))
                         WHEN 'g' THEN printf('%.0f g', COALESCE(pvwv.weight, 0))
                         WHEN 'kg' THEN printf('%s kg', COALESCE(printf('%g', pvwv.weight), ''))
                         WHEN 'lb' THEN printf('%s lb', COALESCE(printf('%g', pvwv.weight), ''))
                         ELSE printf('%g', COALESCE(pvwv.weight, 0))
                       END,
                       w.item_id
                     )
                     ELSE COALESCE(rm.name, w.item_id)
                   END AS item_name,
                   w.quantity, w.reason, w.cost_loss, w.created_at
            FROM waste_entries w
            LEFT JOIN products p ON p.id = w.item_id AND w.item_type = 'product'
            LEFT JOIN product_variants pvwv ON pvwv.id = w.item_id AND w.item_type = 'product_variant'
            LEFT JOIN products pvw ON pvw.id = pvwv.product_id
            LEFT JOIN raw_materials rm ON rm.id = w.item_id AND w.item_type = 'raw_material'
            ORDER BY w.created_at DESC
            LIMIT 40
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(WasteEntry {
                id: row.get(0)?,
                item_type: row.get(1)?,
                item_id: row.get(2)?,
                item_name: row.get(3)?,
                quantity: row.get(4)?,
                reason: row.get(5)?,
                cost_loss: row.get(6)?,
                created_at: row.get(7)?,
            })
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_expenses(conn: &Connection) -> Result<Vec<Expense>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, category, amount, note, created_at
            FROM expenses
            ORDER BY created_at DESC
            LIMIT 40
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Expense {
                id: row.get(0)?,
                category: row.get(1)?,
                amount: row.get(2)?,
                note: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_production_batches(conn: &Connection) -> Result<Vec<ProductionBatch>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT pb.id, pb.product_id, p.name, pb.quantity, pb.total_cost, pb.notes, pb.created_at
            FROM production_batches pb
            JOIN products p ON p.id = pb.product_id
            ORDER BY pb.created_at DESC
            LIMIT 40
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ProductionBatch {
                id: row.get(0)?,
                product_id: row.get(1)?,
                product_name: row.get(2)?,
                quantity: row.get(3)?,
                total_cost: row.get(4)?,
                notes: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let db = AppDb::connect(app.handle()).expect("failed to initialize local database");
            if let Err(err) = maybe_run_auto_backup(&db) {
                eprintln!("Automatic backup skipped: {err}");
            }
            app.manage(db);
            let h = app.handle().clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(3));
                if let Some(s) = h.try_state::<tauri::State<AppDb>>() {
                    let _ = google_drive::upload_if_should(&*s, &h);
                }
                loop {
                    thread::sleep(Duration::from_secs(6 * 3600));
                    if let Some(s) = h.try_state::<tauri::State<AppDb>>() {
                        let _ = google_drive::upload_if_should(&*s, &h);
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            login,
            create_staff,
            update_user,
            deactivate_user,
            change_own_password,
            get_app_data,
            create_product,
            update_product,
            set_product_image,
            clear_product_image,
            delete_product,
            create_raw_material,
            update_raw_material,
            delete_raw_material,
            create_sale,
            void_sale,
            produce_batch,
            record_stock_in,
            record_waste,
            record_expense,
            get_backup_paths,
            create_backup_file,
            list_backup_files,
            export_backup_to_path,
            restore_from_backup_path,
            get_google_drive_status,
            set_google_oauth_client,
            set_google_drive_auto,
            google_drive_connect,
            google_drive_disconnect,
            google_drive_backup_now
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn main() {
    run();
}
