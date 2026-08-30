//! Calling a customer's model with a customer's key.
//!
//! Two wire formats cover the field: Anthropic's, and the OpenAI-compatible one
//! that OpenAI, Azure, Groq, Together, vLLM and Ollama all speak. A provider is
//! therefore a base URL, an auth header and one of those two shapes — which is
//! why a customer can point `base_url` at their own gateway and it works
//! without this file learning anything.
//!
//! What the log records is the whole of it: the exact model the provider
//! answered with (never the alias that was asked for — "claude-sonnet-4-5" is
//! not a version), hashes of the prompt and the response, tokens, and latency.
//! The prompt and response themselves are the step's payload, so they are in
//! the chain and covered by its hash. An audit that cannot show what was asked
//! is not an audit.

use std::time::Instant;

use serde_json::{Value, json};
use trazium_core::canon;

use crate::EngineError;

/// What one call cost and what it produced.
pub struct Completion {
    pub text: String,
    /// What the provider says it actually ran. Not what was asked for.
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub latency_ms: i64,
    /// What the model asked to do, if it asked. An empty list is a model that
    /// answered instead — which is how the loop knows it is done.
    pub tool_uses: Vec<ToolUse>,
    /// This turn, in the provider's shape, ready to be the next turn's history.
    pub assistant_message: Value,
}

impl Completion {
    /// The event's shape. Hashes rather than contents, because the contents are
    /// already in the step's payload and hashing them here is what lets an
    /// auditor tie the two together without reading either.
    pub fn as_event(&self, provider: &str, prompt: &str) -> Value {
        json!({
            "provider": provider,
            "model": self.model,
            "prompt_hash": canon::hash_bytes(prompt.as_bytes()),
            "response_hash": canon::hash_bytes(self.text.as_bytes()),
            "input_tokens": self.input_tokens,
            "output_tokens": self.output_tokens,
            "latency_ms": self.latency_ms,
        })
    }
}

/// Where a provider lives, unless the definition says otherwise.
fn default_base(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "https://api.anthropic.com",
        "openai" => "https://api.openai.com",
        "groq" => "https://api.groq.com/openai",
        "ollama" => "http://localhost:11434",
        // Azure and anything self-hosted must say where they are; there is no
        // sensible guess and a wrong guess is a confusing timeout.
        _ => "",
    }
}

/// Anthropic speaks its own shape; everyone else speaks OpenAI's.
fn is_anthropic(provider: &str) -> bool {
    provider == "anthropic"
}

/// A tool the model may ask for, described the way both wire formats describe
/// one: a name, a sentence, and a JSON Schema for its arguments.
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// What the model asked to do next.
pub struct ToolUse {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

pub struct Call<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub base_url: Option<&'a str>,
    pub api_key: &'a str,
    pub system: Option<&'a str>,
    pub prompt: &'a str,
    pub max_tokens: i64,
    pub temperature: Option<f64>,
    /// What the model may reach for. Empty for a plain completion.
    pub tools: &'a [Tool],
    /// The conversation so far, in the provider's own shape. Empty on the first
    /// turn; afterwards it is what the previous turns produced, which is what
    /// makes an agent a loop rather than a series of unrelated questions.
    pub history: &'a [Value],
}

