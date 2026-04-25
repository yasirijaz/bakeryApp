use sqlx::PgPool;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("sqlx: {0}")]
    Sqlx(#[from] sqlx::Error),
}

pub async fn connect(database_url: &str) -> Result<PgPool, DbError> {
    let pool = PgPool::connect(database_url).await?;
    init_schema(&pool).await?;
    Ok(pool)
}

/// Idempotent schema for fresh databases.
async fn init_schema(pool: &PgPool) -> Result<(), DbError> {
    for stmt in [
        r#"
        CREATE TABLE IF NOT EXISTS orgs (
            id UUID PRIMARY KEY,
            name TEXT NOT NULL,
            api_key_hash BYTEA NOT NULL UNIQUE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS branches (
            id UUID PRIMARY KEY,
            org_id UUID NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            code TEXT NOT NULL DEFAULT '',
            created_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )
        "#,
        "CREATE INDEX IF NOT EXISTS idx_branches_org_id ON branches(org_id)",
        r#"
        CREATE TABLE IF NOT EXISTS branch_daily_sync (
            id UUID PRIMARY KEY,
            org_id UUID NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
            branch_id UUID NOT NULL REFERENCES branches(id) ON DELETE CASCADE,
            sync_date DATE NOT NULL,
            total_amount DOUBLE PRECISION NOT NULL,
            invoice_count INT NOT NULL,
            currency TEXT NOT NULL DEFAULT 'PKR',
            device_label TEXT,
            detail JSONB,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            CONSTRAINT uq_branch_day UNIQUE (branch_id, sync_date)
        )
        "#,
        "CREATE INDEX IF NOT EXISTS idx_bds_org_date ON branch_daily_sync (org_id, sync_date)",
    ] {
        sqlx::query(stmt).execute(pool).await?;
    }
    Ok(())
}
