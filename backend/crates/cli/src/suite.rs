//! Test suites: a file of cases, run in CI, that fail a pull request loudly.
//!
//! A suite is a YAML file committed next to the workflows it tests. Each case
//! starts a test run — against a cassette, or with faults, or plain — and says
//! what it expects: that the run completed, or that it failed at a particular
//! node. `trazium test --suite` runs them all, prints a report a person reads
//! in a CI log, and exits non-zero if any case did not get what it expected.
//!
//! The point is the exit code and the annotations. A workflow broken in a pull
//! request should turn the check red, and the reason should be readable in the
//! diff view without opening the run — which is why a failure is both a line in
//! the report and, under GitHub Actions, an `::error::` annotation on the case.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;

use crate::Client;

#[derive(Debug, Deserialize)]
pub struct Suite {
    #[serde(default)]
    pub suite: Option<String>,
    pub cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
pub struct Case {
    pub name: String,
    pub workflow: String,
    /// A cassette to replay: a UUID, or a name resolved to the newest cassette
    /// with that name for the workflow — so a committed suite names a cassette
    /// rather than pinning an id that changes when it is re-recorded.
    #[serde(default)]
    pub cassette: Option<String>,
    #[serde(default)]
    pub faults: BTreeMap<String, String>,
    #[serde(default)]
    pub input: serde_json::Value,
    pub expect: Expect,
}

#[derive(Debug, Deserialize)]
pub struct Expect {
    /// `completed` or `failed`.
    pub state: String,
    /// For a failed case, the node the failure surfaced at. Optional: a case
    /// can assert only that a run failed, not exactly where — but naming the
    /// node is what turns "it broke" into "the malformed output reached the
    /// guard", which is the assertion worth writing.
    #[serde(default)]
    pub at: Option<String>,
}

/// What a run actually did, distilled to what an expectation checks.
pub struct Outcome {
    pub state: String,
    /// The node the run failed at, if it failed.
    pub failed_at: Option<String>,
}

/// Whether an outcome met a case's expectation, and why not.
///
/// Pure, so the whole matrix of expectation against outcome is testable without
/// a server. This is the part a bug would hide in — an assertion that passes
/// when it should fail is a green check on a broken workflow.
pub fn check(expect: &Expect, outcome: &Outcome) -> Result<(), String> {
    if outcome.state != expect.state {
        return Err(format!(
            "expected the run to be {}, it was {}",
            expect.state, outcome.state
        ));
    }
    if let Some(at) = &expect.at {
        match &outcome.failed_at {
            Some(node) if node == at => {}
            Some(node) => {
                return Err(format!(
                    "expected the failure at `{at}`, it was at `{node}`"
                ));
            }
            None => {
                return Err(format!(
                    "expected a failure at `{at}`, the run did not fail there"
                ));
            }
        }
    }
    Ok(())
}

impl Suite {
    pub fn parse(text: &str) -> Result<Self> {
        let suite: Suite = serde_yml::from_str(text).context("the suite is not valid YAML")?;
        if suite.cases.is_empty() {
            anyhow::bail!("a suite with no cases tests nothing");
        }
        for case in &suite.cases {
            if !matches!(case.expect.state.as_str(), "completed" | "failed") {
                anyhow::bail!(
                    "case `{}` expects state `{}`, which is not `completed` or `failed`",
                    case.name,
                    case.expect.state
                );
            }
            for (node, kind) in &case.faults {
                if !matches!(kind.as_str(), "timeout" | "500" | "malformed") {
                    anyhow::bail!(
                        "case `{}` injects fault `{kind}` on `{node}`, which is not one of \
                         timeout, 500, malformed",
                        case.name
                    );
                }
            }
        }
        Ok(suite)
    }
}

/// Run every case in a suite, print a report, and return whether all passed.
///
/// The report is written as it goes — a suite of thirty cases should not go
/// silent for a minute and then print everything at once, because a CI log
/// nobody sees progress in is a CI log people learn to distrust.
pub async fn run(client: &Client, path: &std::path::Path) -> Result<bool> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading the suite at {}", path.display()))?;
    let suite = Suite::parse(&text)?;
    let annotate = std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true");

    if let Some(name) = &suite.suite {
        println!("suite: {name}");
    }

    let mut passed = 0usize;
    let mut failed = 0usize;

    for case in &suite.cases {
        match run_case(client, case).await {
            Ok(()) => {
                passed += 1;
                println!("  ✓ {}", case.name);
            }
            Err(why) => {
                failed += 1;
                println!("  ✗ {}: {why}", case.name);
                /* An annotation surfaces the failure in the pull request's
                files view, so a reviewer sees which case broke without opening
                the run. */
                if annotate {
                    println!("::error title=Test failed::{}: {why}", case.name);
                }
            }
        }
    }

    println!();
    println!(
        "{} passed, {} failed, {} total",
        passed,
        failed,
        passed + failed
    );
    Ok(failed == 0)
}

