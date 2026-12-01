// ZapNG: telemetry sending is removed; this type remains only so the mixer's
// send_telemetry_from_ctx! call site can name its event.
use std::collections::HashSet;

use serde_json::Value;

#[allow(dead_code)]
pub enum TelemetryEvent {
    CommandSearchAsyncQueryCompleted {
        filters: HashSet<crate::data_source::QueryFilter>,
        error_payload: Option<Value>,
    },
}
