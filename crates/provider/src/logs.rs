//! The Depot's log: written to standard output, and its latest warnings and
//! errors kept in memory for the Diagnostics page. They are cleaned of
//! secrets on the way in, and again when read, since a secret may have been
//! saved after a line was logged.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

use patina_core::depot_settings::{LogLevel, LogLine};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer, Registry, reload};

use crate::db::now_seconds;
use crate::redact;

const KEPT_LINES: usize = 200;
const MAX_MESSAGE_CHARS: usize = 600;
const OWN_TARGET: &str = "patina_depot";

const PLAIN_LEVELS: [&str; 5] = ["error", "warn", "info", "debug", "trace"];
/// Libraries that write whole messages of a connection when they are asked
/// for detail. The first of Discord's holds the bot token.
const NEVER_DETAILED: [&str; 3] = ["tungstenite", "tokio_tungstenite", "serenity"];

/// What standard output shows. More detail than `info` is about the Depot,
/// not about the libraries it uses, which log what they send.
fn filter_of(level: &str) -> EnvFilter {
    let level = level.trim();
    let plain = PLAIN_LEVELS
        .iter()
        .find(|plain| level.eq_ignore_ascii_case(plain));
    let directives = match plain {
        Some(plain @ (&"debug" | &"trace")) => format!("info,{OWN_TARGET}={plain}"),
        Some(plain) => (*plain).to_owned(),
        // A finer filter from the server's environment. The last directive
        // for a target counts.
        None => NEVER_DETAILED
            .iter()
            .fold(level.to_owned(), |filter, library| {
                format!("{filter},{library}=info")
            }),
    };
    EnvFilter::new(directives)
}

#[derive(Default)]
struct Kept {
    lines: VecDeque<LogLine>,
    next_id: u64,
    secrets: Vec<String>,
}

#[derive(Default)]
pub struct Logs {
    kept: Mutex<Kept>,
    filter: OnceLock<reload::Handle<EnvFilter, Registry>>,
}

impl Logs {
    /// Starts logging for the whole process.
    pub fn install(self: &Arc<Self>, filter: &str) {
        let (filter, handle) = reload::Layer::new(filter_of(filter));
        let output = tracing_subscriber::fmt::layer()
            // Colour codes would sit inside the words that are looked at.
            .with_ansi(false)
            .with_writer(CleanOutput(self.clone()));
        tracing_subscriber::registry()
            .with(output.with_filter(filter))
            .with(Buffer(self.clone()).with_filter(LevelFilter::WARN))
            .init();
        // Set once: `init` panics on a second call before this could fail.
        let _ = self.filter.set(handle);
    }

    /// Changes what standard output shows. Nothing to do before `install`.
    pub fn set_filter(&self, filter: &str) {
        if let Some(handle) = self.filter.get()
            && let Err(error) = handle.reload(filter_of(filter))
        {
            tracing::error!(%error, "could not change the log level");
        }
    }

    /// Values to look for in every line. Kept until the process ends: an
    /// older secret may still work somewhere.
    pub fn hide(&self, secrets: impl IntoIterator<Item = String>) {
        let mut kept = self.kept.lock().expect("never poisoned");
        for secret in secrets {
            if !kept.secrets.contains(&secret) {
                kept.secrets.push(secret);
            }
        }
        // Longest first, so one inside another leaves no remainder.
        kept.secrets
            .sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    }

    pub fn clean(&self, text: &str) -> String {
        redact::text(text, &self.kept.lock().expect("never poisoned").secrets)
    }

    /// Newest first.
    pub fn recent(&self, level: Option<LogLevel>, search: Option<&str>) -> Vec<LogLine> {
        let search = search.map(str::to_lowercase);
        let kept = self.kept.lock().expect("never poisoned");
        kept.lines
            .iter()
            .rev()
            .filter(|line| level.is_none_or(|level| line.level == level))
            .map(|line| LogLine {
                message: redact::text(&line.message, &kept.secrets),
                ..line.clone()
            })
            .filter(|line| {
                search.as_deref().is_none_or(|search| {
                    line.message.to_lowercase().contains(search)
                        || line.source.to_lowercase().contains(search)
                })
            })
            .collect()
    }

    fn keep(&self, level: LogLevel, source: &str, message: &str) {
        let mut kept = self.kept.lock().expect("never poisoned");
        let message = redact::text(message, &kept.secrets);
        let id = kept.next_id;
        kept.next_id += 1;
        if kept.lines.len() == KEPT_LINES {
            kept.lines.pop_front();
        }
        kept.lines.push_back(LogLine {
            id,
            at: now_seconds(),
            level,
            source: source.to_owned(),
            message: message.chars().take(MAX_MESSAGE_CHARS).collect(),
        });
    }
}

