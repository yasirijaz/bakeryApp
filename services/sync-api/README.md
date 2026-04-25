# Bakery POS — cloud sync & multi-branch API (phase 1)

This is the **server-side** piece for a future **hybrid** model: every branch keeps a **local SQLite** POS (the Tauri app), and periodically **uploads aggregated figures** to this API for **central reporting** and optional backup visibility.

## Architecture

### Design goals

1. **Offline-first branches** never depend on the network to sell; sync is best-effort and retried.
2. **Multi-tenant** via **organization**; each org has **N branches** and one or more long-lived **API keys**.
3. **Phase 1 sync payload** is **intentionally narrow**: one row per **branch per calendar day** (totals + invoice count, optional JSON detail). This is enough for **multi-branch dashboard**s without replicating the full local schema in Postgres.
4. **Later phases** (not implemented in the desktop app yet) can add: transactional outbox, conflict rules, or read-only “support” access.

### Data flow (target end state)

```text
┌ Branch A  SQLite  ├──► daily rollup job  ──POST──►  PostgreSQL  ◄──┐
└ Branch B  SQLite  ├──►  (Tauri)             /v1/sync/…             │
                                                             ┌──────┴──────┐
                                                             │  Reporting │
                                                             │  (web/API)  │
                                                             └────────────┘
```

### Identity model

| Concept     | Purpose |
|------------|---------|
| `org`      | One bakery business (tenant). |
| `branch`   | One physical or logical store; maps 1:1 to a Tauri `branch_id` you add later in the app. |
| `api key`  | `Authorization: Bearer <key>`; proves membership to an org. Keys are **shown once** at bootstrap; only a **SHA-256** hash is stored. |

### Privacy & security (production checklist)

- Run behind **TLS**; never send API keys in query strings.
- **Rotate** keys by issuing new credentials and deactivating old ones (row-level `active` can be added).
- The daily rollup is **not** a full DB backup; it is **compliance-friendly** in the sense of minimal PII. Do not upload customer names/phones in `detail` until a privacy review.

### This repository layout

- `src-tauri/…` — desktop POS (local SQLite) — *integration with this API is a future change*.
- `services/sync-api/` — this service (Postgres, Axum).
- `docker-compose.yml` — local Postgres for development.

## Run locally

1. **Start Postgres**

   ```bash
   docker compose up -d
   ```

2. **Environment**

   Copy `.env.example` to `.env` and adjust if needed (default points at the compose database).

3. **API server**

   ```bash
   cd services/sync-api
   cargo run
   ```

4. **Bootstrap a tenant (dev only)**

   ```http
   POST /v1/bootstrap
   Content-Type: application/json

   {"org_name": "Yasir Bakery", "first_branch_name": "Main St"}
   ```

   Save the returned `api_key` — it is not stored in plaintext again.

5. **Upload a daily branch rollup**

   ```http
   POST /v1/sync/sales-daily
   Authorization: Bearer <api_key>
   Content-Type: application/json

   {
     "branch_id": "<uuid from bootstrap or POST /v1/branches>",
     "sync_date": "2026-04-25",
     "total_amount": 125000.0,
     "invoice_count": 18,
     "currency": "PKR",
     "device_label": "pos-main-1",
     "detail": { "version": 1 }
   }
   ```

6. **Multi-branch summary (reporting)**

   ```http
   GET /v1/tenant/summary?from=2026-04-01&to=2026-04-30
   Authorization: Bearer <api_key>
   ```

7. **Health**

   `GET /health` — liveness, no database required for a minimal check (this implementation hits DB; see code if you need split).

## HTTP surface (v1)

| Method | Path | Auth | Notes |
|--------|------|------|--------|
| `POST` | `/v1/bootstrap` | no | **Dev/provisioning** — creates org + first branch + API key. **Disable or protect in production.** |
| `GET`  | `/v1/whoami` | Bearer | Returns org + branches. |
| `GET`  | `/v1/branches` | Bearer | Lists branches for the org. |
| `POST` | `/v1/branches` | Bearer | Create another branch. |
| `POST` | `/v1/sync/sales-daily` | Bearer | Upsert daily numbers for one branch. |
| `GET`  | `/v1/tenant/summary` | Bearer | `from` and `to` = `YYYY-MM-DD`; per-branch and org totals. |

**Listen address:** `0.0.0.0:3847` (override with `LISTEN` env, see `.env.example`).

## Tauri app integration (next steps)

1. Add `branch_id`, `org_id` (or just API URL + key) in **local settings** (encrypted on disk in a later pass).
2. Nightly or on-close: compute **per-day totals** in SQLite, `POST` to `/v1/sync/sales-daily` with idempotent **upsert** (safe retries).
3. Optional **separate** “full backup to object storage” path — this API is **not** a replacement for file backups you already have.

## License

Same as the parent project; internal use by default.
