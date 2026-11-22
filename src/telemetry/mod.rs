//! Telemetry export for blnk sessions.
//!
//! blnk is a CLI/WebRTC tool with no LLM calls, so instead of a vendor SDK we
//! implement a minimal OTLP/HTTP (JSON) trace exporter. The span model lives
//! here, shared by the exporter, so that changing how spans are built never
//! requires touching how they are encoded.

pub mod langfuse;

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Capability-specific span kinds forwarded to the observability backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanKind {
    Session,
    Shell,
    File,
    Proxy,
}

impl SpanKind {
    /// The `blnk.span_kind` attribute value for this kind.
    pub fn label(self) -> &'static str {
        match self {
            SpanKind::Session => "session",
            SpanKind::Shell => "shell",
            SpanKind::File => "file",
            SpanKind::Proxy => "proxy",
        }
    }

    /// The Langfuse observation type this span maps to.
    ///
    /// blnk has no LLM calls, so nothing maps to `generation`. Session-level
    /// work maps to `span`; capability work maps to `tool` because it is a
    /// concrete operation performed for the peer.
    pub fn observation_type(self) -> &'static str {
        match self {
            SpanKind::Session => "span",
            SpanKind::Shell | SpanKind::File | SpanKind::Proxy => "tool",
        }
    }
}

/// A single telemetry span captured from a blnk session.
#[derive(Debug, Clone)]
pub struct TelemetrySpan {
    pub name: String,
    pub kind: SpanKind,
    pub session_id: String,
    pub peer_id: Option<String>,
    pub stream_id: Option<u32>,
    pub started_at_unix: u64,
    pub duration_ms: u64,
    pub success: bool,
    pub error: Option<String>,
}

impl TelemetrySpan {
    pub fn new(name: impl Into<String>, kind: SpanKind, session_id: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            session_id: session_id.into(),
            peer_id: None,
            stream_id: None,
            started_at_unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or_default(),
            duration_ms: 0,
            success: true,
            error: None,
        }
    }

    /// The trace name reported to Langfuse. Langfuse uses the root span name
    /// when no explicit trace name attribute is present.
    pub fn trace_name(&self) -> &str {
        &self.name
    }
}

/// Build an OTLP JSON string attribute.
pub fn string_attr(key: &str, value: &str) -> serde_json::Value {
    serde_json::json!({ "key": key, "value": { "stringValue": value } })
}

/// Build an OTLP JSON boolean attribute.
pub fn bool_attr(key: &str, value: bool) -> serde_json::Value {
    serde_json::json!({ "key": key, "value": { "boolValue": value } })
}

/// Build an OTLP JSON integer attribute.
pub fn int_attr(key: &str, value: i64) -> serde_json::Value {
    serde_json::json!({ "key": key, "value": { "intValue": value } })
}

/// Build an OTLP JSON array-of-strings attribute.
pub fn string_array_attr(key: &str, values: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "key": key,
        "value": { "arrayValue": { "values": values.iter().map(|v| serde_json::json!({ "stringValue": v })).collect::<Vec<_>>() } }
    })
}

/// Generate a 16-byte OTLP trace id as 32 lowercase hex characters.
pub fn trace_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Generate an 8-byte OTLP span id as 16 lowercase hex characters.
pub fn span_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_kind_labels_are_stable() {
        assert_eq!(SpanKind::Session.label(), "session");
        assert_eq!(SpanKind::Shell.label(), "shell");
        assert_eq!(SpanKind::File.label(), "file");
        assert_eq!(SpanKind::Proxy.label(), "proxy");
    }

    #[test]
    fn observation_types_are_langfuse_valid() {
        // Only values Langfuse accepts as langfuse.observation.type.
        let allowed = [
            "span",
            "generation",
            "event",
            "embedding",
            "agent",
            "tool",
            "chain",
            "retriever",
            "guardrail",
            "evaluator",
        ];
        for kind in [
            SpanKind::Session,
            SpanKind::Shell,
            SpanKind::File,
            SpanKind::Proxy,
        ] {
            assert!(allowed.contains(&kind.observation_type()));
        }
        assert_eq!(SpanKind::Session.observation_type(), "span");
        assert_eq!(SpanKind::Shell.observation_type(), "tool");
    }

    #[test]
    fn trace_and_span_ids_have_otel_widths() {
        assert_eq!(trace_id().len(), 32);
        assert_eq!(span_id().len(), 16);
        assert!(trace_id().chars().all(|c| c.is_ascii_hexdigit()));
        assert!(span_id().chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn string_array_attr_encodes_values() {
        let value = string_array_attr("langfuse.trace.tags", &["a", "b"]);
        let values = value["value"]["arrayValue"]["values"].as_array().unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!(values[0]["stringValue"], "a");
        assert_eq!(values[1]["stringValue"], "b");
    }
}
