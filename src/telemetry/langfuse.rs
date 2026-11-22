//! Langfuse tracing ingestion for blnk sessions.
//!
//! blnk has no LLM calls, so instead of the Langfuse SDKs we implement a
//! minimal OTLP/HTTP (JSON) trace exporter that forwards per-session telemetry
//! spans to Langfuse's OpenTelemetry endpoint.
//!
//! Configuration (environment variables):
//! - `LANGFUSE_PUBLIC_KEY` — required; project public key (`pk-lf-…`)
//! - `LANGFUSE_SECRET_KEY` — required; project secret key (`sk-lf-…`)
//! - `LANGFUSE_BASE_URL` — optional; overrides the API base URL
//!   (defaults to `https://cloud.langfuse.com`; use `https://jp.cloud.langfuse.com`
//!   for the Japan data plane)
//! - `LANGFUSE_ENVIRONMENT` — optional; deployment environment label
//! - `LANGFUSE_TAGS` — optional; comma-separated tags applied to every trace
//!
//! When either required variable is missing, [`LangfuseExporter::from_env`]
//! returns `Ok(None)` and callers should silently skip export — telemetry must
//! never break a session (fail-open, like the rest of blnk's observability).
//!
//! ## Authentication
//!
//! Langfuse authenticates OTLP requests with HTTP Basic auth over the
//! `public_key:secret_key` pair, plus the `x-langfuse-ingestion-version: 4`
//! header. Without that header, directly-ingested spans can be delayed by up
//! to ten minutes before they appear in the v4 data model.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

#[cfg(test)]
use super::SpanKind;
use super::{
    TelemetrySpan, bool_attr, int_attr, span_id, string_array_attr, string_attr, trace_id,
};

const DEFAULT_BASE_URL: &str = "https://cloud.langfuse.com";
const EXPORT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const MAX_SPANS_PER_BATCH: usize = 128;

/// Header that enables real-time ingestion on the Langfuse v4 data model.
const INGESTION_VERSION_HEADER: &str = "x-langfuse-ingestion-version";
const INGESTION_VERSION: &str = "4";

/// Minimal OTLP/HTTP exporter for the Langfuse endpoint.
#[derive(Clone)]
pub struct LangfuseExporter {
    endpoint: String,
    auth_header: String,
    public_key: String,
    environment: Option<String>,
    tags: Vec<String>,
    client: reqwest::Client,
}

impl std::fmt::Debug for LangfuseExporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LangfuseExporter")
            .field("endpoint", &"<configured>")
            .field("auth_header", &"<redacted>")
            .field("public_key", &self.public_key)
            .field("environment", &self.environment)
            .field("tags", &self.tags)
            .field("client", &self.client)
            .finish()
    }
}

impl LangfuseExporter {
    /// Build an exporter from the environment. Returns `Ok(None)` when
    /// telemetry is not configured (missing `LANGFUSE_PUBLIC_KEY` or
    /// `LANGFUSE_SECRET_KEY`).
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let Some(public_key) = std::env::var("LANGFUSE_PUBLIC_KEY")
            .ok()
            .filter(|key| !key.trim().is_empty())
        else {
            return Ok(None);
        };
        let Some(secret_key) = std::env::var("LANGFUSE_SECRET_KEY")
            .ok()
            .filter(|key| !key.trim().is_empty())
        else {
            tracing::debug!(
                "LANGFUSE_PUBLIC_KEY set but LANGFUSE_SECRET_KEY missing; telemetry disabled"
            );
            return Ok(None);
        };

        let base_url = std::env::var("LANGFUSE_BASE_URL")
            .ok()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
        let endpoint = format!(
            "{}/api/public/otel/v1/traces",
            base_url.trim_end_matches('/')
        );