pub async fn complete(call: Call<'_>) -> Result<Completion, EngineError> {
    let base = call
        .base_url
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| default_base(call.provider));
    if base.is_empty() {
        return Err(EngineError::Unrunnable(format!(
            "`{}` needs a base_url — this build has no default for it",
            call.provider
        )));
    }
    let base = base.trim_end_matches('/');
    reachable(base)?;

    let http = reqwest::Client::new();
    let started = Instant::now();

    let (url, body, request) = if is_anthropic(call.provider) {
        /* The first turn is the prompt; every turn after it is the history the
        previous ones produced. One list either way, so the loop does not
        have two shapes to reason about. */
        let messages = if call.history.is_empty() {
            vec![json!({ "role": "user", "content": call.prompt })]
        } else {
            call.history.to_vec()
        };
        let mut body = json!({
            "model": call.model,
            "max_tokens": call.max_tokens,
            "messages": messages,
        });
        if !call.tools.is_empty() {
            body["tools"] = json!(
                call.tools
                    .iter()
                    .map(|t| json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.input_schema,
                    }))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(system) = call.system {
            body["system"] = json!(system);
        }
        if let Some(temperature) = call.temperature {
            body["temperature"] = json!(temperature);
        }
        let url = format!("{base}/v1/messages");
        let request = http
            .post(&url)
            .header("x-api-key", call.api_key)
            .header("anthropic-version", "2023-06-01");
        (url, body, request)
    } else {
        let mut messages = Vec::new();
        if let Some(system) = call.system {
            messages.push(json!({ "role": "system", "content": system }));
        }
        if call.history.is_empty() {
            messages.push(json!({ "role": "user", "content": call.prompt }));
        } else {
            messages.extend(call.history.iter().cloned());
        }

        let mut body = json!({
            "model": call.model,
            "max_tokens": call.max_tokens,
            "messages": messages,
        });
        if !call.tools.is_empty() {
            body["tools"] = json!(
                call.tools
                    .iter()
                    .map(|t| json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.input_schema,
                        },
                    }))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(temperature) = call.temperature {
            body["temperature"] = json!(temperature);
        }
        let url = format!("{base}/v1/chat/completions");
        let request = http
            .post(&url)
            .header("authorization", format!("Bearer {}", call.api_key));
        (url, body, request)
    };

    let res = request.json(&body).send().await.map_err(|e| {
        // The key is in a header, and a reqwest error can carry the URL but
        // never the headers — but say only what is needed regardless.
        EngineError::Unrunnable(format!("{} did not answer: {e}", call.provider))
    })?;

    let status = res.status();
    let text = res.text().await.unwrap_or_default();
    if !status.is_success() {
        /* The provider's own words, truncated. A customer debugging a 400 from
        their model needs to read it; a customer's key is not in it. */
        return Err(EngineError::Unrunnable(format!(
            "{} answered {status} to {url}: {}",
            call.provider,
            text.chars().take(400).collect::<String>()
        )));
    }

    let answer: Value = serde_json::from_str(&text).map_err(|e| {
        EngineError::Unrunnable(format!("{} sent something unreadable: {e}", call.provider))
    })?;

    let latency_ms = started.elapsed().as_millis() as i64;
    let completion = if is_anthropic(call.provider) {
        let blocks = answer["content"].as_array().cloned().unwrap_or_default();
        Completion {
            text: blocks
                .iter()
                .find(|b| b["type"] == "text")
                .and_then(|b| b["text"].as_str())
                .unwrap_or_default()
                .to_string(),
            tool_uses: blocks
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .map(|b| ToolUse {
                    id: b["id"].as_str().unwrap_or_default().to_string(),
                    name: b["name"].as_str().unwrap_or_default().to_string(),
                    arguments: b["input"].clone(),
                })
                .collect(),
            assistant_message: json!({ "role": "assistant", "content": blocks }),
            model: answer["model"].as_str().unwrap_or(call.model).to_string(),
            input_tokens: answer["usage"]["input_tokens"].as_i64().unwrap_or(0),
            output_tokens: answer["usage"]["output_tokens"].as_i64().unwrap_or(0),
            latency_ms,
        }
    } else {
        let message = answer["choices"][0]["message"].clone();
        Completion {
            text: message["content"].as_str().unwrap_or_default().to_string(),
            tool_uses: message["tool_calls"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|c| ToolUse {
                    id: c["id"].as_str().unwrap_or_default().to_string(),
                    name: c["function"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    /* Arguments arrive as a JSON *string* in this format. A
                    model that emits something unparseable is a tool call
                    with no arguments, which the harness then refuses — a
                    better answer than a run that dies mid-thought. */
                    arguments: c["function"]["arguments"]
                        .as_str()
                        .and_then(|a| serde_json::from_str(a).ok())
                        .unwrap_or(Value::Null),
                })
                .collect(),
            assistant_message: message,
            model: answer["model"].as_str().unwrap_or(call.model).to_string(),
            input_tokens: answer["usage"]["prompt_tokens"].as_i64().unwrap_or(0),
            output_tokens: answer["usage"]["completion_tokens"].as_i64().unwrap_or(0),
            latency_ms,
        }
    };

    Ok(completion)
}

