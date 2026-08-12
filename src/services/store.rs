//! SQLite persistence for vault metadata (not chain data).

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::models::{WalletKind, WalletRecord};

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create data dir {}", parent.display()))?;
        }
        let conn = Connection::open(path.as_ref())
            .with_context(|| format!("open db {}", path.as_ref().display()))?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS wallets (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                descriptor TEXT NOT NULL,
                change_descriptor TEXT,
                created_at_unix INTEGER NOT NULL,
                last_sync_height INTEGER,
                notes TEXT,
                network TEXT NOT NULL DEFAULT 'unknown'
            );
            "#,
        )?;
        // Migration for DBs created before `network` column.
        let has_network: bool = conn
            .prepare("PRAGMA table_info(wallets)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .any(|name| name == "network");
        if !has_network {
            conn.execute_batch(
                "ALTER TABLE wallets ADD COLUMN network TEXT NOT NULL DEFAULT 'unknown';",
            )?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn list_wallets(&self) -> Result<Vec<WalletRecord>> {
        let conn = self.conn.lock().expect("db lock");
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, kind, descriptor, change_descriptor,
                   created_at_unix, last_sync_height, notes, network
            FROM wallets
            ORDER BY created_at_unix ASC
            "#,
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(row_to_wallet(
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_wallet(&self, id: Uuid) -> Result<Option<WalletRecord>> {
        let conn = self.conn.lock().expect("db lock");
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, kind, descriptor, change_descriptor,
                   created_at_unix, last_sync_height, notes, network
            FROM wallets WHERE id = ?1
            "#,
        )?;
        let mut rows = stmt.query(params![id.to_string()])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_wallet(
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            )))
        } else {
            Ok(None)
        }
    }

    pub fn insert_wallet(&self, w: &WalletRecord) -> Result<()> {
        let conn = self.conn.lock().expect("db lock");
        conn.execute(
            r#"
            INSERT INTO wallets (
                id, name, kind, descriptor, change_descriptor,
                created_at_unix, last_sync_height, notes, network
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            "#,
            params![
                w.id.to_string(),
                w.name,
                kind_to_str(w.kind),
                w.descriptor,
                w.change_descriptor,
                w.created_at.timestamp(),
                w.last_sync_height.map(|h| h as i64),
                w.notes,
                w.network,
            ],
        )?;
        Ok(())
    }

    pub fn delete_wallet(&self, id: Uuid) -> Result<bool> {
        let conn = self.conn.lock().expect("db lock");
        let n = conn.execute("DELETE FROM wallets WHERE id = ?1", params![id.to_string()])?;
        Ok(n > 0)
    }

    pub fn set_last_sync_height(&self, id: Uuid, height: u64) -> Result<()> {
        let conn = self.conn.lock().expect("db lock");
        conn.execute(
            "UPDATE wallets SET last_sync_height = ?1 WHERE id = ?2",
            params![height as i64, id.to_string()],
        )?;
        Ok(())
    }
}

fn kind_to_str(k: WalletKind) -> &'static str {
    match k {
        WalletKind::SingleSig => "single_sig",
        WalletKind::Multi22 => "multi_22",
        WalletKind::Multi23 => "multi_23",
    }
}

fn kind_from_str(s: &str) -> WalletKind {
    match s {
        "multi_22" => WalletKind::Multi22,
        "multi_23" => WalletKind::Multi23,
        _ => WalletKind::SingleSig,
    }
}

fn row_to_wallet(
    id: String,
    name: String,
    kind: String,
    descriptor: String,
    change_descriptor: Option<String>,
    created_at_unix: i64,
    last_sync_height: Option<i64>,
    notes: Option<String>,
    network: String,
) -> WalletRecord {
    WalletRecord {
        id: Uuid::parse_str(&id).unwrap_or_else(|_| Uuid::nil()),
        name,
        kind: kind_from_str(&kind),
        descriptor,
        change_descriptor,
        created_at: Utc
            .timestamp_opt(created_at_unix, 0)
            .single()
            .unwrap_or_else(Utc::now),
        last_sync_height: last_sync_height.map(|h| h as u64),
        notes,
        network,
    }
}
