//! Telling a person a run is waiting for them.
//!
//! An approval that nobody hears about is a run that stalls until somebody
//! happens to open the app. Email is the channel that reaches a manager who
//! does not have an account yet, which is most of them on a design partner's
//! first week.
//!
//! The link carries a token signed for exactly one approval: forwarding the
//! email hands over one decision rather than an account, and the token stops
//! working the moment that decision is made. Signed with a key derived from the
//! deployment master key, so there is one secret to protect rather than two.
//!
//! Sending is best effort and never fails a run. A run that failed because a
//! mail provider was down would be a run that failed for a reason that has
//! nothing to do with the workflow — and the approval is in the log and the
//! inbox regardless.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use uuid::Uuid;

/// The token an email link carries: an HMAC over exactly this approval.
///
/// Signed with a key derived from the deployment's master key — one secret to
/// protect rather than two. It names the tenant, the run and the seq, so it
/// opens one decision and nothing else, and it stops working the moment that
/// decision is made.
pub fn link_token(org_id: Uuid, run_id: Uuid, seq: i64) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(&trazium_core::crypto::derived_key(b"approval-link"))
            .expect("hmac takes any key");
    mac.update(format!("{org_id}:{run_id}:{seq}").as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .fold(String::new(), |mut acc, b| {
            use std::fmt::Write as _;
            let _ = write!(acc, "{b:02x}");
            acc
        })
}

pub fn token_matches(org_id: Uuid, run_id: Uuid, seq: i64, presented: &str) -> bool {
    let expected = link_token(org_id, run_id, seq);
    // Constant time: a comparison that returns early tells somebody how much of
    // a forgery was right.
    expected.len() == presented.len()
        && expected
            .bytes()
            .zip(presented.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

/// Where the app lives, for the link a person clicks.
fn app_base() -> String {
    std::env::var("TRAZIUM_APP_URL").unwrap_or_else(|_| "http://localhost:3001".into())
}

/// Tell somebody an approval is waiting. Best effort, always.
pub async fn approval_email(
    org_id: Uuid,
    run_id: Uuid,
    seq: i64,
    to: &str,
    question: &str,
    summary: &str,
) {
    let Ok(api_key) = std::env::var("RESEND_API_KEY") else {
        /* No mail configured is a normal state — a self-hosted install may have
        no outbound mail at all — so it is a line in the log, not an error. */
        tracing::info!(
            "approval {run_id}/{seq} is waiting; no RESEND_API_KEY, so nobody was emailed"
        );
        return;
    };

    let token = link_token(org_id, run_id, seq);
    let link = format!("{}/approvals/{run_id}/{seq}?token={token}", app_base());
    let from = std::env::var("TRAZIUM_MAIL_FROM")
        .unwrap_or_else(|_| "Trazium <notifications@trazium.com>".into());

    let body = serde_json::json!({
        "from": from,
        "to": [to],
        "subject": format!("Approval needed: {question}"),
        // Plain text: an approval is a sentence and a link, and HTML mail is a
        // rendering problem nobody asked for.
        "text": format!(
            "{question}\n\n{summary}\n\nDecide: {link}\n\n\
             This link decides this one approval and stops working once it has."
        ),
    });

    let sent = reqwest::Client::new()
        .post("https://api.resend.com/emails")
        .header("authorization", format!("Bearer {api_key}"))
        .json(&body)
        .send()
        .await;

    match sent {
        Ok(res) if res.status().is_success() => {}
        Ok(res) => tracing::warn!(
            "approval {run_id}/{seq}: mail refused with {}",
            res.status()
        ),
        Err(e) => tracing::warn!("approval {run_id}/{seq}: mail not sent: {e}"),
    }
}