/// `{{ path.to.value }}` from the step's input.
///
/// Deliberately not a template language. A definition is an artifact somebody
/// reviews in a diff, and a loop or a conditional hidden inside a prompt string
/// is a behaviour that review would miss. A missing path renders empty rather
/// than failing: a prompt with a gap is visible in the log, and a run that dies
/// because a field was absent is not.
pub fn render(template: &str, input: &Value) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;

    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            // An unclosed placeholder is text, not an error.
            out.push_str(&rest[open..]);
            return out;
        };

        let path = after[..close].trim();
        out.push_str(&value_at(input, path));
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out
}

fn value_at(input: &Value, path: &str) -> String {
    let mut at = input;
    for part in path.split('.') {
        match at.get(part) {
            Some(next) => at = next,
            None => return String::new(),
        }
    }
    match at {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Check a response against the schema the definition asked for.
///
/// Structured output is a promise to whatever comes next in the workflow, so
/// a response that does not keep it fails the step rather than travelling on as
/// a string somebody downstream will misread.
pub fn structured(text: &str, schema: &Value) -> Result<Value, String> {
    /* Models like to wrap JSON in prose or a code fence. Taking the outermost
    braces is not clever, it is what makes the difference between a feature
    that works and one that fails on a friendly preamble. */
    let candidate = text
        .find('{')
        .zip(text.rfind('}'))
        .map(|(a, b)| &text[a..=b])
        .unwrap_or(text);

    let parsed: Value =
        serde_json::from_str(candidate).map_err(|e| format!("the response is not JSON: {e}"))?;

    let validator = jsonschema::validator_for(schema)
        .map_err(|e| format!("this node's schema is not a valid JSON Schema: {e}"))?;

    if let Some(error) = validator.iter_errors(&parsed).next() {
        return Err(format!("the response does not match the schema: {error}"));
    }
    Ok(parsed)
}

/// A tool's answer, in the shape the provider wants it handed back.
///
/// The two formats disagree about almost everything here — a content block
/// versus a message with a role — which is exactly the kind of detail that
/// belongs in one function rather than in the loop.
pub fn tool_result(provider: &str, use_id: &str, name: &str, result: &Value) -> Value {
    let text = match result {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };

    if is_anthropic(provider) {
        json!({
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": use_id,
                "content": text,
            }],
        })
    } else {
        json!({
            "role": "tool",
            "tool_call_id": use_id,
            "name": name,
            "content": text,
        })
    }
}

#[cfg(test)]
mod reachability {
    use super::reachable;

    /* The environment is process-wide, so these serialise behind a lock like
    every other env-touching test in this workspace. */
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_model_has_to_live_somewhere_public() {
        let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::remove_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS") };

        for allowed in [
            "https://api.anthropic.com",
            "https://api.openai.com/v1",
            "https://gateway.acme.example:8443/anthropic",
            "https://user:pass@gateway.acme.example/v1",
        ] {
            assert!(reachable(allowed).is_ok(), "{allowed} is a provider");
        }

        /* Every one of these is a way to ask this process to fetch something
        inside the network it runs in, and report the answer into a run the
        author can read. */
        for refused in [
            "http://localhost:11434",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.5",
            "http://192.168.1.1",
            "http://172.16.0.9",
            "http://100.100.100.200",
            "http://[fd00::1]",
            "http://[fe80::1]",
            "http://postgres:5432",
            "http://api.internal/v1",
            "http://0.0.0.0",
            "not-a-url",
        ] {
            let err = reachable(refused).expect_err("{refused} must be refused");
            let said = err.to_string();
            assert!(
                said.contains(refused),
                "the refusal names what was asked for: {said}"
            );
        }
    }

    #[test]
    fn a_deployment_can_say_otherwise() {
        let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };

        /* Self-hosted, everything on one network, the model next door. The
        decision is the deployment's to take, and taking it is explicit. */
        assert!(reachable("http://ollama:11434").is_ok());
        assert!(reachable("http://127.0.0.1:8080").is_ok());

