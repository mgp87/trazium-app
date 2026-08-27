//! Reading a secret back, which is the one thing that returns plaintext.
//!
//! Envelope encryption lives in `trazium_core::crypto`; this is where a tenant's
//! data key is fetched or created, and where a stored value is opened. It lives
//! in the runtime because the engine is what needs a value — immediately before
//! the node that uses it runs, and never a moment earlier.
//!
//! Nothing here logs a value, and nothing returns one to HTTP. The api writes
//! secrets and lists their metadata; the engine reads them.

use sqlx::{PgConnection, Row};
use trazium_core::crypto::DataKey;
use uuid::Uuid;

use crate::EngineError;

/// The tenant's data key, made on first use.
///
/// One key per tenant is what keeps a compromise to one customer, and what
/// makes rotating the master key a row per tenant rather than a row per secret.
pub async fn data_key(tx: &mut PgConnection, org_id: Uuid) -> Result<DataKey, EngineError> {
    let existing: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT wrapped_data_key FROM tenant_keys WHERE org_id = $1")
            .bind(org_id)
            .fetch_optional(&mut *tx)
            .await?;

    if let Some(wrapped) = existing {
        return Ok(DataKey::unwrap_from(&wrapped)?);
    }

    let key = DataKey::generate();
    sqlx::query(
        "INSERT INTO tenant_keys (org_id, wrapped_data_key) VALUES ($1, $2)
         ON CONFLICT (org_id) DO NOTHING",
    )
    .bind(org_id)
    .bind(key.wrap()?)
    .execute(&mut *tx)
    .await?;

    /* Another request may have created it first. Read back rather than assume:
    two data keys for one tenant would mean half its secrets unreadable. */
    let wrapped: Vec<u8> =
        sqlx::query_scalar("SELECT wrapped_data_key FROM tenant_keys WHERE org_id = $1")
            .bind(org_id)
            .fetch_one(&mut *tx)
            .await?;
    Ok(DataKey::unwrap_from(&wrapped)?)
}

/// Resolve one secret's value.
///
/// The only path that returns plaintext, and it is not reachable over HTTP:
/// there is no endpoint that calls it, only the engine, immediately before the
/// node that needs the value runs.
pub async fn resolve(
    tx: &mut PgConnection,
    org_id: Uuid,
    name: &str,
    env: &str,
) -> Result<Option<String>, EngineError> {
    let row = sqlx::query(
        "SELECT ciphertext FROM secrets
          WHERE name = $1 AND env_slug = $2",
    )
    .bind(name)
    .bind(env)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else { return Ok(None) };
    let key = data_key(&mut *tx, org_id).await?;
    let plain = key.open(&row.get::<Vec<u8>, _>("ciphertext"))?;

    sqlx::query("UPDATE secrets SET last_used_at = now() WHERE name = $1 AND env_slug = $2")
        .bind(name)
        .bind(env)
        .execute(&mut *tx)
        .await?;

    Ok(String::from_utf8(plain).ok())
}

/// Every `{{secrets.name}}` a definition mentions.
///
/// Walked over the whole definition rather than a known set of fields: a
/// customer can put a reference in any config value, and a check that only
/// looked where we expected would pass a definition that fails at run time.
pub fn referenced(def: &trazium_core::def::Definition) -> std::collections::BTreeSet<String> {
    let mut found = std::collections::BTreeSet::new();
    for node in &def.nodes {
        for value in node.config.values() {
            collect(value, &mut found);
        }
    }
    found
}

fn collect(value: &serde_json::Value, found: &mut std::collections::BTreeSet<String>) {
    match value {
        serde_json::Value::String(s) => {
            for name in names_in(s) {
                found.insert(name);
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| collect(i, found)),
        serde_json::Value::Object(map) => map.values().for_each(|v| collect(v, found)),
        _ => {}
    }
}

/// `{{secrets.slack_token}}` → `slack_token`.
pub fn names_in(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else { break };
        let inner = after[..close].trim();
        if let Some(name) = inner.strip_prefix("secrets.") {
            let name = name.trim();
            if !name.is_empty() {
                names.push(name.to_string());
            }
        }
        rest = &after[close + 2..];
    }
    names
}