        let environment = std::env::var("LANGFUSE_ENVIRONMENT")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let tags = std::env::var("LANGFUSE_TAGS")
            .ok()
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        Ok(Some(Self {
            endpoint,
            auth_header: basic_auth_header(&public_key, &secret_key),
            public_key,
            environment,
            tags,
            client: reqwest::Client::builder().timeout(EXPORT_TIMEOUT).build()?,
        }))
    }

    /// Export a batch of spans, capped at [`MAX_SPANS_PER_BATCH`].
    ///
    /// Export failures are logged and swallowed: telemetry is best-effort and
    /// must never fail a blnk operation.
    pub async fn export(&self, spans: &[TelemetrySpan]) {
        if spans.is_empty() {
            return;
        }
        let batch = spans
            .iter()
            .take(MAX_SPANS_PER_BATCH)
            .map(|span| self.encode_span(span))
            .collect::<Vec<_>>();

        let payload = json!({
            "resourceSpans": [{
                "resource": {
                    "attributes": [{
                        "key": "service.name",
                        "value": { "stringValue": "blnk" }
                    }]
                },
                "scopeSpans": [{
                    "scope": { "name": "blnk.telemetry" },
                    "spans": batch,
                }]
            }]
        });

        let result = self
            .client
            .post(&self.endpoint)
            .header("Authorization", &self.auth_header)
            .header(INGESTION_VERSION_HEADER, INGESTION_VERSION)
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .await;

        match result {
            Ok(response) if response.status().is_success() => {
                tracing::debug!(count = spans.len(), "langfuse spans exported");
            }
            Ok(response) => {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                let body = body.chars().take(200).collect::<String>();
                tracing::warn!(status = %status, body = %body, "langfuse export rejected");
            }
            Err(error) => {
                tracing::warn!(error = %error, "langfuse export failed");
            }
        }
    }

    /// Convert a [`TelemetrySpan`] into the OTLP JSON span shape.
    ///
    /// Attributes use the `langfuse.*` namespace so that Langfuse maps them
    /// onto its data model directly instead of burying them under
    /// `metadata.attributes`. Trace-level attributes are repeated on every
    /// span so that filtering and aggregation work per observation.
    fn encode_span(&self, span: &TelemetrySpan) -> Value {
        let mut attributes = vec![
            string_attr("blnk.session_id", &span.session_id),
            string_attr("blnk.span_kind", span.kind.label()),
            bool_attr("blnk.success", span.success),
            // Langfuse trace-level attributes.
            string_attr("langfuse.trace.name", span.trace_name()),
            string_attr("langfuse.session.id", &span.session_id),
            string_attr("langfuse.observation.type", span.kind.observation_type()),
            string_attr("langfuse.trace.metadata.blnk_span_kind", span.kind.label()),
        ];
        if let Some(peer_id) = &span.peer_id {
            attributes.push(string_attr("blnk.peer_id", peer_id));
            attributes.push(string_attr("langfuse.trace.metadata.blnk_peer_id", peer_id));
        }
        if let Some(stream_id) = span.stream_id {
            attributes.push(int_attr("blnk.stream_id", i64::from(stream_id)));
        }
        if let Some(error) = &span.error {
            attributes.push(string_attr("error.message", error));
            attributes.push(string_attr("langfuse.observation.status_message", error));
            attributes.push(string_attr("langfuse.observation.level", "ERROR"));
        } else {
            attributes.push(string_attr("langfuse.observation.level", "DEFAULT"));
        }
        if let Some(environment) = &self.environment {
            attributes.push(string_attr("langfuse.environment", environment));
        }
        if !self.tags.is_empty() {
            let tags = self.tags.iter().map(String::as_str).collect::<Vec<_>>();
            attributes.push(string_array_attr("langfuse.trace.tags", &tags));
        }

        json!({
            "traceId": trace_id(),
            "spanId": span_id(),
            "name": span.name,
            "kind": 1,
            "startTimeUnixNano": span.started_at_unix.saturating_mul(1_000_000_000),
            "endTimeUnixNano": span
                .started_at_unix
                .saturating_add(span.duration_ms)
                .saturating_mul(1_000_000_000),
            "attributes": attributes,
            "status": if span.success {
                json!({ "code": 1 })
            } else {
                json!({ "code": 2, "message": span.error.clone().unwrap_or_default() })
            },
        })
    }
}

