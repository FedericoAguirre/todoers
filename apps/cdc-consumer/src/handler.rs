//! Handler seam between the reliable read loop and the future analytical sink.
//!
//! In 020 the only implementation is [`LoggingHandler`]: it prints one
//! structured line per event and maintains counters. A future sink implements
//! [`ChangeHandler`] without changing group creation, pending recovery, ACK
//! discipline, or shutdown.

use todo_domain::ChangeEvent;

/// Counters maintained by the placeholder handler.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HandlerCounters {
    pub processed: usize,
    pub malformed: usize,
}

/// Receives each successfully parsed `ChangeEvent` with its Redis stream
/// entry ID. The consumer acknowledges an entry only after this returns
/// `Ok(())`; `Err` leaves it pending for redelivery (at-least-once).
#[allow(async_fn_in_trait)]
pub trait ChangeHandler {
    async fn handle(&mut self, entry_id: &str, event: &ChangeEvent) -> Result<(), String>;

    /// Optional hook mirroring the poison-entry counter; the consumer always
    /// logs the malformed entry and ACKs it after calling this.
    fn record_malformed(&mut self, _entry_id: &str, _reason: &str) {}
}

/// Render one event as a single structured log line. String fields use debug
/// formatting so newlines or quotes in descriptions cannot split the line.
pub fn format_event_line(entry_id: &str, event: &ChangeEvent) -> String {
    format!(
        "event stream_id={} ts={} op={} todo_id={} date={:?} priority={} todo={:?} category={:?} is_done={} time_minutes={} cloned_from={} source={}",
        entry_id,
        event.ts_ms,
        event.op.as_str(),
        event.todo_id,
        event.date,
        event.priority,
        event.todo,
        event.category,
        event.is_done,
        event.time_minutes,
        event
            .cloned_from
            .map(|id| id.to_string())
            .unwrap_or_else(|| "-".to_string()),
        event.source.as_str(),
    )
}

/// Structured log for a stream entry that failed schema validation. The
/// caller ACKs it; this line is the audit trail for the skipped poison entry.
pub fn log_malformed(entry_id: &str, reason: &str) {
    println!("malformed_entry stream_id={entry_id} reason={reason:?} acked=true");
}

/// Placeholder handler for 020: one structured line per event and counters.
/// The future sink replaces this by implementing `ChangeHandler`.
#[derive(Default)]
pub struct LoggingHandler {
    counters: HandlerCounters,
}

impl LoggingHandler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn counters(&self) -> HandlerCounters {
        self.counters
    }
}

impl ChangeHandler for LoggingHandler {
    async fn handle(&mut self, entry_id: &str, event: &ChangeEvent) -> Result<(), String> {
        println!("{}", format_event_line(entry_id, event));
        self.counters.processed += 1;
        Ok(())
    }

    fn record_malformed(&mut self, _entry_id: &str, _reason: &str) {
        self.counters.malformed += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use todo_domain::{ChangeEvent, ChangeOp, ChangeSource};

    fn sample() -> ChangeEvent {
        ChangeEvent {
            ts_ms: 1_766_000_000_123,
            op: ChangeOp::Updated,
            todo_id: 7,
            date: "2026-12-16".to_string(),
            priority: 2,
            todo: "Revisar\n\"CDC\" — café".to_string(),
            category: "Work".to_string(),
            is_done: false,
            time_minutes: 45,
            cloned_from: None,
            source: ChangeSource::App,
        }
    }

    #[tokio::test]
    async fn logging_handler_counts_processed_and_malformed_entries() {
        let mut handler = LoggingHandler::new();
        assert_eq!(
            handler.counters(),
            HandlerCounters {
                processed: 0,
                malformed: 0
            }
        );

        handler.handle("1-0", &sample()).await.unwrap();
        handler.record_malformed("2-0", "missing field: time_minutes");
        assert_eq!(
            handler.counters(),
            HandlerCounters {
                processed: 1,
                malformed: 1
            }
        );
    }

    #[test]
    fn event_line_is_structured_and_single_line() {
        let line = format_event_line("1700000000000-0", &sample());
        assert!(!line.contains('\n'));
        assert!(line.contains("stream_id=1700000000000-0"));
        assert!(line.contains("op=updated"));
        assert!(line.contains("todo_id=7"));
        assert!(line.contains("time_minutes=45"));
        assert!(line.contains("cloned_from=-"));
        assert!(line.contains("source=app"));
    }
}
