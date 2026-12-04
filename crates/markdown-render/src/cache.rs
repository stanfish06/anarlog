use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{LazyLock, Mutex};

/// Process-wide memo for expensive renders (math, diagrams, highlighting), shared across notes and
/// renders. Cleared wholesale when it grows past its limit, as the reference preview does: notes
/// rarely hold that many distinct formulas, and clearing keeps the policy trivial.
pub struct Cache<K, V> {
    limit: usize,
    map: LazyLock<Mutex<HashMap<K, V>>>,
}

impl<K: Eq + Hash, V: Clone> Cache<K, V> {
    pub const fn new(limit: usize) -> Self {
        Self {
            limit,
            map: LazyLock::new(|| Mutex::new(HashMap::new())),
        }
    }

    /// The value for `key`, computing it outside the lock so concurrent renders do not wait on
    /// each other's slow work.
    pub fn get_or_insert_with(&self, key: K, make: impl FnOnce() -> V) -> V {
        if let Some(value) = self.lock().get(&key) {
            return value.clone();
        }
        let value = make();
        let mut map = self.lock();
        if map.len() >= self.limit {
            map.clear();
        }
        map.insert(key, value.clone());
        value
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<K, V>> {
        // A panic while holding the lock cannot leave the map half-written, so keep using it.
        self.map.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}