/// Build the HTTP Basic authorization header value for a Langfuse key pair.
///
/// Langfuse expects base64 of `public_key:secret_key`.
fn basic_auth_header(public_key: &str, secret_key: &str) -> String {
    let raw = format!("{public_key}:{secret_key}");
    let encoded = STANDARD.encode(raw.as_bytes());
    format!("Basic {encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_exporter() -> LangfuseExporter {
        LangfuseExporter {
            endpoint: "https://otel.test/api/public/otel/v1/traces".to_owned(),
            auth_header: basic_auth_header("pk-lf-test", "sk-lf-test"),
            public_key: "pk-lf-test".to_owned(),
            environment: None,
            tags: Vec::new(),
            client: reqwest::Client::new(),
        }
    }

    fn sample_span() -> TelemetrySpan {
        let mut span = TelemetrySpan::new("session.ready", SpanKind::Session, "session-1");
        span.peer_id = Some("peer-9".to_owned());
        span.stream_id = Some(3);
        span.duration_ms = 42;
        span
    }

    fn attr<'a>(value: &'a Value, key: &str) -> &'a Value {
        value["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|attr| attr["key"] == key)
            .unwrap_or_else(|| panic!("attribute must exist: {key}"))
    }

    #[test]
    fn from_env_is_disabled_without_configuration() {
        // Tests run without Langfuse credentials; the exporter must be
        // disabled rather than erroring so telemetry stays fail-open.
        if std::env::var("LANGFUSE_PUBLIC_KEY").is_ok() {
            return;
        }
        let exporter = LangfuseExporter::from_env().expect("disabled export must not error");
        assert!(exporter.is_none());
    }

    #[test]
    fn basic_auth_header_is_base64_of_key_pair() {
        let header = basic_auth_header("pk-lf-1", "sk-lf-2");
        assert!(header.starts_with("Basic "));
        let decoded = STANDARD
            .decode(header.trim_start_matches("Basic "))
            .expect("valid base64");
        assert_eq!(String::from_utf8(decoded).unwrap(), "pk-lf-1:sk-lf-2");
    }

    #[test]
    fn encode_span_maps_all_fields_to_otlp_shape() {
        let exporter = test_exporter();
        let span = sample_span();
        let value = exporter.encode_span(&span);

        assert_eq!(value["name"], "session.ready");
        assert_eq!(value["kind"], 1);
        assert_eq!(value["status"]["code"], 1);
        assert_eq!(value["traceId"].as_str().unwrap().len(), 32);
        assert_eq!(value["spanId"].as_str().unwrap().len(), 16);
        let expected_start = span.started_at_unix.saturating_mul(1_000_000_000);
        let expected_end = span
            .started_at_unix
            .saturating_add(span.duration_ms)
            .saturating_mul(1_000_000_000);
        assert_eq!(value["startTimeUnixNano"], expected_start);
        assert_eq!(value["endTimeUnixNano"], expected_end);

        assert_eq!(
            attr(&value, "blnk.session_id")["value"]["stringValue"],
            "session-1"
        );
        assert_eq!(
            attr(&value, "blnk.span_kind")["value"]["stringValue"],
            "session"
        );
        assert_eq!(
            attr(&value, "blnk.peer_id")["value"]["stringValue"],
            "peer-9"
        );
        assert_eq!(attr(&value, "blnk.stream_id")["value"]["intValue"], 3);
        assert_eq!(attr(&value, "blnk.success")["value"]["boolValue"], true);
    }

    #[test]
    fn encode_span_sets_langfuse_trace_attributes() {
        let exporter = test_exporter();
        let value = exporter.encode_span(&sample_span());

        assert_eq!(
            attr(&value, "langfuse.trace.name")["value"]["stringValue"],
            "session.ready"
        );
        assert_eq!(
            attr(&value, "langfuse.session.id")["value"]["stringValue"],
            "session-1"
        );
        assert_eq!(
            attr(&value, "langfuse.observation.type")["value"]["stringValue"],
            "span"
        );
        assert_eq!(
            attr(&value, "langfuse.observation.level")["value"]["stringValue"],
            "DEFAULT"
        );
    }

    #[test]
    fn encode_span_marks_failed_status_and_error_attribute() {
        let exporter = test_exporter();
        let mut span = sample_span();
        span.success = false;
        span.error = Some("pin rejected".to_owned());

        let value = exporter.encode_span(&span);
        assert_eq!(value["status"]["code"], 2);
        assert_eq!(value["status"]["message"], "pin rejected");
        assert_eq!(
            attr(&value, "error.message")["value"]["stringValue"],
            "pin rejected"
        );
        assert_eq!(
            attr(&value, "langfuse.observation.level")["value"]["stringValue"],
            "ERROR"
        );
        assert_eq!(
            attr(&value, "langfuse.observation.status_message")["value"]["stringValue"],
            "pin rejected"
        );
    }

    #[test]
    fn encode_span_includes_environment_and_tags_when_configured() {
        let mut exporter = test_exporter();
        exporter.environment = Some("staging".to_owned());
        exporter.tags = vec!["blnk".to_owned(), "cli".to_owned()];

        let value = exporter.encode_span(&sample_span());
        assert_eq!(
            attr(&value, "langfuse.environment")["value"]["stringValue"],
            "staging"
        );
        let tags = attr(&value, "langfuse.trace.tags")["value"]["arrayValue"]["values"]
            .as_array()
            .unwrap();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0]["stringValue"], "blnk");
        assert_eq!(tags[1]["stringValue"], "cli");
    }

    #[test]
    fn session_spans_encode_as_independent_traces() {
        let exporter = test_exporter();
        let first = exporter.encode_span(&TelemetrySpan::new(
            "session.connect",
            SpanKind::Shell,
            "device-1",
        ));
        let second = exporter.encode_span(&TelemetrySpan::new(
            "session.copy",
            SpanKind::File,
            "device-1",
        ));
        assert!(first.get("parentSpanId").is_none());
        assert!(second.get("parentSpanId").is_none());
        assert_ne!(first["traceId"], second["traceId"]);
        assert_ne!(first["spanId"], second["spanId"]);
    }

    #[test]
    fn proxy_spans_encode_with_proxy_kind() {
        let mut span = TelemetrySpan::new("session.proxy", SpanKind::Proxy, "client-9");
        span.stream_id = Some(4);
        let exporter = test_exporter();
        let value = exporter.encode_span(&span);
        assert_eq!(
            attr(&value, "blnk.span_kind")["value"]["stringValue"],
            "proxy"
        );
        assert_eq!(attr(&value, "blnk.stream_id")["value"]["intValue"], 4);
        assert_eq!(
            attr(&value, "langfuse.observation.type")["value"]["stringValue"],
            "tool"
        );
    }

    #[test]
    fn langfuse_exporter_debug_redacts_api_key() {
        let mut exporter = test_exporter();
        exporter.endpoint = "https://user:secret@example.test/traces?token=url-secret".to_owned();
        exporter.public_key = "pk-lf-secret".to_owned();
        let debug_str = format!("{exporter:?}");
        assert!(!debug_str.contains("Basic "));
        assert!(!debug_str.contains("url-secret"));
        assert!(debug_str.contains("<configured>"));
        assert!(debug_str.contains("<redacted>"));
    }
}
