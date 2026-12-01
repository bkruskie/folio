//! Transactional outbox dispatch (ADR-0008).
//!
//! Events are written in the same transaction as the change that caused them. After commit,
//! undelivered events are handed to every subscriber in sequence order and then marked
//! delivered. Delivery is **at-least-once**: if the process stops between delivery and
//! marking, the event is delivered again, so subscribers must deduplicate by event ID or
//! by sequence number (the UI client does both).

use rusqlite::{params, Connection};

use csm::{EventDelivery, EventEnvelope};

/// Append an event to the outbox of the database `conn` belongs to. Call inside the transaction
/// that made the change.
pub fn write(conn: &Connection, ev: &EventEnvelope) -> rusqlite::Result<()> {
    let json = serde_json::to_string(ev).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    conn.execute(
        "INSERT INTO outbox (event_id, envelope, created_at) VALUES (?1, ?2, ?3)",
        params![ev.event_id.to_string(), json, csm::now_ms()],
    )?;
    Ok(())
}

pub trait Subscriber {
    /// Receive one event. Returning `Err` stops this dispatch pass; the event stays
    /// undelivered and is retried on the next pass.
    fn deliver(&mut self, delivery: &EventDelivery) -> Result<(), String>;

    /// Called once at the end of every dispatch pass, before its events are marked delivered.
    /// A subscriber that rebuilds something expensive (the graph) does it here, once per pass
    /// instead of once per event. Returning `Err` leaves the whole pass undelivered, so it is
    /// retried on the next pass.
    fn flush(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Deliver all undelivered events from `conn`'s outbox. Returns how many were delivered.
pub fn dispatch_pending(
    conn: &Connection,
    stream: &str,
    subscribers: &mut [&mut dyn Subscriber],
) -> rusqlite::Result<usize> {
    let pending: Vec<(i64, String)> = {
        let mut st = conn
            .prepare("SELECT sequence, envelope FROM outbox WHERE delivered_at IS NULL ORDER BY sequence")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut done: Vec<i64> = Vec::new();
    'events: for (seq, json) in pending {
        let event: EventEnvelope = match serde_json::from_str(&json) {
            Ok(e) => e,
            Err(e) => {
                tracing::error!(sequence = seq, error = %e, "outbox entry is not a valid event; left undelivered");
                break;
            }
        };
        let d = EventDelivery {
            stream: stream.to_string(),
            sequence: seq as u64,
            event,
        };
        for s in subscribers.iter_mut() {
            if let Err(e) = s.deliver(&d) {
                tracing::warn!(sequence = seq, error = %e, "subscriber refused event; will retry");
                break 'events;
            }
        }
        done.push(seq);
    }
    if done.is_empty() {
        return Ok(0);
    }
    for s in subscribers.iter_mut() {
        if let Err(e) = s.flush() {
            tracing::warn!(error = %e, "subscriber could not finish a dispatch pass; will retry");
            return Ok(0);
        }
    }
    // The delivered events are a prefix of the pending ones, in order: mark them in one write.
    let last = *done.last().expect("not empty");
    conn.execute(
        "UPDATE outbox SET delivered_at = ?1 WHERE delivered_at IS NULL AND sequence <= ?2",
        params![csm::now_ms(), last],
    )?;
    let delivered = done.len();
    Ok(delivered)
}