        unsafe { std::env::remove_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS") };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_reads_the_step_it_was_given() {
        let input = json!({
            "candidate": { "name": "Ada", "years": 12 },
            "role": "platform engineer",
        });

        assert_eq!(
            render("Score {{ candidate.name }} for {{role}}.", &input),
            "Score Ada for platform engineer."
        );
        assert_eq!(render("{{candidate.years}} years", &input), "12 years");

        // A field that is not there leaves a visible gap rather than killing
        // the run.
        assert_eq!(render("[{{ nothing.here }}]", &input), "[]");

        // Not a template language, and not a parser to be tricked.
        assert_eq!(render("no placeholders", &input), "no placeholders");
        assert_eq!(render("{{ unclosed", &input), "{{ unclosed");
        assert_eq!(render("", &input), "");
    }

    #[test]
    fn structured_output_is_checked_rather_than_hoped_for() {
        let schema = json!({
            "type": "object",
            "required": ["score", "reason"],
            "properties": {
                "score": { "type": "number" },
                "reason": { "type": "string" },
            },
        });

        let good =
            structured(r#"{"score": 91, "reason": "ships things"}"#, &schema).expect("valid");
        assert_eq!(good["score"], 91);

        // The preamble a model adds, and the fence it likes to wrap JSON in.
        let chatty = structured(
            "Sure! Here is the result:\n```json\n{\"score\": 4, \"reason\": \"thin\"}\n```",
            &schema,
        )
        .expect("valid inside the prose");
        assert_eq!(chatty["reason"], "thin");

        let missing = structured(r#"{"score": 91}"#, &schema).unwrap_err();
        assert!(missing.contains("does not match"), "{missing}");

        let wrong_type = structured(r#"{"score": "high", "reason": "x"}"#, &schema).unwrap_err();
        assert!(wrong_type.contains("does not match"), "{wrong_type}");

        let not_json = structured("I would rather not", &schema).unwrap_err();
        assert!(not_json.contains("not JSON"), "{not_json}");
    }

    #[test]
    fn a_provider_without_a_default_has_to_say_where_it_is() {
        assert_eq!(default_base("anthropic"), "https://api.anthropic.com");
        assert_eq!(default_base("azure"), "", "azure is per-customer");
        assert!(is_anthropic("anthropic"));
        assert!(
            !is_anthropic("openai"),
            "everyone else speaks OpenAI's shape"
        );
    }
}

/// Refuse a `base_url` that points back inside the network this runs in.
///
/// A definition names where its model lives, and that is deliberate: a
/// customer with their own gateway or a proxy in front of a provider is the
/// case BYOK exists for (F-030). But the engine makes that request from inside
/// our network, holding that tenant's credential — so the same field is a way
/// to ask this process to fetch a cloud metadata endpoint, an internal
/// service, or a neighbour's port, and report what came back into a run the
/// author can read.
///
/// So: no loopback, no private range, no link-local, and no bare hostname
/// without a dot, which is how an internal service is usually named. A
/// deployment that genuinely needs one of those — self-hosted, everything on
/// one network — sets `TRAZIUM_ALLOW_INTERNAL_BASE_URLS=1` and takes the
/// decision knowingly.
///
/// ponytail: literals and obvious names only. A hostname that resolves to a
/// private address passes here and is caught by nothing — the proper fix is a
/// connector that checks the address it actually dialled, which also closes
/// DNS rebinding. That is a bigger change than this one and belongs with the
/// security pass, not smuggled in beside it.
fn reachable(base: &str) -> Result<(), EngineError> {
    if std::env::var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS").is_ok() {
        return Ok(());
    }

    let refuse = |why: &str| {
        Err(EngineError::Unrunnable(format!(
            "`{base}` is not somewhere this can call: {why}. A model has to \
             live at a public address, or the deployment has to say otherwise."
        )))
    };

    let Some(after_scheme) = base.split("://").nth(1) else {
        return refuse("no scheme");
    };
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        // Strip credentials and port: `user:pass@host:443`.
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();

    if host.is_empty() {
        return refuse("no host");
    }
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".internal") {
        return refuse("it names this machine or an internal name");
    }

    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        let private = match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    // 100.64/10, which is where a cloud puts its own things.
                    || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    // fc00::/7 unique-local and fe80::/10 link-local.
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if private {
            return refuse("it is an address inside this network");
        }
        return Ok(());
    }

    /* A name with no dot is a container, a service alias, or a search-domain
    lookup — never a provider on the internet. */
    if !host.contains('.') {
        return refuse("a hostname with no domain is an internal name");
    }
    Ok(())
}
