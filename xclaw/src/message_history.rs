use std::{
    str::FromStr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use tokio::sync::{Mutex, broadcast};

use crate::{
    event::{MessageEvent, MessageRecord},
    types::InboundWeixinMessage,
};

pub const ACTOR_MAIN: i64 = 1000;
pub const ACTOR_WX_CHANNEL: i64 = 1001;
pub const ACTOR_CODEX: i64 = 1002;

const ID_SEQUENCE_MASK: i64 = 0x3ff;
const MAX_INSERT_ATTEMPTS: usize = 8;

#[derive(Clone)]
pub struct MessageHistory {
    pool: SqlitePool,
    id_generator: Arc<Mutex<MessageIdGenerator>>,
    events_tx: broadcast::Sender<MessageEvent>,
}

#[derive(Clone, Copy, Debug)]
pub enum MessageCursor {
    Latest,
    Before(i64),
    After(i64),
}

#[derive(Clone, Debug)]
pub struct NewMessage {
    pub kind: String,
    pub message_id: Option<String>,
    pub sender_id: i64,
    pub recipient_id: i64,
    pub text: String,
    pub has_media: bool,
    pub raw_json: Option<String>,
    pub channel_timestamp: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct MessagePage {
    pub records: Vec<MessageRecord>,
    pub has_more: bool,
}

#[derive(Debug, Default)]
struct MessageIdGenerator {
    last_second: i64,
    sequence: i64,
}

impl MessageHistory {
    pub async fn open(
        history_dir: &str,
        events_tx: broadcast::Sender<MessageEvent>,
    ) -> Result<Self> {
        let db_path = format!("{history_dir}/message.db");
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{db_path}"))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .with_context(|| format!("failed to open message history database at {db_path}"))?;
        let history = Self {
            pool,
            id_generator: Arc::new(Mutex::new(MessageIdGenerator::default())),
            events_tx,
        };
        history.init().await?;
        Ok(history)
    }

    pub async fn record(&self, message: NewMessage) -> Result<MessageRecord> {
        let mut last_error = None;
        for _ in 0..MAX_INSERT_ATTEMPTS {
            let id = self.next_id().await;
            let result = self.insert(id, &message).await;
            match result {
                Ok(record) => {
                    let _ = self.events_tx.send(MessageEvent::Recorded {
                        message: record.clone(),
                    });
                    return Ok(record);
                }
                Err(err) if is_sqlite_primary_key_collision(&err) => {
                    last_error = Some(err);
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("message id collision retry exhausted")))
    }

    pub async fn query(&self, cursor: MessageCursor, limit: usize) -> Result<MessagePage> {
        let limit = limit.clamp(1, 500) as i64;
        let query_limit = limit + 1;
        let mut records = match cursor {
            MessageCursor::Latest => {
                sqlx::query(
                    "select id, kind, message_id, sender_id, recipient_id, text, has_media, channel_timestamp \
                     from messages order by id desc limit ?",
                )
                .bind(query_limit)
                .fetch_all(&self.pool)
                .await?
            }
            MessageCursor::Before(id) => {
                sqlx::query(
                    "select id, kind, message_id, sender_id, recipient_id, text, has_media, channel_timestamp \
                     from messages where id < ? order by id desc limit ?",
                )
                .bind(id)
                .bind(query_limit)
                .fetch_all(&self.pool)
                .await?
            }
            MessageCursor::After(id) => {
                sqlx::query(
                    "select id, kind, message_id, sender_id, recipient_id, text, has_media, channel_timestamp \
                     from messages where id > ? order by id asc limit ?",
                )
                .bind(id)
                .bind(query_limit)
                .fetch_all(&self.pool)
                .await?
            }
        }
        .into_iter()
        .map(row_to_record)
        .collect::<Result<Vec<_>>>()?;

        let has_more = records.len() > limit as usize;
        if has_more {
            records.truncate(limit as usize);
        }

        if matches!(cursor, MessageCursor::Latest | MessageCursor::Before(_)) {
            records.reverse();
        }
        Ok(MessagePage { records, has_more })
    }

    pub fn spawn_record(&self, message: NewMessage) {
        let history = self.clone();
        tokio::spawn(async move {
            if let Err(err) = history.record(message).await {
                tracing::error!(error = %err, "failed to record message history");
            }
        });
    }

    pub fn inbound_channel_message(message: &InboundWeixinMessage) -> NewMessage {
        NewMessage {
            kind: "channel_inbound".to_string(),
            message_id: Some(message.message_id.clone()).filter(|value| !value.is_empty()),
            sender_id: ACTOR_WX_CHANNEL,
            recipient_id: ACTOR_MAIN,
            text: message.text.clone(),
            has_media: message.has_media,
            raw_json: raw_json_from_message(message),
            channel_timestamp: message.timestamp,
        }
    }

    pub fn codex_input(text: &str) -> NewMessage {
        NewMessage {
            kind: "codex_input".to_string(),
            message_id: None,
            sender_id: ACTOR_MAIN,
            recipient_id: ACTOR_CODEX,
            text: text.to_string(),
            has_media: false,
            raw_json: None,
            channel_timestamp: None,
        }
    }

    pub fn codex_output(text: &str) -> NewMessage {
        NewMessage {
            kind: "codex_output".to_string(),
            message_id: None,
            sender_id: ACTOR_CODEX,
            recipient_id: ACTOR_MAIN,
            text: text.to_string(),
            has_media: false,
            raw_json: None,
            channel_timestamp: None,
        }
    }

    pub fn channel_outbound(text: &str) -> NewMessage {
        NewMessage {
            kind: "channel_outbound".to_string(),
            message_id: None,
            sender_id: ACTOR_MAIN,
            recipient_id: ACTOR_WX_CHANNEL,
            text: text.to_string(),
            has_media: false,
            raw_json: None,
            channel_timestamp: None,
        }
    }

    async fn init(&self) -> Result<()> {
        sqlx::query(
            "create table if not exists messages (
                id integer primary key,
                kind text not null,
                message_id text,
                sender_id integer not null,
                recipient_id integer not null,
                text text not null,
                has_media integer not null default 0,
                raw_json text,
                channel_timestamp integer
            )",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn insert(&self, id: i64, message: &NewMessage) -> Result<MessageRecord> {
        sqlx::query(
            "insert into messages (
                id, kind, message_id, sender_id, recipient_id, text, has_media, raw_json, channel_timestamp
             ) values (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&message.kind)
        .bind(&message.message_id)
        .bind(message.sender_id)
        .bind(message.recipient_id)
        .bind(&message.text)
        .bind(if message.has_media { 1_i64 } else { 0_i64 })
        .bind(&message.raw_json)
        .bind(message.channel_timestamp)
        .execute(&self.pool)
        .await?;

        Ok(MessageRecord {
            id,
            kind: message.kind.clone(),
            message_id: message.message_id.clone(),
            sender_id: message.sender_id,
            recipient_id: message.recipient_id,
            text: message.text.clone(),
            has_media: message.has_media,
            channel_timestamp: message.channel_timestamp,
        })
    }

    async fn next_id(&self) -> i64 {
        self.id_generator.lock().await.next_id()
    }
}

impl MessageIdGenerator {
    fn next_id(&mut self) -> i64 {
        let now = unix_seconds();
        let second = now.max(self.last_second);
        if second == self.last_second {
            self.sequence += 1;
            if self.sequence > ID_SEQUENCE_MASK {
                self.last_second += 1;
                self.sequence = 0;
            }
        } else {
            self.last_second = second;
            self.sequence = 0;
        }
        (self.last_second << 10) + self.sequence
    }
}

fn row_to_record(row: sqlx::sqlite::SqliteRow) -> Result<MessageRecord> {
    Ok(MessageRecord {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        message_id: row.try_get("message_id")?,
        sender_id: row.try_get("sender_id")?,
        recipient_id: row.try_get("recipient_id")?,
        text: row.try_get("text")?,
        has_media: row.try_get::<i64, _>("has_media")? != 0,
        channel_timestamp: row.try_get("channel_timestamp")?,
    })
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

fn raw_json_from_message(message: &InboundWeixinMessage) -> Option<String> {
    message
        .raw
        .as_ref()
        .and_then(value_to_string)
        .or_else(|| value_to_string(message))
}

fn value_to_string(value: impl serde::Serialize) -> Option<String> {
    serde_json::to_string(&value).ok()
}

fn is_sqlite_primary_key_collision(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<sqlx::Error>()
        .and_then(|error| match error {
            sqlx::Error::Database(database_error) => Some(database_error),
            _ => None,
        })
        .map(|database_error| database_error.is_unique_violation())
        .unwrap_or(false)
}
