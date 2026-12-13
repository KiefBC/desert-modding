//! A game callback takes one coherent copy or skips this invocation.
//! No lock is held while reading records, logging, or calling the game.
use std::sync::RwLock;

pub struct LiveConfig<T>(RwLock<Option<T>>);

impl<T> LiveConfig<T> {
    pub const fn new() -> Self { Self(RwLock::new(None)) }
}

impl<T> Default for LiveConfig<T> {
    fn default() -> Self { Self::new() }
}

impl<T: Clone + Default> LiveConfig<T> {
    pub fn publish(&self, value: &T) {
        let next = value.clone();
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Some(next);
    }

    pub fn try_load(&self) -> Option<T> {
        Some(self.0.try_read().ok()?.clone().unwrap_or_default())
    }

    /// Blocking read for the publishing worker only.
    pub fn load(&self) -> T {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_skips_a_publication_in_progress() {
        let live = LiveConfig::new();
        live.publish(&(true, 2));
        let guard = live.0.write().unwrap();
        assert_eq!(live.try_load(), None);
        drop(guard);
        live.publish(&(false, 10));
        assert_eq!(live.try_load(), Some((false, 10)));
    }
}
