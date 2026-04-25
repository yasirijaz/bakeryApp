use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use tauri::Manager;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use uuid::Uuid;

struct AppDb {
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

#[derive(Debug, Serialize)]
struct Product {
    id: String,
    name: String,
    category: String,
    unit_type: String,
    price: f64,
    cost: f64,
    stock: f64,
    low_stock: f64,
    barcode: Option<String>,
    active: bool,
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
    items: Vec<SaleLine>,
}

#[derive(Debug, Serialize)]
struct SaleLine {
    product_id: String,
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
    product_id: String,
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
struct ProductionInput {
    actor: ActorInput,
    product_id: String,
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
struct ProductInput {
    actor: ActorInput,
    name: String,
    category: String,
    unit_type: String,
    price: f64,
    cost: f64,
    stock: f64,
    low_stock: f64,
    barcode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProductUpdateInput {
    actor: ActorInput,
    id: String,
    name: String,
    category: String,
    unit_type: String,
    price: f64,
    cost: f64,
    stock: f64,
    low_stock: f64,
    barcode: Option<String>,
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

impl AppDb {
    fn connect(app: &tauri::AppHandle) -> Result<Self, String> {
        let data_dir = app.path().app_data_dir().map_err(|err| err.to_string())?;
        fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
        let db_path = data_dir.join("bakery-pos.sqlite");
        let conn = Connection::open(db_path).map_err(|err| err.to_string())?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|err| err.to_string())?;
        migrate(&conn)?;
        seed(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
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
        "#,
    )
    .map_err(|err| err.to_string())?;

    ensure_column(conn, "raw_materials", "active", "INTEGER NOT NULL DEFAULT 1")?;
    Ok(())
}

fn ensure_column(conn: &Connection, table: &str, column: &str, definition: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|err| err.to_string())?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;

    if !columns.iter().any(|existing| existing == column) {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"), [])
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
            params![
                material.0, material.1, material.2, material.3, material.4, material.5
            ],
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
fn create_product(input: ProductInput, db: tauri::State<AppDb>) -> Result<Product, String> {
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;

    let name = normalize_text(input.name, "Product name")?;
    let category = normalize_text(input.category, "Category")?;
    let unit_type = normalize_text(input.unit_type, "Unit type")?;
    let price = normalize_qty(input.price, "Price")?;
    let cost = input.cost.max(0.0);
    let stock = input.stock.max(0.0);
    let low_stock = input.low_stock.max(0.0);
    let barcode = input.barcode.and_then(|value| {
        let trimmed = value.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    });
    let product = Product {
        id: new_id(),
        name,
        category,
        unit_type,
        price,
        cost,
        stock,
        low_stock,
        barcode,
        active: true,
    };

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute(
        r#"
        INSERT INTO products
            (id, name, category, unit_type, price, cost, stock, low_stock, barcode, active)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)
        "#,
        params![
            product.id,
            product.name,
            product.category,
            product.unit_type,
            product.price,
            product.cost,
            product.stock,
            product.low_stock,
            product.barcode
        ],
    )
    .map_err(|err| err.to_string())?;

    if stock > 0.0 {
        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'product', ?2, 'in', ?3, 'new product opening stock', NULL, ?4)
            "#,
            params![new_id(), product.id, stock, now()],
        )
        .map_err(|err| err.to_string())?;
    }

    tx.commit().map_err(|err| err.to_string())?;
    Ok(product)
}

#[tauri::command]
fn update_product(input: ProductUpdateInput, db: tauri::State<AppDb>) -> Result<Product, String> {
    let mut conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;

    let product = Product {
        id: normalize_text(input.id, "Product id")?,
        name: normalize_text(input.name, "Product name")?,
        category: normalize_text(input.category, "Category")?,
        unit_type: normalize_text(input.unit_type, "Unit type")?,
        price: normalize_qty(input.price, "Price")?,
        cost: normalize_non_negative(input.cost, "Cost")?,
        stock: normalize_non_negative(input.stock, "Stock")?,
        low_stock: normalize_non_negative(input.low_stock, "Low stock alert")?,
        barcode: input.barcode.and_then(|value| {
            let trimmed = value.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }),
        active: true,
    };

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let previous_stock: f64 = tx
        .query_row(
            "SELECT stock FROM products WHERE id = ?1 AND active = 1",
            params![product.id],
            |row| row.get(0),
        )
        .map_err(|_| "Product not found".to_string())?;

    tx.execute(
        r#"
        UPDATE products
        SET name = ?1, category = ?2, unit_type = ?3, price = ?4, cost = ?5,
            stock = ?6, low_stock = ?7, barcode = ?8
        WHERE id = ?9 AND active = 1
        "#,
        params![
            product.name,
            product.category,
            product.unit_type,
            product.price,
            product.cost,
            product.stock,
            product.low_stock,
            product.barcode,
            product.id
        ],
    )
    .map_err(|err| err.to_string())?;

    let delta = product.stock - previous_stock;
    if delta.abs() > f64::EPSILON {
        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'product', ?2, ?3, ?4, 'product edit stock adjustment', NULL, ?5)
            "#,
            params![
                new_id(),
                product.id,
                if delta > 0.0 { "in" } else { "out" },
                delta.abs(),
                now()
            ],
        )
        .map_err(|err| err.to_string())?;
    }

