//! Locking shared state between the UI thread, the monitor worker and the
//! location thread.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Lock `m`, recovering if another thread panicked while holding it.
///
/// Everything we share is plain data (numbers, flags, a finished result) that
/// is written in single assignments, so a panic elsewhere cannot leave it
/// half-updated. Carrying on with the last value is the right recovery; the
/// alternative, propagating the panic, would take the tray icon down with it.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn recovers_after_a_panicking_holder() {
        let m = Arc::new(Mutex::new(5));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = m2.lock();
            panic!("worker failed");
        })
        .join();
        assert!(m.is_poisoned());
        assert_eq!(*lock(&m), 5);
    }
}
