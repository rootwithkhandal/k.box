//! Built-in sync stage profiler.
//!
//! Records wall-clock durations for each sync page (`fetch`, `parse`, `store`, `total`) and logs
//! concise timing summaries via `log::info!` so slowness in network vs MIME parsing vs SQLite is
//! immediately visible without logging subjects, senders, or credentials.

use std::time::Duration;

use kbox_core::contract::model::AccountId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageProfile {
    pub account: AccountId,
    pub full: bool,
    pub items: usize,
    pub fetch: Duration,
    pub parse: Duration,
    pub store: Duration,
}

impl PageProfile {
    pub fn total(&self) -> Duration {
        self.fetch
            .saturating_add(self.parse)
            .saturating_add(self.store)
    }

    /// Formats a safe, content-free diagnostic line.
    pub fn format_line(&self) -> String {
        let mode = if self.full { "full" } else { "delta" };
        format!(
            "sync profile account={} mode={} items={} fetch_ms={} parse_ms={} store_ms={} total_ms={}",
            self.account.0,
            mode,
            self.items,
            self.fetch.as_millis(),
            self.parse.as_millis(),
            self.store.as_millis(),
            self.total().as_millis(),
        )
    }

    /// Logs every full page or any delta page taking at least 150 ms.
    pub fn log_if_interesting(&self) {
        if self.full || self.total() >= Duration::from_millis(150) || self.items > 0 {
            log::info!("{}", self.format_line());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_stage_breakdown_without_content() {
        let p = PageProfile {
            account: AccountId(7),
            full: true,
            items: 20,
            fetch: Duration::from_millis(420),
            parse: Duration::from_millis(18),
            store: Duration::from_millis(12),
        };
        assert_eq!(p.total(), Duration::from_millis(450));
        assert_eq!(
            p.format_line(),
            "sync profile account=7 mode=full items=20 fetch_ms=420 parse_ms=18 store_ms=12 total_ms=450"
        );
    }
}
