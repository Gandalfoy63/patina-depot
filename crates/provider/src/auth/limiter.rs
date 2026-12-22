//! Failed sign-in counting per address, with a lockout.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How many failures an address may have in a window before it is locked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub max_failures: u32,
    pub window: Duration,
    pub lockout: Duration,
}

/// Owner sign-in, in every access mode.
pub const OWNER_LOGIN: Policy = Policy {
    max_failures: 10,
    window: Duration::from_secs(15 * 60),
    lockout: Duration::from_secs(15 * 60),
};

/// Client keys on a public Depot.
pub const CLIENT_KEYS_PUBLIC: Policy = OWNER_LOGIN;

/// Client keys on a LAN or tailnet Depot, where a misconfigured launcher is
/// likelier than an attacker.
pub const CLIENT_KEYS_PRIVATE: Policy = Policy {
    max_failures: 30,
    window: Duration::from_secs(15 * 60),
    lockout: Duration::from_secs(60),
};

/// Discord sign-ins started, and codes that did not trade, per address.
pub const DISCORD_LOGIN: Policy = Policy {
    max_failures: 20,
    window: Duration::from_secs(15 * 60),
    lockout: Duration::from_secs(15 * 60),
};

/// Public profile page views per address, found or not: plenty for people,
/// far too few to guess a 256-bit link.
pub const PUBLIC_PAGES: Policy = Policy {
    max_failures: 120,
    window: Duration::from_secs(15 * 60),
    lockout: Duration::from_secs(15 * 60),
};

/// Above this many tracked addresses, stale entries are dropped.
const PRUNE_ABOVE: usize = 10_000;

#[derive(Debug, Clone, Copy)]
struct Entry {
    failures: u32,
    window_start: Instant,
    locked_until: Option<Instant>,
}

#[derive(Debug)]
pub struct Limiter {
    policy: Policy,
    entries: Mutex<HashMap<IpAddr, Entry>>,
}

impl Limiter {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// `Err` holds how long the address must wait.
    pub fn check(&self, address: IpAddr, now: Instant) -> Result<(), Duration> {
        let entries = self.entries.lock().expect("limiter lock is never poisoned");
        match entries.get(&address).and_then(|entry| entry.locked_until) {
            Some(until) if until > now => Err(until - now),
            _ => Ok(()),
        }
    }

    pub fn record_failure(&self, address: IpAddr, now: Instant) {
        let mut entries = self.entries.lock().expect("limiter lock is never poisoned");
        if entries.len() > PRUNE_ABOVE {
            let policy = self.policy;
            entries.retain(|_, entry| {
                now.duration_since(entry.window_start) < policy.window
                    || entry.locked_until.is_some_and(|until| until > now)
            });
        }
        let entry = entries.entry(address).or_insert(Entry {
            failures: 0,
            window_start: now,
            locked_until: None,
        });
        if now.duration_since(entry.window_start) >= self.policy.window {
            *entry = Entry {
                failures: 0,
                window_start: now,
                locked_until: None,
            };
        }
        entry.failures += 1;
        if entry.failures >= self.policy.max_failures {
            entry.locked_until = Some(now + self.policy.lockout);
            entry.failures = 0;
            entry.window_start = now;
            tracing::warn!(%address, "address reached its limit and is locked out for a while");
        }
    }

    pub fn record_success(&self, address: IpAddr) {
        self.entries
            .lock()
            .expect("limiter lock is never poisoned")
            .remove(&address);
    }
}

/// File requests a key may make per minute. A launcher asks once per file
/// and again only to resume, so these leave plenty of room.
pub const DOWNLOADS_PUBLIC: u32 = 120;
pub const DOWNLOADS_PRIVATE: u32 = 1200;
/// Lookups at outside services per key and minute. A launcher filling in a
/// library makes about six per game, one game every two seconds.
pub const LOOKUPS: u32 = 400;
/// Service tests from the settings page, and runs of the diagnostics, per
/// minute: each asks outside services with the owner's keys.
pub const SERVICE_TESTS: u32 = 20;
pub const DIAGNOSTICS: u32 = 6;
const BUDGET_WINDOW: Duration = Duration::from_secs(60);

/// A fixed one-minute window of file requests per client key.
#[derive(Debug)]
pub struct DownloadBudget {
    per_minute: u32,
    windows: Mutex<HashMap<i64, (Instant, u32)>>,
}

impl DownloadBudget {
    pub fn new(per_minute: u32) -> Self {
        Self {
            per_minute,
            windows: Mutex::new(HashMap::new()),
        }
    }

    /// Counts one request. `Err` holds how long the key must wait.
    pub fn take(&self, key_id: i64, now: Instant) -> Result<(), Duration> {
        let mut windows = self.windows.lock().expect("budget lock is never poisoned");
        if windows.len() > PRUNE_ABOVE {
            windows.retain(|_, (start, _)| now.duration_since(*start) < BUDGET_WINDOW);
        }
        let window = windows.entry(key_id).or_insert((now, 0));
        if now.duration_since(window.0) >= BUDGET_WINDOW {
            *window = (now, 0);
        }
        if window.1 >= self.per_minute {
            return Err(BUDGET_WINDOW.saturating_sub(now.duration_since(window.0)));
        }
        window.1 += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: Policy = Policy {
        max_failures: 3,
        window: Duration::from_secs(60),
        lockout: Duration::from_secs(300),
    };

    fn address(last: u8) -> IpAddr {
        IpAddr::from([192, 168, 1, last])
    }

    #[test]
    fn locks_out_after_too_many_failures() {
        let limiter = Limiter::new(POLICY);
        let start = Instant::now();
        for _ in 0..2 {
            limiter.record_failure(address(2), start);
        }
        assert!(limiter.check(address(2), start).is_ok());
        limiter.record_failure(address(2), start);

        let wait = limiter.check(address(2), start).unwrap_err();
        assert_eq!(wait, POLICY.lockout);
        assert!(limiter.check(address(3), start).is_ok());
        assert!(limiter.check(address(2), start + POLICY.lockout).is_ok());
    }

    #[test]
    fn failures_outside_the_window_are_forgotten() {
        let limiter = Limiter::new(POLICY);
        let start = Instant::now();
        limiter.record_failure(address(2), start);
        limiter.record_failure(address(2), start);
        let later = start + POLICY.window;
        limiter.record_failure(address(2), later);
        assert!(limiter.check(address(2), later).is_ok());
    }

    #[test]
    fn download_budget_resets_each_minute() {
        let budget = DownloadBudget::new(2);
        let start = Instant::now();
        assert!(budget.take(1, start).is_ok());
        assert!(budget.take(1, start).is_ok());
        assert!(budget.take(1, start).is_err());
        assert!(budget.take(2, start).is_ok(), "keys have separate budgets");
        assert!(budget.take(1, start + BUDGET_WINDOW).is_ok());
    }

    #[test]
    fn success_clears_the_count() {
        let limiter = Limiter::new(POLICY);
        let start = Instant::now();
        limiter.record_failure(address(2), start);
        limiter.record_failure(address(2), start);
        limiter.record_success(address(2));
        limiter.record_failure(address(2), start);
        assert!(limiter.check(address(2), start).is_ok());
    }
}
