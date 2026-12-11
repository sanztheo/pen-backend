//! Redis access — cache, rate limiting, queues. Port of `src/lib/redis.ts`.

use anyhow::{Context, Result};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde::{de::DeserializeOwned, Serialize};

#[derive(Clone)]
pub struct RedisStore {
    pub manager: ConnectionManager,
}

impl RedisStore {
    pub async fn connect(redis_url: &str) -> Result<Self> {
        let client = redis::Client::open(redis_url).context("invalid REDIS_URL")?;
        let manager = ConnectionManager::new(client)
            .await
            .context("redis connect")?;
        Ok(Self { manager })
    }

    pub async fn get_json<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let mut conn = self.manager.clone();
        let raw: Option<String> = conn.get(key).await?;
        match raw {
            None => Ok(None),
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
        }
    }

    pub async fn set_json<T: Serialize>(&self, key: &str, value: &T, ttl_seconds: Option<u64>) -> Result<()> {
        let mut conn = self.manager.clone();
        let payload = serde_json::to_string(value)?;
        match ttl_seconds {
            Some(ttl) => {
                let _: () = redis::cmd("SET")
                    .arg(key)
                    .arg(payload)
                    .arg("EX")
                    .arg(ttl)
                    .query_async(&mut conn)
                    .await?;
            }
            None => {
                let _: () = conn.set(key, payload).await?;
            }
        }
        Ok(())
    }

    pub async fn delete(&self, keys: &[String]) -> Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut conn = self.manager.clone();
        let _: i64 = redis::cmd("DEL").arg(keys).query_async(&mut conn).await?;
        Ok(())
    }

    /// Atomically increment a counter and set its TTL on first hit.
    /// Returns the post-increment value.
    pub async fn incr_with_ttl(&self, key: &str, ttl_seconds: u64) -> Result<u64> {
        let mut conn = self.manager.clone();
        let script = redis::Script::new(
            r#"
            local v = redis.call('INCR', KEYS[1])
            if v == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end
            return v
            "#,
        );
        let value: u64 = script.key(key).arg(ttl_seconds).invoke_async(&mut conn).await?;
        Ok(value)
    }

    /// Sliding-window rate limit: returns (allowed, current_count).
    pub async fn rate_limit(&self, key: &str, limit: u64, window_seconds: u64) -> Result<(bool, u64)> {
        let count = self.incr_with_ttl(key, window_seconds).await?;
        Ok((count <= limit, count))
    }

    pub async fn expire(&self, key: &str, ttl_seconds: u64) -> Result<()> {
        let mut conn = self.manager.clone();
        let _: bool = conn.expire(key, ttl_seconds as i64).await?;
        Ok(())
    }

    // ── Queue primitives (BullMQ replacement) ───────────────────────────────

    /// Push a job payload onto a Redis list queue.
    pub async fn enqueue(&self, queue: &str, payload: &serde_json::Value) -> Result<()> {
        let mut conn = self.manager.clone();
        let _: i64 = conn.rpush(format!("queue:{queue}"), payload.to_string()).await?;
        Ok(())
    }

    /// Blocking pop of the next job (BRPOP). Returns None on timeout.
    pub async fn dequeue(&self, queue: &str, timeout_seconds: f64) -> Result<Option<serde_json::Value>> {
        let mut conn = self.manager.clone();
        let item: Option<(String, String)> = redis::cmd("BLPOP")
            .arg(format!("queue:{queue}"))
            .arg(timeout_seconds)
            .query_async(&mut conn)
            .await?;
        match item {
            None => Ok(None),
            Some((_, raw)) => Ok(Some(serde_json::from_str(&raw)?)),
        }
    }

    /// Schedule a delayed job via a sorted set (score = unix time).
    pub async fn enqueue_delayed(
        &self,
        queue: &str,
        payload: &serde_json::Value,
        run_at_unix: i64,
    ) -> Result<()> {
        let mut conn = self.manager.clone();
        let _: () = redis::cmd("ZADD")
            .arg(format!("queue:{queue}:delayed"))
            .arg(run_at_unix)
            .arg(payload.to_string())
            .query_async(&mut conn)
            .await?;
        Ok(())
    }

    /// Move due delayed jobs into the live queue.
    pub async fn promote_delayed(&self, queue: &str, now_unix: i64) -> Result<u64> {
        let mut conn = self.manager.clone();
        let script = redis::Script::new(
            r#"
            local jobs = redis.call('ZRANGEBYSCORE', KEYS[1], '-inf', ARGV[1], 'LIMIT', 0, 50)
            for _, job in ipairs(jobs) do
                redis.call('ZREM', KEYS[1], job)
                redis.call('RPUSH', KEYS[2], job)
            end
            return #jobs
            "#,
        );
        let moved: u64 = script
            .key(format!("queue:{queue}:delayed"))
            .key(format!("queue:{queue}"))
            .arg(now_unix)
            .invoke_async(&mut conn)
            .await?;
        Ok(moved)
    }

    /// Invalidate the BlockNote AI context cache (see `invalidateBlockNoteCache`).
    pub async fn invalidate_blocknote_cache(&self, page_id: &str) -> Result<()> {
        let mut conn = self.manager.clone();
        let pattern = format!("blocknote:context:{page_id}*");
        let keys: Vec<String> = redis::cmd("KEYS")
            .arg(&pattern)
            .query_async(&mut conn)
            .await?;
        if !keys.is_empty() {
            let _: i64 = redis::cmd("DEL").arg(&keys).query_async(&mut conn).await?;
        }
        tracing::debug!(%page_id, "[REDIS] BlockNote cache invalidated");
        Ok(())
    }

    pub async fn ping(&self) -> Result<bool> {
        let mut conn = self.manager.clone();
        let pong: String = redis::cmd("PING").query_async(&mut conn).await?;
        Ok(pong == "PONG")
    }
}