    tx.commit().map_err(|err| err.to_string())?;
    Ok(product)
}

#[tauri::command]
fn delete_product(input: DeleteInput, db: tauri::State<AppDb>) -> Result<(), String> {
    let conn = db.conn.lock();
    require_roles(&conn, &input.actor, &["admin"])?;
    let changed = conn
        .execute(
            "UPDATE products SET active = 0 WHERE id = ?1 AND active = 1",
            params![input.id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("Product not found".into());
    }
    Ok(())
}

#[tauri::command]
fn create_raw_material(input: RawMaterialInput, db: tauri::State<AppDb>) -> Result<RawMaterial, String> {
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
        let product = get_product_for_update(&tx, &item.product_id)?;
        if product.stock + f64::EPSILON < quantity {
            return Err(format!(
                "Not enough stock for {}. Available: {} {}",
                product.name, product.stock, product.unit_type
            ));
        }

        let line_discount = item.discount.max(0.0);
        let gross = product.price * quantity;
        let line_total = (gross - line_discount).max(0.0);
        subtotal += line_total;
        line_drafts.push((product, quantity, line_discount, line_total));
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

    for (product, quantity, line_discount, line_total) in line_drafts {
        tx.execute(
            "UPDATE products SET stock = stock - ?1 WHERE id = ?2",
            params![quantity, product.id],
        )
        .map_err(|err| err.to_string())?;

        tx.execute(
            r#"
            INSERT INTO sale_items
                (id, sale_id, product_id, product_name, quantity, unit_price, discount, line_total)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
            params![
                new_id(),
                sale_id,
                product.id,
                product.name,
                quantity,
                product.price,
                line_discount,
                line_total
            ],
        )
        .map_err(|err| err.to_string())?;

        tx.execute(
            r#"
            INSERT INTO inventory_movements
                (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
            VALUES (?1, 'product', ?2, 'out', ?3, 'sale', ?4, ?5)
            "#,
            params![new_id(), product.id, quantity, sale_id, created_at],
        )
        .map_err(|err| err.to_string())?;

        sale_lines.push(SaleLine {
            product_id: product.id,
            product_name: product.name,
            quantity,
            unit_price: product.price,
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
        items: sale_lines,
    })
}

#[tauri::command]
fn produce_batch(input: ProductionInput, db: tauri::State<AppDb>) -> Result<ProductionBatch, String> {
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
                ingredient.material_name, required_qty, ingredient.unit, current_stock, ingredient.unit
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
            params![new_id(), ingredient.material_id, required_qty, batch_id, created_at],
        )
        .map_err(|err| err.to_string())?;
    }

    tx.execute(
        "UPDATE products SET stock = stock + ?1, cost = ?2 WHERE id = ?3",
        params![quantity, total_cost / quantity, input.product_id],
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
        VALUES (?1, 'product', ?2, 'in', ?3, 'production', ?4, ?5)
        "#,
        params![new_id(), input.product_id, quantity, batch_id, created_at],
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
        "product" => {
            tx.execute(
                "UPDATE products SET stock = stock + ?1 WHERE id = ?2 AND active = 1",
                params![quantity, input.item_id],
            )
            .map_err(|err| err.to_string())?;
        }
        _ => return Err("Stock item type must be product or raw_material".into()),
    };

    if tx.changes() == 0 {
        return Err("Stock item not found".into());
    }

    tx.execute(
        r#"
        INSERT INTO inventory_movements
            (id, item_type, item_id, direction, quantity, reason, reference_id, created_at)
        VALUES (?1, ?2, ?3, 'in', ?4, ?5, NULL, ?6)
        "#,
        params![new_id(), item_type, input.item_id, quantity, reason, created_at],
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
        "product" => {
            let product = get_product_for_update(&tx, &input.item_id)?;
            if product.stock + f64::EPSILON < quantity {
                return Err(format!("Not enough stock for {}", product.name));
            }
            tx.execute(
                "UPDATE products SET stock = stock - ?1 WHERE id = ?2",
                params![quantity, product.id],
            )
            .map_err(|err| err.to_string())?;
            (product.name, product.cost * quantity)
        }
        _ => return Err("Waste item type must be product or raw_material".into()),
    };

    tx.execute(
        r#"
        INSERT INTO waste_entries
            (id, item_type, item_id, quantity, reason, cost_loss, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#,
        params![
            waste_id,
            input.item_type,
            input.item_id,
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
            input.item_type,
            input.item_id,
            quantity,
            waste_id,
            created_at
        ],
    )
    .map_err(|err| err.to_string())?;

    tx.commit().map_err(|err| err.to_string())?;

    Ok(WasteEntry {
        id: waste_id,
        item_type: input.item_type,
        item_id: input.item_id,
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
    conn.query_row(
        r#"
        SELECT id, name, category, unit_type, price, cost, stock, low_stock, barcode, active
        FROM products
        WHERE id = ?1 AND active = 1
        "#,
        params![product_id],
        product_from_row,
    )
    .map_err(|_| "Product not found".to_string())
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

fn product_from_row(row: &rusqlite::Row) -> rusqlite::Result<Product> {
    Ok(Product {
        id: row.get(0)?,
        name: row.get(1)?,
        category: row.get(2)?,
        unit_type: row.get(3)?,
        price: row.get(4)?,
        cost: row.get(5)?,
        stock: row.get(6)?,
        low_stock: row.get(7)?,
        barcode: row.get(8)?,
        active: row.get::<_, i64>(9)? == 1,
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
    let rows = stmt.query_map([], user_from_row)
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_products(conn: &Connection) -> Result<Vec<Product>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, name, category, unit_type, price, cost, stock, low_stock, barcode, active
            FROM products
            WHERE active = 1
            ORDER BY category, name
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt.query_map([], product_from_row)
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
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
    let rows = stmt.query_map([], raw_material_from_row)
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    Ok(rows)
}

fn list_recipe_ingredients(conn: &Connection, recipe_id: &str) -> Result<Vec<RecipeIngredient>, String> {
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
    let rows = stmt.query_map(params![recipe_id], |row| {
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
            SELECT id, invoice_no, created_at, subtotal, discount, total, payment_method, cashier, customer_name, customer_phone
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
                })
            },
        )
        .collect()
}

fn list_sale_items(conn: &Connection, sale_id: &str) -> Result<Vec<SaleLine>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT product_id, product_name, quantity, unit_price, discount, line_total
            FROM sale_items
            WHERE sale_id = ?1
            ORDER BY rowid
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt.query_map(params![sale_id], |row| {
        Ok(SaleLine {
            product_id: row.get(0)?,
            product_name: row.get(1)?,
            quantity: row.get(2)?,
            unit_price: row.get(3)?,
            discount: row.get(4)?,
            line_total: row.get(5)?,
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
                     ELSE COALESCE(rm.name, im.item_id)
                   END AS item_name,
                   im.direction, im.quantity, im.reason, im.created_at
            FROM inventory_movements im
            LEFT JOIN products p ON p.id = im.item_id AND im.item_type = 'product'
            LEFT JOIN raw_materials rm ON rm.id = im.item_id AND im.item_type = 'raw_material'
            ORDER BY im.created_at DESC
            LIMIT 40
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt.query_map([], |row| {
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
                     ELSE COALESCE(rm.name, w.item_id)
                   END AS item_name,
                   w.quantity, w.reason, w.cost_loss, w.created_at
            FROM waste_entries w
            LEFT JOIN products p ON p.id = w.item_id AND w.item_type = 'product'
            LEFT JOIN raw_materials rm ON rm.id = w.item_id AND w.item_type = 'raw_material'
            ORDER BY w.created_at DESC
            LIMIT 40
            "#,
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt.query_map([], |row| {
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
    let rows = stmt.query_map([], |row| {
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
    let rows = stmt.query_map([], |row| {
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
        .setup(|app| {
            let db = AppDb::connect(app.handle()).expect("failed to initialize local database");
            app.manage(db);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            login,
            get_app_data,
            create_product,
            update_product,
            delete_product,
            create_raw_material,
            update_raw_material,
            delete_raw_material,
            create_sale,
            produce_batch,
            record_stock_in,
            record_waste,
            record_expense
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn main() {
    run();
}