/// Standard output, under the same rule as the page: people paste both.
struct CleanOutput(Arc<Logs>);

impl<'output> MakeWriter<'output> for CleanOutput {
    type Writer = CleanLine<'output>;

    fn make_writer(&'output self) -> Self::Writer {
        CleanLine(&self.0)
    }
}

/// Gets one whole event at a time.
struct CleanLine<'output>(&'output Logs);

impl Write for CleanLine<'_> {
    fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
        let clean = self.0.clean(&String::from_utf8_lossy(line));
        std::io::stdout().write_all(clean.as_bytes())?;
        Ok(line.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::stdout().flush()
    }
}

/// The tracing layer that fills [`Logs`].
pub struct Buffer(pub Arc<Logs>);

#[derive(Default)]
struct Fields {
    message: String,
    others: String,
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        // Writing to a string cannot fail.
        let _ = if field.name() == "message" {
            write!(self.message, "{value:?}")
        } else {
            write!(self.others, " {}={value:?}", field.name())
        };
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        let _ = if field.name() == "message" {
            write!(self.message, "{value}")
        } else {
            write!(self.others, " {}={value}", field.name())
        };
    }
}

impl<S: Subscriber> Layer<S> for Buffer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => LogLevel::Error,
            Level::WARN => LogLevel::Warning,
            _ => return,
        };
        let mut fields = Fields::default();
        event.record(&mut fields);
        let target = event.metadata().target();
        let source = target
            .strip_prefix(OWN_TARGET)
            .map(|rest| rest.trim_start_matches("::"))
            .filter(|rest| !rest.is_empty())
            .unwrap_or(target);
        self.0.keep(
            level,
            source,
            &format!("{}{}", fields.message, fields.others),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_recent_warnings_without_secrets() {
        let logs = Arc::new(Logs::default());
        logs.hide(["fake-steam-key".to_owned()]);
        let subscriber = tracing_subscriber::registry().with(Buffer(logs.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("not kept");
            tracing::warn!(
                reason = "fake-steam-key",
                "refused http://a:b@host/x?apikey=1"
            );
            tracing::error!(code = 7, "disk full, later-secret");
            for index in 0..KEPT_LINES {
                tracing::warn!(index, "filler");
            }
            tracing::error!("one more, later-secret");
        });
        let all = logs.recent(None, None);
        assert_eq!(all.len(), KEPT_LINES);
        assert_eq!(all[0].source, "logs::tests");
        assert_eq!(logs.recent(Some(LogLevel::Error), None).len(), 1);
        assert_eq!(logs.recent(None, Some("FILLER index=199")).len(), 1);
        // A secret saved later is removed from older lines too.
        logs.hide(["later-secret".to_owned()]);
        assert_eq!(logs.recent(None, None)[0].message, "one more, [hidden]");
    }

    #[test]
    fn detail_is_about_the_depot_only() {
        let shows = |filter: &str, record: fn()| {
            let logs = Arc::new(Mutex::new(Vec::new()));
            let writer = {
                let logs = logs.clone();
                move || Shared(logs.clone())
            };
            let subscriber = tracing_subscriber::registry().with(
                tracing_subscriber::fmt::layer()
                    .with_writer(writer)
                    .with_filter(filter_of(filter)),
            );
            tracing::subscriber::with_default(subscriber, record);
            !logs.lock().unwrap().is_empty()
        };
        let frame = || tracing::trace!(target: "tungstenite::protocol::frame", "writing frame");
        let own = || tracing::trace!(target: "patina_depot::live", "own detail");
        let library = || tracing::debug!(target: "hyper::proto", "library detail");
        for filter in ["trace", "TRACE", "trace,patina_depot=trace"] {
            assert!(!shows(filter, frame), "{filter}");
            assert!(shows(filter, own), "{filter}");
        }
        assert!(!shows("trace", library) && !shows("debug", own));
        assert!(shows("hyper=debug", library), "a finer filter still works");
    }

    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(line)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_line_is_clean_when_it_is_kept() {
        let logs = Arc::new(Logs::default());
        logs.hide(["fake-steam-key".to_owned()]);
        let subscriber = tracing_subscriber::registry().with(Buffer(logs.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(
                reason = "fake-steam-key",
                "refused http://a:b@host/x?apikey=1"
            );
        });
        let kept = logs.kept.lock().unwrap();
        assert_eq!(
            kept.lines[0].message,
            "refused http://host/... reason=[hidden]"
        );
    }
}
