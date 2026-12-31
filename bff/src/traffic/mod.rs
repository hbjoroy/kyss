//! Read-through caches only. No timer, persisted search history or subscriber list.
pub(crate) mod geometry;
pub mod roads;

use serde::de::DeserializeOwned;
use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{OnceCell, Semaphore};

struct Entry<V> {
    created: Instant,
    value: OnceCell<Option<Arc<V>>>,
}

pub struct Cache<K, V> {
    slots: Mutex<HashMap<K, Arc<Entry<V>>>>,
    ttl: Duration,
    keep: fn(&V) -> bool,
    capacity: usize,
    inflight: Semaphore,
}

impl<K: Eq + Hash + Clone, V> Cache<K, V> {
    pub fn new(seconds: u64, capacity: usize, parallel: usize) -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
            ttl: Duration::from_secs(seconds),
            keep: |_| false,
            capacity,
            inflight: Semaphore::new(parallel),
        }
    }

    /// Respect a provider's next update time even after the minimum TTL.
    pub fn keep_while(mut self, keep: fn(&V) -> bool) -> Self {
        self.keep = keep;
        self
    }

    pub async fn get(&self, key: K, load: impl Future<Output = Option<V>>) -> Option<Arc<V>> {
        let entry = {
            let mut slots = self.slots.lock().ok()?;
            slots.retain(|_, e| {
                let lifetime = if matches!(e.value.get(), Some(None)) {
                    Duration::from_secs(8)
                } else {
                    self.ttl
                };
                e.created.elapsed() < lifetime
                    || matches!(e.value.get(), Some(Some(v)) if (self.keep)(v))
            });
            if slots.len() >= self.capacity && !slots.contains_key(&key) {
                let oldest = slots
                    .iter()
                    .filter(|(_, e)| e.value.initialized())
                    .min_by_key(|(_, e)| e.created)
                    .map(|(k, _)| k.clone())?;
                slots.remove(&oldest);
            }
            slots
                .entry(key)
                .or_insert_with(|| {
                    Arc::new(Entry {
                        created: Instant::now(),
                        value: OnceCell::new(),
                    })
                })
                .clone()
        };
        entry
            .value
            .get_or_init(|| async {
                let _permit = self.inflight.try_acquire().ok()?;
                load.await.map(Arc::new)
            })
            .await
            .clone()
    }
}

/// Bound decoded response size even when the upstream uses chunked encoding.
pub async fn read_json<T: DeserializeOwned>(req: reqwest::RequestBuilder) -> Option<T> {
    read_bounded(req, 1_500_000).await
}

pub async fn read_bounded<T: DeserializeOwned>(
    req: reqwest::RequestBuilder,
    max: usize,
) -> Option<T> {
    let mut res = req.send().await.ok()?.error_for_status().ok()?;
    let mut buf = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if buf.len() + chunk.len() > max {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn coalesces_bounds_and_expires_without_refreshing_on_read() {
        let c = Cache::new(60, 1, 1);
        let (a, b) = tokio::join!(biased;
            c.get("A",async {tokio::task::yield_now().await;Some(1)}),
            c.get("A",async {Some(2)}));
        assert_eq!(a, b);
        assert_eq!(a.as_deref(), Some(&1));
        assert_eq!(c.get("B", async { Some(3) }).await.as_deref(), Some(&3));
        assert_eq!(c.slots.lock().unwrap().len(), 1);
        let provider = Cache::new(0, 2, 1).keep_while(|v| *v == 1);
        provider.get("A", async { Some(1) }).await;
        assert_eq!(
            provider.get("A", async { Some(2) }).await.as_deref(),
            Some(&1)
        );
        let expiring = Cache::new(0, 2, 1);
        expiring.get("A", async { Some(1) }).await;
        assert_eq!(
            expiring.get("A", async { Some(2) }).await.as_deref(),
            Some(&2)
        );
    }
}
