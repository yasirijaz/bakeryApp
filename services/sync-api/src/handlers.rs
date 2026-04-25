use axum::extract::Query;
use axum::http::{Request, StatusCode};
use axum::Json;
use axum::{extract::State, response::Response, middleware::Next};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::{self, ApiKeyMaterial};
use crate::error::AppError;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::Extension;

pub async fn require_auth(
    State(st): State<AppState>,
    mut request: Request<Body>,
    next: Next,
) -> Result<Response, AppError> {
    let path = request.uri().path();
    if path == "/health" || path == "/v1/bootstrap" {
        return Ok(next.run(request).await);
    }
    let header = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let token = match header {
        None => {
            return Err(AppError::new(
                StatusCode::UNAUTHORIZED,
                "missing Authorization",
            ));
        }
        Some(h) if h.starts_with("Bearer ") => h.trim_start_matches("Bearer ").trim(),
        _ => {
            return Err(AppError::new(
                StatusCode::UNAUTHORIZED,
                "expected Bearer token",
            ));
        }
    };
    if token.is_empty() {
        return Err(AppError::new(
            StatusCode::UNAUTHORIZED,
            "empty token",
        ));
    }
    let org = auth::resolve_org_id(&st.pool, token)
        .await
        .map_err(|e| match e {
            auth::AuthError::BadKeyFormat => {
                AppError::new(StatusCode::UNAUTHORIZED, "invalid API key")
            }
            auth::AuthError::UnknownKey => {
                AppError::new(StatusCode::UNAUTHORIZED, "invalid API key")
            }
            auth::AuthError::Database(e) => AppError {
                code: StatusCode::INTERNAL_SERVER_ERROR,
                error: e.to_string(),
            },
        })?;
    request.extensions_mut().insert(org);
    Ok(next.run(request).await)
}

fn map_sql(e: sqlx::Error) -> AppError {
    AppError {
        code: StatusCode::INTERNAL_SERVER_ERROR,
        error: e.to_string(),
    }
}

#[derive(Deserialize)]
pub struct BootstrapBody {
    pub org_name: String,
    pub first_branch_name: String,
    #[serde(default)]
    pub first_branch_code: String,
}

#[derive(Serialize)]
pub struct BootstrapResponse {
    pub org_id: Uuid,
    pub branch_id: Uuid,
    pub api_key: String,
    pub message: &'static str,
}

pub async fn bootstrap(
    State(st): State<AppState>,
    Json(body): Json<BootstrapBody>,
) -> Result<Json<BootstrapResponse>, AppError> {
    let name = body.org_name.trim();
    if name.is_empty() {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "org_name is required",
        ));
    }
    let branch = body.first_branch_name.trim();
    if branch.is_empty() {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "first_branch_name is required",
        ));
    }

    let org_id = Uuid::new_v4();
    let branch_id = Uuid::new_v4();
    let key = ApiKeyMaterial::generate();
    let key_hash: [u8; 32] = key.hash();
    let code = if body.first_branch_code.trim().is_empty() {
        "MAIN"
    } else {
        body.first_branch_code.trim()
    };

    let mut tx = st.pool.begin().await.map_err(map_sql)?;
    sqlx::query("INSERT INTO orgs (id, name, api_key_hash) VALUES ($1, $2, $3)")
        .bind(org_id)
        .bind(name)
        .bind(&key_hash as &[u8])
        .execute(&mut *tx)
        .await
        .map_err(map_sql)?;
    sqlx::query("INSERT INTO branches (id, org_id, name, code) VALUES ($1, $2, $3, $4)")
        .bind(branch_id)
        .bind(org_id)
        .bind(branch)
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(map_sql)?;
    tx.commit().await.map_err(map_sql)?;

    Ok(Json(BootstrapResponse {
        org_id,
        branch_id,
        api_key: key.key_hex,
        message: "Store api_key in a secure secrets manager. It will not be shown again.",
    }))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct BranchRow {
    pub id: Uuid,
    pub name: String,
    pub code: String,
}

pub async fn list_branches(
    Extension(org_id): Extension<Uuid>,
    State(st): State<AppState>,
) -> Result<Json<Vec<BranchRow>>, AppError> {
    let rows: Vec<BranchRow> = sqlx::query_as(
        "SELECT id, name, code FROM branches WHERE org_id = $1 ORDER BY created_at, name",
    )
    .bind(org_id)
    .fetch_all(&st.pool)
    .await
    .map_err(map_sql)?;
    Ok(Json(rows))
}

#[derive(Serialize)]
pub struct WhoAmI {
    pub org_id: Uuid,
    pub org_name: String,
    pub branches: Vec<BranchRow>,
}

pub async fn whoami(
    Extension(org_id): Extension<Uuid>,
    State(st): State<AppState>,
) -> Result<Json<WhoAmI>, AppError> {
    let row: (String,) = sqlx::query_as("SELECT name FROM orgs WHERE id = $1")
        .bind(org_id)
        .fetch_one(&st.pool)
        .await
        .map_err(map_sql)?;
    let branches: Vec<BranchRow> = sqlx::query_as(
        "SELECT id, name, code FROM branches WHERE org_id = $1 ORDER BY created_at, name",
    )
    .bind(org_id)
    .fetch_all(&st.pool)
    .await
    .map_err(map_sql)?;
    Ok(Json(WhoAmI {
        org_id,
        org_name: row.0,
        branches,
    }))
}

#[derive(Deserialize)]
pub struct NewBranch {
    pub name: String,
    #[serde(default)]
    pub code: String,
}

#[derive(Serialize)]
pub struct NewBranchOut {
    pub id: Uuid,
}