/// Start one case's run, wait for it, and check it against the expectation.
async fn run_case(client: &Client, case: &Case) -> Result<(), String> {
    let cassette = match &case.cassette {
        Some(reference) => Some(resolve_cassette(client, &case.workflow, reference).await?),
        None => None,
    };

    let started = client
        .start_test_input(
            &case.workflow,
            cassette.as_deref(),
            "fail",
            &case.faults,
            &case.input,
        )
        .await
        .map_err(|e| e.to_string())?;
    let id = started
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("the run was not created")?
        .to_string();

    let outcome = settle(client, &id).await?;
    check(&case.expect, &outcome)
}

/// A cassette reference is a UUID as-is, or a name resolved to the newest
/// cassette with that name for this workflow.
async fn resolve_cassette(
    client: &Client,
    workflow: &str,
    reference: &str,
) -> Result<String, String> {
    if uuid::Uuid::parse_str(reference).is_ok() {
        return Ok(reference.to_string());
    }
    let all = client
        .cassettes(Some(workflow))
        .await
        .map_err(|e| e.to_string())?;
    all.iter()
        .find(|c| c.get("name").and_then(|v| v.as_str()) == Some(reference))
        .and_then(|c| c.get("id").and_then(|v| v.as_str()).map(str::to_string))
        .ok_or_else(|| format!("no cassette named `{reference}` for `{workflow}`"))
}

/// Wait for a run to reach a terminal state, then read its outcome.
async fn settle(client: &Client, id: &str) -> Result<Outcome, String> {
    let mut run = serde_json::Value::Null;
    for _ in 0..400 {
        run = client.run(id).await.map_err(|e| e.to_string())?;
        if matches!(
            run.get("state").and_then(|v| v.as_str()),
            Some("completed" | "failed" | "cancelled")
        ) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let state = run
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("?")
        .to_string();

    /* Where it failed, from the `run.failed` event's node. Read only when it
    failed — a completed run has no failure to locate, and asking for one would
    be a request nobody needs. */
    let failed_at = if state == "failed" {
        client
            .events(id)
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|e| e.get("type").and_then(|v| v.as_str()) == Some("run.failed"))
            .and_then(|e| e.get("node").and_then(|v| v.as_str()).map(str::to_string))
    } else {
        None
    };

    Ok(Outcome { state, failed_at })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expect(state: &str, at: Option<&str>) -> Expect {
        Expect {
            state: state.into(),
            at: at.map(str::to_string),
        }
    }

    #[test]
    fn a_matching_outcome_passes() {
        assert!(
            check(
                &expect("completed", None),
                &Outcome {
                    state: "completed".into(),
                    failed_at: None
                }
            )
            .is_ok()
        );
        assert!(
            check(
                &expect("failed", Some("check")),
                &Outcome {
                    state: "failed".into(),
                    failed_at: Some("check".into())
                }
            )
            .is_ok()
        );
    }

    #[test]
    fn a_wrong_state_fails_with_both_states_named() {
        let why = check(
            &expect("completed", None),
            &Outcome {
                state: "failed".into(),
                failed_at: Some("score".into()),
            },
        )
        .unwrap_err();
        assert!(why.contains("completed") && why.contains("failed"), "{why}");
    }

    #[test]
    fn a_failure_at_the_wrong_node_is_caught() {
        // The assertion that matters for fault injection: malformed should
        // fail at the guard, not at the fault. A case that expected `check`
        // and got `score` must not pass.
        let why = check(
            &expect("failed", Some("check")),
            &Outcome {
                state: "failed".into(),
                failed_at: Some("score".into()),
            },
        )
        .unwrap_err();
        assert!(why.contains("check") && why.contains("score"), "{why}");
    }

    #[test]
    fn asserting_a_node_but_not_failing_there_is_caught() {
        let why = check(
            &expect("failed", Some("check")),
            &Outcome {
                state: "failed".into(),
                failed_at: None,
            },
        )
        .unwrap_err();
        assert!(why.contains("did not fail"), "{why}");
    }

    #[test]
    fn a_suite_parses_and_validates() {
        let suite = Suite::parse(
            "suite: screening\ncases:\n  \
             - name: clean\n    workflow: screening\n    expect: { state: completed }\n  \
             - name: timeout\n    workflow: screening\n    faults: { score: timeout }\n    \
             expect: { state: failed, at: score }\n",
        )
        .expect("parses");
        assert_eq!(suite.cases.len(), 2);
        assert_eq!(
            suite.cases[1].faults.get("score").map(String::as_str),
            Some("timeout")
        );
        assert_eq!(suite.cases[1].expect.at.as_deref(), Some("score"));
    }

    #[test]
    fn a_typo_in_a_suite_is_refused_rather_than_ignored() {
        // A fault kind nobody recognises, or a state that is not a state, would
        // otherwise be a case that never checks what it meant to.
        assert!(Suite::parse("cases:\n  - name: x\n    workflow: w\n    faults: { n: teimout }\n    expect: { state: failed }\n").is_err());
        assert!(
            Suite::parse("cases:\n  - name: x\n    workflow: w\n    expect: { state: done }\n")
                .is_err()
        );
        assert!(Suite::parse("cases: []\n").is_err());
    }
}
