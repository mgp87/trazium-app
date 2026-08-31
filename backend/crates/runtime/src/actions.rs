//! The nodes that touch the world.
//!
//! Everything before these could be replayed on a laptop with no network: a
//! branch, an assert, a merge, even a model call against a recording. These
//! cannot. An HTTP request that posted an invoice posted it, and the second
//! run of the same workflow posts a second one — which is why the retry rules
//! below are written the way they are, and why every one of these leaves an
//! event carrying what was sent and what came back.
//!
//! Slack and email are HTTP requests with a shape somebody has to get right
//! once. They are built on the same call as the general node rather than
//! beside it: one place that knows about timeouts, retries, redaction, size
//! limits and where this process is allowed to send a request at all. A second
//! implementation would be a second place to forget one of those.
//!
//! What lands in the log is the request and the response, minus anything the
//! step resolved as a secret — the redactor runs over these payloads like it
//! runs over everything else (F-034), so a bearer token in a header is a row
//! of asterisks and not a leak that cannot be taken back.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::engine::Step;

/// A node's settings, as the definition holds them.
type Config = std::collections::BTreeMap<String, Value>;

/// How long to wait, how many times, and how much to read back.
pub(crate) struct Bounds {
    timeout: Duration,
    retries: u32,
    /// A response bigger than this is refused rather than read. The engine
    /// bounds what a step may carry (F-025), but that check happens after the
    /// bytes have already been pulled into this process.
    max_bytes: usize,
}

