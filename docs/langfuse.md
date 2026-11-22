# Langfuse Telemetry Integration

blnk exports per-session telemetry spans to [Langfuse](https://langfuse.com)
via its OpenTelemetry endpoint. The integration is opt-in, fail-open, and does
not introduce any SDK dependency — it uses a minimal OTLP/HTTP (JSON) exporter
implemented in `src/telemetry/langfuse.rs`.

The span model lives in `src/telemetry/mod.rs` and the exporter in
`src/telemetry/langfuse.rs`, so changing how spans are built never requires
touching how they are encoded.

## Configuration

| Env var | Required | Description |
|---|---|---|
| `LANGFUSE_PUBLIC_KEY` | Yes | Langfuse project public key (`pk-lf-…`) |
| `LANGFUSE_SECRET_KEY` | Yes | Langfuse project secret key (`sk-lf-…`) |
| `LANGFUSE_BASE_URL` | No | Override the API base URL. Defaults to `https://cloud.langfuse.com`; use `https://jp.cloud.langfuse.com` for the Japan data plane, `https://us.cloud.langfuse.com` for US |
| `LANGFUSE_ENVIRONMENT` | No | Deployment environment label applied to every trace |
| `LANGFUSE_TAGS` | No | Comma-separated tags applied to every trace |

If `LANGFUSE_PUBLIC_KEY` or `LANGFUSE_SECRET_KEY` are missing, telemetry is
silently disabled. Export failures are logged via `tracing` at `warn` and never
propagate to the CLI exit code.

## Authentication

Langfuse authenticates OTLP requests with HTTP Basic auth over the
`public_key:secret_key` pair, plus the `x-langfuse-ingestion-version: 4`
header:

```
Authorization: Basic base64(<public_key>:<secret_key>)
x-langfuse-ingestion-version: 4
```

The header enables real-time ingestion on the Langfuse v4 data model. Without
it, directly-ingested OpenTelemetry data can be delayed by up to ten minutes
before it appears in the UI.

## What gets exported

One span per remote session:

- `session.serve` — inbound `blnk serve` sessions (`SpanKind::Session`)
- `session.connect` — outbound shell sessions (`SpanKind::Shell`)
- `session.copy` — outbound file transfers (`SpanKind::File`)

Attributes: `blnk.session_id`, `blnk.span_kind`, `blnk.peer_id` (client or
target id), `blnk.stream_id` (when relevant), `blnk.success`, and
`error.message` on failure. Spans are batched (max 128 per request) and
exported with a 5-second timeout.

### Langfuse attribute mapping

The exporter uses the `langfuse.*` namespace so Langfuse maps the spans onto
its data model directly instead of burying them under `metadata.attributes`
(where they are not filterable):

| Langfuse field | Source attribute |
|---|---|
| trace `name` | `langfuse.trace.name` — the span name |
| trace `sessionId` | `langfuse.session.id` — from `blnk.session_id` |
| observation `type` | `langfuse.observation.type` — `span` for session-level work, `tool` for capability work |
| observation `level` | `langfuse.observation.level` — `ERROR` on failure, otherwise `DEFAULT` |
| observation `statusMessage` | `langfuse.observation.status_message` — the error text |
| trace `environment` | `langfuse.environment` — from `LANGFUSE_ENVIRONMENT` |
| trace `tags` | `langfuse.trace.tags` — from `LANGFUSE_TAGS` |

Trace-level attributes are set on every span, so filtering and aggregation by
`sessionId`, `environment`, or `tags` work per observation rather than only on
the root span.

## Getting a key

1. Create a Langfuse project at <https://cloud.langfuse.com>.
2. Copy the public and secret key from **Settings → API Keys**.
3. Set both values in your environment (or the project's Keys tab / `.env`
   file).

The repository ships a git-ignored `.env` template with every variable already
named. Fill in the values, then load them into the shell:

```bash
# bash / zsh
set -a; . ./.env; set +a
```

```powershell
# PowerShell
Get-Content .env | Where-Object { $_ -match '^\w+=' } | ForEach-Object {
    $name, $value = $_ -split '=', 2
    Set-Item -Path "env:$name" -Value $value
}
```

Both key variables are required — without them, telemetry is disabled.

## Security notes

- The API keys are read from the environment only; they are never persisted to
  disk by blnk and never logged (payload bodies are truncated to 200 chars).
  The exporter's `Debug` impl redacts the authorization header.
- Session spans contain no PINs, private keys, vault contents, or transferred
  file payloads — only identifiers, timings, and outcome flags, consistent with
  blnk's redaction policy in `docs/architecture.md` §10.
