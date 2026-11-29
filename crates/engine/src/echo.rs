use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use keplerfile_core::NormalizedWindowsPath;

#[derive(Debug, Clone)]
pub struct EchoSuppressor {
    ttl: Duration,
    entries: Arc<Mutex<HashMap<NormalizedWindowsPath, Instant>>>,
}

impl EchoSuppressor {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn record(&self, path: &Path) {
        let Ok(norm) = NormalizedWindowsPath::parse(path) else {
            return;
        };
        let now = Instant::now();
        let expires_at = now + self.ttl;
        if let Ok(mut guard) = self.entries.lock() {
            if guard.len() > 256 {
                guard.retain(|_, exp| *exp > now);
            }
            guard.insert(norm, expires_at);
        }
    }

    pub fn should_suppress(&self, path: &Path) -> bool {
        let Ok(norm) = NormalizedWindowsPath::parse(path) else {
            return false;
        };
        let now = Instant::now();
        let Ok(mut guard) = self.entries.lock() else {
            return false;
        };
        guard.retain(|_, exp| *exp > now);
        guard.get(&norm).is_some_and(|exp| *exp > now)
    }

    pub fn active_count(&self) -> usize {
        let now = Instant::now();
        let Ok(mut guard) = self.entries.lock() else {
            return 0;
        };
        guard.retain(|_, exp| *exp > now);
        guard.len()
    }
}