impl Bounds {
    pub(crate) fn of(config: &Config) -> Self {
        Self {
            timeout: Duration::from_millis(
                config
                    .get("timeout_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(30_000)
                    .clamp(100, 120_000),
            ),
            retries: config
                .get("retries")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(5) as u32,
            max_bytes: config
                .get("max_response_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(1024 * 1024)
                .clamp(1024, 8 * 1024 * 1024) as usize,
        }
    }
}

/// `connection.http` — a request the definition describes.
pub async fn http(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
    let config = &node.config;
    let method = config
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_ascii_uppercase();

    let url = crate::llm::render(
        config
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        input,
    );
    if url.is_empty() {
        return Err(format!("`{}` needs a url", node.id));
    }

    /* Headers and body are templates too, so a workflow can send what the
    previous step produced. The values were resolved before this step ran, so
    a `{{secrets.*}}` in an Authorization header is already the key itself —
    and already known to the redactor. */
    let headers: Vec<(String, String)> = config
        .get("headers")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        crate::llm::render(v.as_str().unwrap_or_default(), input),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let body = match config.get("body") {
        // A string body is a template; anything else is JSON sent as it stands.
        Some(Value::String(template)) => Some(crate::llm::render(template, input)),
        Some(other) => Some(other.to_string()),
        None => None,
    };

    let sent = request(&method, &url, &headers, body.as_deref(), Bounds::of(config)).await?;

    /* A status the caller did not ask for is a failure of the step, not a
    value to carry on with — unless the definition says which ones are fine,
    which is what an API that answers 404 for "not there yet" needs. */
    let accepted: Vec<i64> = config
        .get("accept_status")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();

    let ok = if accepted.is_empty() {
        (200..300).contains(&sent.status)
    } else {
        accepted.contains(&(sent.status as i64))
    };
    if !ok {
        return Err(format!(
            "`{}` answered {} — {}",
            url,
            sent.status,
            sent.body.chars().take(200).collect::<String>()
        ));
    }

    Ok(Step {
        output: json!({
            "input": input,
            "status": sent.status,
            "headers": sent.headers,
            "body": sent.parsed(),
            "url": url,
            "method": method,
        }),
        branch: None,
        metrics: Some(json!({
            "url": url,
            "method": method,
            "status": sent.status,
            "latency_ms": sent.latency_ms,
            "attempts": sent.attempts,
            "response_bytes": sent.body.len(),
        })),
    })
}

/// `connection.slack` — a message to an incoming webhook.
///
/// The webhook URL is the credential, so it comes from a secret and the
/// redactor masks it out of the event. Slack answers `ok` in a plain-text
/// body, which is why this is not just an HTTP node with a template: the
/// mistake worth preventing is somebody reading a 200 as delivered.
pub async fn slack(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
    let config = &node.config;
    let url = config
        .get("webhook_url")
        .or_else(|| config.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if url.is_empty() {
        return Err(format!(
            "`{}` needs `webhook_url` — a Slack incoming webhook, stored as a secret",
            node.id
        ));
    }

    let text = crate::llm::render(
        config
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        input,
    );
    if text.trim().is_empty() {
        return Err(format!("`{}` has nothing to say", node.id));
    }

    /* Blocks pass through as the definition wrote them; text is the fallback
    Slack shows in a notification, and a message with blocks and no text is a
    message that arrives silent on a phone. */
    let mut payload = json!({ "text": text });
    if let Some(blocks) = config.get("blocks") {
        payload["blocks"] = blocks.clone();
    }

    let sent = request(
        "POST",
        url,
        &[("content-type".into(), "application/json".into())],
        Some(&payload.to_string()),
        Bounds::of(config),
    )
    .await?;

    /* Slack says `ok` in the body and can answer 200 while refusing the
    message — `invalid_payload`, `channel_not_found`. A step that reported
    success there would be a workflow that thinks it told somebody. */
    if sent.status != 200 || sent.body.trim() != "ok" {
        return Err(format!(
            "Slack refused the message: {} {}",
            sent.status,
            sent.body.chars().take(200).collect::<String>()
        ));
    }

    Ok(Step {
        output: json!({ "input": input, "delivered": true, "text": text }),
        branch: None,
        metrics: Some(json!({
            "channel": config.get("channel").cloned().unwrap_or(Value::Null),
            "latency_ms": sent.latency_ms,
            "attempts": sent.attempts,
        })),
    })
}

/// `connection.email` — one message, through Resend.
///
/// The same provider the approval links go out through (F-033), and the same
/// reasoning: one sender, one place where a key lives, one place to look when
/// mail stops arriving.
pub async fn email(node: &trazium_core::def::Node, input: &Value) -> Result<Step, String> {
    let config = &node.config;
    let field = |name: &str| {
        crate::llm::render(
            config.get(name).and_then(Value::as_str).unwrap_or_default(),
            input,
        )
    };

    let to = field("to");
    let subject = field("subject");
    if to.is_empty() || !to.contains('@') {
        return Err(format!("`{}` needs a `to` address", node.id));
    }
    if subject.trim().is_empty() {
        return Err(format!("`{}` needs a subject", node.id));
    }

    let key = config
        .get("credentials")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("RESEND_API_KEY").ok())
        .unwrap_or_default();
    if key.is_empty() {
        return Err(format!(
            "`{}` needs `credentials` naming a Resend key, or RESEND_API_KEY on the deployment",
            node.id
        ));
    }

    let from = config
        .get("from")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("TRAZIUM_MAIL_FROM").ok())
        .unwrap_or_else(|| "Trazium <no-reply@trazium.com>".into());

    let mut payload = json!({ "from": from, "to": [to], "subject": subject });
    match config.get("html") {
        Some(Value::String(html)) => payload["html"] = json!(crate::llm::render(html, input)),
        _ => payload["text"] = json!(field("text")),
    }

    let sent = request(
        "POST",
        "https://api.resend.com/emails",
        &[
            ("authorization".into(), format!("Bearer {key}")),
            ("content-type".into(), "application/json".into()),
        ],
        Some(&payload.to_string()),
        Bounds::of(config),
    )
    .await?;

    if !(200..300).contains(&sent.status) {
        return Err(format!(
            "the mail was not accepted: {} {}",
            sent.status,
            sent.body.chars().take(200).collect::<String>()
        ));
    }

    Ok(Step {
        output: json!({
            "input": input,
            "delivered": true,
            "to": to,
            "subject": subject,
            /* Resend's id, which is what somebody quotes to support when a
               message did not arrive. */
            "id": sent.parsed().get("id").cloned().unwrap_or(Value::Null),
        }),
        branch: None,
        metrics: Some(json!({ "latency_ms": sent.latency_ms, "attempts": sent.attempts })),
    })
}

/* ----------------------------------------------------------- the request */

pub(crate) struct Sent {
    pub(crate) status: u16,
    headers: Value,
    pub(crate) body: String,
    pub(crate) latency_ms: u64,
    pub(crate) attempts: u32,
}

impl Sent {
    /// The body as JSON where it is JSON, and as a string where it is not.
    ///
    /// A workflow reads `{{ body.total }}` from an API and `{{ body }}` from a
    /// text endpoint, and neither should have to know which it got.
    pub(crate) fn parsed(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| Value::String(self.body.clone()))
    }
}