/// Which of these names the tenant does not have in this environment.
///
/// Asked at promote time (F-034), so a definition that would fail three hours
/// into a run fails while somebody is looking at the screen that promoted it.
pub async fn missing(
    tx: &mut PgConnection,
    env: &str,
    names: &std::collections::BTreeSet<String>,
) -> Result<Vec<String>, EngineError> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let wanted: Vec<String> = names.iter().cloned().collect();
    let present: Vec<String> =
        sqlx::query_scalar("SELECT name FROM secrets WHERE env_slug = $1 AND name = ANY($2)")
            .bind(env)
            .bind(&wanted)
            .fetch_all(&mut *tx)
            .await?;

    Ok(wanted
        .into_iter()
        .filter(|n| !present.contains(n))
        .collect())
}

/// The values a step resolved, and what to do about them.
///
/// The second half of "secure by default": the first is that a value is never
/// written, and this is that a value which somehow reaches a payload anyway —
/// a customer who put a reference in a prompt, a provider that echoed it back —
/// is masked before the payload is hashed and stored. Belt and braces, because
/// the log is append-only and a leak into it cannot be taken back.
#[derive(Default)]
pub struct Redactor {
    values: Vec<String>,
}

impl Redactor {
    pub fn remember(&mut self, value: &str) {
        // Short values are not secrets worth masking and would mask half the
        // log if they were: a two-character value appears everywhere.
        if value.len() >= 8 {
            self.values.push(value.to_string());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Mask every known value anywhere in a payload.
    pub fn apply(&self, value: &serde_json::Value) -> serde_json::Value {
        if self.values.is_empty() {
            return value.clone();
        }
        match value {
            serde_json::Value::String(s) => {
                let mut out = s.clone();
                for secret in &self.values {
                    if out.contains(secret.as_str()) {
                        out = out.replace(secret.as_str(), "«redacted»");
                    }
                }
                serde_json::Value::String(out)
            }
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.iter().map(|i| self.apply(i)).collect())
            }
            serde_json::Value::Object(map) => serde_json::Value::Object(
                map.iter()
                    .map(|(k, v)| (k.clone(), self.apply(v)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn references_are_found_wherever_a_customer_put_them() {
        let def = trazium_core::def::Definition::parse(
            r#"
version: 1
name: n
nodes:
  - id: t
    type: trigger.manual
  - id: post
    type: connection.slack
    config:
      token: "{{secrets.slack_token}}"
      headers:
        authorization: "Bearer {{ secrets.api_token }}"
      tags: ["{{secrets.slack_token}}", "plain"]
edges:
  - { from: t, to: post }
"#,
        )
        .expect("valid");

        let found = referenced(&def);
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            vec!["api_token", "slack_token"],
            "nested, in a list, and with whitespace — all of them"
        );
    }

    #[test]
    fn a_reference_is_not_every_placeholder() {
        assert_eq!(names_in("{{ secrets.a_token }}"), vec!["a_token"]);
        assert!(names_in("{{ candidate.name }}").is_empty());
        assert!(names_in("no placeholders").is_empty());
        assert!(names_in("{{ secrets. }}").is_empty());
        assert!(names_in("{{ unclosed").is_empty());
    }

    #[test]
    fn a_known_value_is_masked_wherever_it_appears() {
        let mut redactor = Redactor::default();
        redactor.remember("xoxb-a-real-slack-token");
        // Too short to be worth masking, and masking it would mask half a log.
        redactor.remember("abc");

        let payload = json!({
            "prompt": "call with xoxb-a-real-slack-token please",
            "nested": { "list": ["xoxb-a-real-slack-token", "abc"] },
            "number": 7,
        });

        let masked = redactor.apply(&payload);
        assert_eq!(masked["prompt"], "call with «redacted» please");
        assert_eq!(masked["nested"]["list"][0], "«redacted»");
        assert_eq!(masked["nested"]["list"][1], "abc", "short values are left");
        assert_eq!(masked["number"], 7);

        assert_eq!(
            Redactor::default().apply(&payload),
            payload,
            "a run that resolved nothing pays nothing"
        );
    }
}