pub async fn create_branch(
    Extension(org_id): Extension<Uuid>,
    State(st): State<AppState>,
    Json(body): Json<NewBranch>,
) -> Result<Json<NewBranchOut>, AppError> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "name is required",
        ));
    }
    let id = Uuid::new_v4();
    let code = if body.code.trim().is_empty() {
        &name[..name.len().min(20)]
    } else {
        body.code.trim()
    };
    sqlx::query("INSERT INTO branches (id, org_id, name, code) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(org_id)
        .bind(name)
        .bind(code)
        .execute(&st.pool)
        .await
        .map_err(map_sql)?;
    Ok(Json(NewBranchOut { id }))
}

#[derive(Deserialize)]
pub struct SalesDaily {
    pub branch_id: Uuid,
    pub sync_date: NaiveDate,
    pub total_amount: f64,
    pub invoice_count: i32,
    #[serde(default = "default_currency")]
    pub currency: String,
    #[serde(default)]
    pub device_label: Option<String>,
    #[serde(default)]
    pub detail: Option<serde_json::Value>,
}

fn default_currency() -> String {
    "PKR".to_string()
}

pub async fn sync_sales_daily(
    Extension(org_id): Extension<Uuid>,
    State(st): State<AppState>,
    Json(body): Json<SalesDaily>,
) -> Result<StatusCode, AppError> {
    if body.invoice_count < 0 || body.total_amount < 0.0 {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "totals must be non-negative",
        ));
    }
    let row: (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM branches WHERE id = $1 AND org_id = $2)",
    )
    .bind(body.branch_id)
    .bind(org_id)
    .fetch_one(&st.pool)
    .await
    .map_err(map_sql)?;
    if !row.0 {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            "branch not in this org",
        ));
    }

    let id = Uuid::new_v4();
    let currency = if body.currency.trim().is_empty() {
        "PKR".to_string()
    } else {
        body.currency.to_uppercase()
    };

    sqlx::query(
        r#"
        INSERT INTO branch_daily_sync
            (id, org_id, branch_id, sync_date, total_amount, invoice_count, currency, device_label, detail, updated_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, $8, $9, now())
        ON CONFLICT (branch_id, sync_date) DO UPDATE SET
            org_id = EXCLUDED.org_id,
            total_amount = EXCLUDED.total_amount,
            invoice_count = EXCLUDED.invoice_count,
            currency = EXCLUDED.currency,
            device_label = EXCLUDED.device_label,
            detail = EXCLUDED.detail,
            updated_at = now()
        "#,
    )
    .bind(id)
    .bind(org_id)
    .bind(body.branch_id)
    .bind(body.sync_date)
    .bind(body.total_amount)
    .bind(body.invoice_count)
    .bind(currency)
    .bind(body.device_label)
    .bind(body.detail)
    .execute(&st.pool)
    .await
    .map_err(map_sql)?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SummaryQuery {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Serialize)]
pub struct BranchSummary {
    pub branch_id: Uuid,
    pub branch_name: String,
    pub branch_code: String,
    pub days_reported: i64,
    pub invoice_count: i64,
    pub total_amount: f64,
}

#[derive(Serialize)]
pub struct SummaryResponse {
    pub org_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub by_branch: Vec<BranchSummary>,
    pub org_invoice_count: i64,
    pub org_total_amount: f64,
}

pub async fn tenant_summary(
    Extension(org_id): Extension<Uuid>,
    State(st): State<AppState>,
    Query(q): Query<SummaryQuery>,
) -> Result<Json<SummaryResponse>, AppError> {
    if q.to < q.from {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "invalid date range",
        ));
    }
    let rows: Vec<(Uuid, String, String, i64, i64, f64)> = sqlx::query_as(
        r#"
        SELECT
            b.id,
            b.name,
            b.code,
            COALESCE(d.days_reported, 0),
            COALESCE(d.invoice_count, 0),
            COALESCE(d.total_amount, 0.0)
        FROM branches b
        LEFT JOIN (
            SELECT
                branch_id,
                COUNT(DISTINCT sync_date)::BIGINT AS days_reported,
                SUM(invoice_count)::BIGINT AS invoice_count,
                SUM(total_amount) AS total_amount
            FROM branch_daily_sync
            WHERE org_id = $1
              AND sync_date >= $2
              AND sync_date <= $3
            GROUP BY branch_id
        ) d ON d.branch_id = b.id
        WHERE b.org_id = $1
        ORDER BY b.name
        "#,
    )
    .bind(org_id)
    .bind(q.from)
    .bind(q.to)
    .fetch_all(&st.pool)
    .await
    .map_err(map_sql)?;

    let by_branch: Vec<BranchSummary> = rows
        .into_iter()
        .map(
            |(branch_id, branch_name, branch_code, days_reported, invoice_count, total_amount)| {
                BranchSummary {
                    branch_id,
                    branch_name,
                    branch_code,
                    days_reported,
                    invoice_count,
                    total_amount,
                }
            },
        )
        .collect();
    let org_invoice_count: i64 = by_branch.iter().map(|b| b.invoice_count).sum();
    let org_total_amount: f64 = by_branch.iter().map(|b| b.total_amount).sum();
    Ok(Json(SummaryResponse {
        org_id,
        from: q.from,
        to: q.to,
        by_branch,
        org_invoice_count,
        org_total_amount,
    }))
}

pub async fn health_state(State(s): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&s.pool)
        .await
        .map_err(map_sql)?;
    Ok(Json(serde_json::json!({ "ok": true, "service": "bakery-sync-api" })))
}