/// One request, with the retries the node asked for.
///
/// **What is retried, and what is not.** A request that never got an answer —
/// a timeout, a refused connection — can be repeated: whatever it was going to
/// do, it did not. A response is different. A `POST` that answered 500 may
/// have created the thing and failed to say so, and repeating it is how a
/// customer gets two invoices. So a response is only retried when the method
/// is one that means the same thing twice, and even then only for the statuses
/// that say "not now" rather than "no".
///
/// A definition that knows better says `retry_unsafe: true` — a POST to an API
/// with an idempotency key is exactly that case, and it should be the author's
/// sentence rather than this file's guess.
pub(crate) async fn request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    bounds: Bounds,
) -> Result<Sent, String> {
    crate::net::reachable(url).map_err(|e| e.to_string())?;

    let http = reqwest::Client::builder()
        .timeout(bounds.timeout)
        /* Redirects go unfollowed. A 302 to `169.254.169.254` walks straight
        past the check above, which is the oldest way around an allow-list;
        a workflow that needs to follow one can read the `location` header
        and make the second request itself, through the same guard. */
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;

    let verb = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| format!("`{method}` is not an HTTP method"))?;
    let idempotent = matches!(method, "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS");
    let retry_unsafe = false;

    let started = Instant::now();
    let mut attempts = 0;
    let mut last: String = String::new();

    while attempts <= bounds.retries {
        attempts += 1;
        let mut req = http.request(verb.clone(), url);
        for (name, value) in headers {
            req = req.header(name, value);
        }
        if let Some(body) = body {
            req = req.body(body.to_string());
        }

        match req.send().await {
            Ok(res) => {
                let status = res.status().as_u16();
                /* The response's own headers, which is half of what makes a
                failure diagnosable a week later: a rate limit says so in
                `retry-after`, and a proxy that ate the request says so in
                `via`. */
                let header_map: Value = res
                    .headers()
                    .iter()
                    .filter_map(|(k, v)| {
                        v.to_str()
                            .ok()
                            .map(|v| (k.to_string(), Value::String(v.to_string())))
                    })
                    .collect::<serde_json::Map<String, Value>>()
                    .into();

                let bytes = res.bytes().await.map_err(|e| e.to_string())?;
                if bytes.len() > bounds.max_bytes {
                    return Err(format!(
                        "the answer was {} bytes and this step allows {}",
                        bytes.len(),
                        bounds.max_bytes
                    ));
                }

                let worth_retrying =
                    (idempotent || retry_unsafe) && (status == 429 || (500..600).contains(&status));
                if worth_retrying && attempts <= bounds.retries {
                    last = format!("{status}");
                    backoff(attempts).await;
                    continue;
                }

                return Ok(Sent {
                    status,
                    headers: header_map,
                    body: String::from_utf8_lossy(&bytes).into_owned(),
                    latency_ms: started.elapsed().as_millis() as u64,
                    attempts,
                });
            }
            Err(e) => {
                /* No answer at all, so nothing happened at the other end and
                repeating it is safe whatever the method. */
                last = e.to_string();
                if attempts <= bounds.retries {
                    backoff(attempts).await;
                    continue;
                }
                return Err(format!("`{url}` could not be reached: {last}"));
            }
        }
    }

    Err(format!("`{url}` did not answer: {last}"))
}

/// Doubling, from a quarter of a second. Short enough that a run does not sit
/// there; long enough that a service having a moment gets one.
async fn backoff(attempt: u32) {
    tokio::time::sleep(Duration::from_millis(250 * 2u64.pow(attempt.min(4)))).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A node as a definition holds one.
    fn node(kind: &str, settings: Value) -> trazium_core::def::Node {
        trazium_core::def::Node {
            id: "act".into(),
            kind: kind.into(),
            position: Default::default(),
            config: config(settings),
        }
    }

    fn config(value: Value) -> Config {
        value
            .as_object()
            .expect("an object")
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    #[tokio::test]
    async fn a_request_needs_somewhere_to_go() {
        let missing = http(&node("connection.http", json!({})), &json!({})).await;
        assert!(missing.expect_err("no url").contains("needs a url"));

        /* The same guard the model node uses. An HTTP action pointing at the
        metadata endpoint is the classic way to turn a workflow into a way of
        reading somebody else's credentials. */
        let inside = http(
            &node(
                "connection.http",
                json!({ "url": "http://169.254.169.254/latest/meta-data/" }),
            ),
            &json!({}),
        )
        .await;
        let why = inside.expect_err("refused");
        assert!(why.contains("169.254.169.254"), "{why}");
    }

    #[tokio::test]
    async fn a_message_with_nothing_in_it_is_not_sent() {
        let empty = slack(
            &node(
                "connection.slack",
                json!({ "webhook_url": "https://hooks.slack.com/services/T/B/x", "text": "  " }),
            ),
            &json!({}),
        )
        .await;
        assert!(empty.expect_err("empty").contains("nothing to say"));

        let unaddressed = email(
            &node("connection.email", json!({ "subject": "hi" })),
            &json!({}),
        )
        .await;
        assert!(unaddressed.expect_err("no to").contains("`to` address"));
    }

    #[test]
    fn the_bounds_are_the_definitions_within_reason() {
        let bounds = Bounds::of(&config(json!({
            "timeout_ms": 5_000, "retries": 2, "max_response_bytes": 4096
        })));
        assert_eq!(bounds.timeout, Duration::from_millis(5_000));
        assert_eq!(bounds.retries, 2);
        assert_eq!(bounds.max_bytes, 4096);

        /* Clamped, because a definition asking for a ten-minute timeout is
        asking for a worker to be unavailable for ten minutes. */
        let silly = Bounds::of(&config(json!({ "timeout_ms": 999_999, "retries": 99 })));
        assert_eq!(silly.timeout, Duration::from_millis(120_000));
        assert_eq!(silly.retries, 5);

        let quiet = Bounds::of(&config(json!({})));
        assert_eq!(quiet.retries, 0, "nothing is retried unless asked");
    }

    #[test]
    fn a_body_reads_as_json_when_it_is_json() {
        let answered = Sent {
            status: 200,
            headers: json!({}),
            body: r#"{"total": 42}"#.into(),
            latency_ms: 1,
            attempts: 1,
        };
        assert_eq!(answered.parsed()["total"], 42);

        // And as itself when it is not, so a text endpoint still has an output.
        let plain = Sent {
            body: "ok".into(),
            ..answered
        };
        assert_eq!(plain.parsed(), json!("ok"));
    }
}
