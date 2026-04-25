use rand::RngCore;
use sha2::Digest;
use sha2::Sha256;
use thiserror::Error;
use uuid::Uuid;

use sqlx::PgPool;

/// Raw key material: 32 bytes, presented to clients as 64 hex chars.
/// Stored: SHA-256(raw_bytes) as BYTEA in Postgres.
pub struct ApiKeyMaterial {
    pub key_hex: String,
    key_bytes: [u8; 32],
}

impl ApiKeyMaterial {
    pub fn generate() -> Self {
        let mut key_bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key_bytes);
        Self {
            key_hex: hex::encode(key_bytes),
            key_bytes,
        }
    }

    pub fn hash(&self) -> [u8; 32] {
        let out = Sha256::digest(self.key_bytes);
        let mut a = [0u8; 32];
        a.copy_from_slice(&out);
        a
    }
}

/// Client sends the 64-hex string; recompute the stored hash and look up by equality.
pub fn hash_client_key(key_hex: &str) -> Result<[u8; 32], AuthError> {
    let v = hex::decode(key_hex.trim()).map_err(|_| AuthError::BadKeyFormat)?;
    if v.len() != 32 {
        return Err(AuthError::BadKeyFormat);
    }
    let mut key_bytes = [0u8; 32];
    key_bytes.copy_from_slice(&v);
    let out = Sha256::digest(key_bytes);
    let mut a = [0u8; 32];
    a.copy_from_slice(&out);
    Ok(a)
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("invalid API key material")]
    BadKeyFormat,
    #[error("unknown API key")]
    UnknownKey,
    #[error("sql: {0}")]
    Database(#[from] sqlx::Error),
}

pub async fn resolve_org_id(pool: &PgPool, bearer_hex: &str) -> Result<Uuid, AuthError> {
    let h = hash_client_key(bearer_hex)?;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM orgs WHERE api_key_hash = $1")
        .bind(&h as &[u8])
        .fetch_optional(pool)
        .await?
        .ok_or(AuthError::UnknownKey)?;
    Ok(id)
}
