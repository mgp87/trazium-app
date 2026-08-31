//! The harness: what an agent may do, checked before it does it.
//!
//! A model is not an agent. An agent is a model plus the thing that decides
//! which of its requests are allowed to become actions — and that thing is
//! what a regulator, an auditor and an on-call engineer are all actually
//! asking about. So it is a block in the definition, content-addressed like
//! everything else: a different harness is a different version, and which
//! rules were in force during a run is answerable from the log rather than
//! from somebody's memory of what was deployed that week.
//!
//! Four rules, and every one of them is checked *before* the tool runs:
//!
//! - **the allowlist** — which of the tools drawn on the canvas this agent may
//!   actually reach for. The edges already say what is reachable; the harness
//!   is how you deploy a narrower agent without redrawing the graph.
//! - **argument schemas** — per tool, in JSON Schema. A model that asks to
//!   refund `-1` is refused at the door rather than after the money moved.
//! - **output guards** — also JSON Schema, which is where `pattern` lives, so
//!   a regex guard and a shape guard are one language rather than two.
//! - **stop conditions** — consecutive failures, or the model saying something
//!   that means it is stuck. A loop that only counts iterations will happily
//!   burn ten of them repeating one error.
//!
//! Everything here **fails closed**. A harness that does not parse stops the
//! run; it is never skipped. A security control that silently does nothing
//! when it is misconfigured is worse than no control at all, because somebody
//! is relying on it.

use serde_json::{Value, json};
use std::collections::BTreeMap;

/// What happens when a rule is broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Refuse the call and tell the model why. The run continues, the model
    /// gets to try something else, and the refusal is in the log.
    ///
    /// The default, because most violations are a model being wrong rather
    /// than a system being compromised, and killing a run over a malformed
    /// argument teaches people to loosen their rules.
    Block,
    /// Stop the run. For rules that mean something is wrong beyond this turn.
    Fail,
}

impl Action {
    fn parse(what: &str) -> Result<Self, String> {
        match what {
            "block" => Ok(Self::Block),
            "fail" => Ok(Self::Fail),

            /* Deliberately refused rather than quietly accepted.

            Parking a run at an approval releases the node, and resuming
            re-enters it from the top — which for an agent means re-running
            every tool it already called. A harness whose job is to prevent an
            action must not be the reason a payment goes out twice.

            Carrying a transcript across a pause is F-151/F-152. Until then
            this refuses at parse time: a workflow that says `approval` and
            silently behaves like `block` is the exact failure this module
            exists to prevent. */
            "approval" => Err(
                "`on_violation: approval` is not available yet: resuming an approval re-enters \
                 the agent from the start, which would re-run tools it already called. Use \
                 `block` (refuse the call, tell the model) or `fail` (stop the run)."
                    .into(),
            ),
            other => Err(format!(
                "`on_violation` is `block` or `fail`, not `{other}`"
            )),
        }
    }
}

/// The rules for one tool.
#[derive(Debug, Clone, Default)]
pub struct ToolRules {
    /// JSON Schema the model's arguments must satisfy before the tool runs.
    pub args_schema: Option<Value>,
    /// JSON Schema the tool's result must satisfy before the model sees it.
    pub output_schema: Option<Value>,
    /// How many times a failing call is retried, and how long between.
    pub retry: Retry,
    /// The stored secret this tool uses, overriding the tool node's own.
    ///
    /// Scoping, not granting: an agent that may read customers and write
    /// refunds should not hold one key that does both.
    pub credentials: Option<String>,
}

/// What to do about a tool that failed.
#[derive(Debug, Clone, Copy)]
pub struct Retry {
    pub attempts: u32,
    pub backoff_ms: u64,
}

impl Default for Retry {
    /// One attempt: no retry. A tool that is safe to repeat has to say so,
    /// because the engine cannot know whether it charged a card.
    fn default() -> Self {
        Self {
            attempts: 1,
            backoff_ms: 200,
        }
    }
}

/// When the loop gives up regardless of its iteration budget.
#[derive(Debug, Clone, Default)]
pub struct Stop {
    /// Failures in a row before the run stops. Zero means never.
    pub consecutive_errors: u32,
    /// Regexes over what the model says. A model that has started apologising
    /// has usually stopped working, and ten more turns of it costs real money.
    pub output_matches: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Harness {
    pub on_violation: Option<Action>,
    /// Empty means the harness declares no allowlist, and the drawn edges are
    /// the allowlist — which is what an agent without a harness has.
    pub tools: BTreeMap<String, ToolRules>,
    pub stop: Stop,
    /// The canonical hash of the harness block as written.
    ///
    /// The definition's hash already covers it, but "which rules were in force
    /// during this run" should be answerable from one field in the log rather
    /// than by fetching a definition and reading it.
    pub hash: String,
}

/// A rule that was broken, in the words of the rule.
#[derive(Debug, Clone)]
pub struct Violation {
    /// Which rule, as an identifier a dashboard can group by.
    pub rule: &'static str,
    /// The tool it was about, when it was about one.
    pub tool: Option<String>,
    /// What actually happened, for the person reading the timeline.
    pub detail: String,
}

impl Violation {
    pub fn event(&self, iteration: i64, action: Action, harness_hash: &str) -> Value {
        json!({
            "iteration": iteration,
            "rule": self.rule,
            "tool": self.tool,
            "detail": self.detail,
            "action": match action {
                Action::Block => "block",
                Action::Fail => "fail",
            },
            // Which harness said so. See `Harness::hash`.
            "harness": harness_hash,
        })
    }

    /// What the model is told. It is not shown the rule's name — it is shown
    /// what it did wrong, because the point is a better next attempt.
    pub fn as_refusal(&self) -> Value {
        json!({ "error": format!("refused by this workflow's harness: {}", self.detail) })
    }
}

fn object<'a>(v: &'a Value, key: &str) -> Option<&'a serde_json::Map<String, Value>> {
    v.get(key).and_then(|v| v.as_object())
}

/// Compile a schema once, so a bad schema is a deploy-time answer.
fn check_schema(schema: &Value, what: &str) -> Result<(), String> {
    jsonschema::validator_for(schema)
        .map(|_| ())
        .map_err(|e| format!("{what} is not a valid JSON Schema: {e}"))
}

impl Harness {
    /// Read the `harness` block, if there is one.
    ///
    /// `Ok(None)` means the node has no harness. Every other problem is an
    /// error: see the module note about failing closed.
    pub fn of(node: &trazium_core::def::Node) -> Result<Option<Self>, String> {
        let Some(raw) = node.config.get("harness") else {
            return Ok(None);
        };
        let block = raw
            .as_object()
            .ok_or("`harness` is a block of rules, not a value")?;

        let mut harness = Self {
            hash: trazium_core::canon::hash(raw)
                .map_err(|e| format!("this harness cannot be hashed: {e}"))?,
            ..Self::default()
        };

        if let Some(action) = block.get("on_violation") {
            let name = action
                .as_str()
                .ok_or("`on_violation` is a word, not a value")?;
            harness.on_violation = Some(Action::parse(name)?);
        }

        for (tool, rules) in object(raw, "tools").into_iter().flatten() {
            let rules = rules
                .as_object()
                .ok_or_else(|| format!("the rules for tool `{tool}` are a block, not a value"))?;

            let mut parsed = ToolRules::default();

            if let Some(schema) = rules.get("args_schema") {
                check_schema(schema, &format!("the argument schema for `{tool}`"))?;
                parsed.args_schema = Some(schema.clone());
            }
            if let Some(schema) = rules.get("output_schema") {
                check_schema(schema, &format!("the output schema for `{tool}`"))?;
                parsed.output_schema = Some(schema.clone());
            }
            if let Some(retry) = rules.get("retry") {
                let attempts = retry.get("attempts").and_then(|v| v.as_u64()).unwrap_or(1);
                if attempts == 0 {
                    return Err(format!(
                        "`retry.attempts` for `{tool}` is 0, which would never call it — \
                         to forbid a tool, leave it out of the allowlist"
                    ));
                }
                /* A cap rather than a warning. Twenty retries against a
                third-party API is not a retry policy, it is an outage
                somebody caused on purpose. */
                if attempts > 10 {
                    return Err(format!(
                        "`retry.attempts` for `{tool}` is {attempts}; the most this will do is 10"
                    ));
                }
                parsed.retry = Retry {
                    attempts: attempts as u32,
                    backoff_ms: retry
                        .get("backoff_ms")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(200)
                        .min(30_000),
                };
            }
            parsed.credentials = rules
                .get("credentials")
                .and_then(|v| v.as_str())
                .map(str::to_string);

            harness.tools.insert(tool.clone(), parsed);
        }

        if let Some(stop) = object(raw, "stop") {
            harness.stop.consecutive_errors = stop
                .get("consecutive_errors")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;

            for pattern in stop
                .get("output_matches")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                let pattern = pattern
                    .as_str()
                    .ok_or("every entry in `stop.output_matches` is a pattern, as text")?;
                /* Compiled here so a broken pattern is a deploy-time answer.
                JSON Schema's `pattern` is the same regex engine used for the
                guards above, so there is one pattern language in this file
                rather than two. */
                check_schema(
                    &json!({ "type": "string", "pattern": pattern }),
                    &format!("the stop pattern `{pattern}`"),
                )?;
                harness.stop.output_matches.push(pattern.to_string());
            }
        }

        Ok(Some(harness))
    }

    /// What happens when a rule breaks. `Block` unless the harness says else.
    pub fn action(&self) -> Action {
        self.on_violation.unwrap_or(Action::Block)
    }

    /// Whether this harness narrows the drawn tools at all.
    fn has_allowlist(&self) -> bool {
        !self.tools.is_empty()
    }

    /// The rules for a tool, if the harness names it.
    pub fn rules(&self, tool: &str) -> Option<&ToolRules> {
        self.tools.get(tool)
    }

    /// Every check that can be made before the tool runs.
    ///
    /// The order matters: reachable, then allowed, then well-argued. A model
    /// asking for a tool that does not exist and a model asking for one it is
    /// forbidden should not get the same answer by accident — the first is a
    /// mistake, the second is the harness doing its job.
    pub fn before(&self, tool: &str, arguments: &Value) -> Option<Violation> {
        if self.has_allowlist() && !self.tools.contains_key(tool) {
            return Some(Violation {
                rule: "tool.not_allowed",
                tool: Some(tool.into()),
                detail: format!(
                    "`{tool}` is not in this agent's allowlist; it may use: {}",
                    self.tools.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
            });
        }

        let schema = self.rules(tool).and_then(|r| r.args_schema.as_ref())?;

        /* Validated before the tool is reached, which is the whole point. A
        refund of -1 checked afterwards is a refund of -1. */
        let validator = jsonschema::validator_for(schema).ok()?;
        let error = validator.iter_errors(arguments).next()?;
        Some(Violation {
            rule: "arguments.invalid",
            tool: Some(tool.into()),
            detail: format!("`{tool}` was called with arguments it does not accept: {error}"),
        })
    }

    /// The guard on what a tool gave back.
    pub fn after(&self, tool: &str, output: &Value) -> Option<Violation> {
        let schema = self.rules(tool).and_then(|r| r.output_schema.as_ref())?;
        let validator = jsonschema::validator_for(schema).ok()?;
        let error = validator.iter_errors(output).next()?;
        Some(Violation {
            rule: "output.rejected",
            tool: Some(tool.into()),
            detail: format!("`{tool}` returned something this workflow does not accept: {error}"),
        })
    }

    /// Whether the loop should stop, and why.
    ///
    /// Checked after each turn: the two things that mean "this is not going to
    /// work" long before an iteration budget notices.
    pub fn should_stop(&self, consecutive_errors: u32, said: &str) -> Option<Violation> {
        if self.stop.consecutive_errors > 0 && consecutive_errors >= self.stop.consecutive_errors {
            return Some(Violation {
                rule: "stop.consecutive_errors",
                tool: None,
                detail: format!(
                    "{consecutive_errors} tool calls failed in a row; this harness stops at {}",
                    self.stop.consecutive_errors
                ),
            });
        }

        for pattern in &self.stop.output_matches {
            let matches =
                jsonschema::validator_for(&json!({ "type": "string", "pattern": pattern }))
                    .map(|v| v.is_valid(&Value::String(said.to_string())))
                    .unwrap_or(false);
            if matches {
                return Some(Violation {
                    rule: "stop.output_matches",
                    tool: None,
                    detail: format!(
                        "what the model said matches this harness's stop pattern `{pattern}`"
                    ),
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trazium_core::def::Definition;

    fn agent_with(harness: &str) -> Result<Option<Harness>, String> {
        let yaml = format!(
            "version: 1\nname: n\nnodes:\n  - id: t\n    type: trigger.manual\n  - id: a\n    \
             type: model.agent\n    config:\n{harness}\nedges:\n  - {{ from: t, to: a }}\n"
        );
        let def = Definition::parse(&yaml).expect("the fixture parses");
        let node = def.nodes.iter().find(|n| n.id == "a").expect("the agent");
        Harness::of(node)
    }

    const REFUNDS: &str = "      harness:\n        on_violation: block\n        tools:\n          \
                           refund:\n            args_schema:\n              type: object\n              \
                           required: [amount]\n              properties:\n                amount:\n                  \
                           type: integer\n                  minimum: 1\n                  maximum: 5000\n";

    #[test]
    fn a_node_without_a_harness_has_none() {
        assert!(
            agent_with("      prompt: hello\n")
                .expect("parses")
                .is_none(),
            "no harness block is not an empty harness"
        );
    }

    #[test]
    fn an_argument_is_refused_before_the_tool_is_reached() {
        let harness = agent_with(REFUNDS).expect("parses").expect("a harness");

        assert!(
            harness
                .before("refund", &json!({ "amount": 250 }))
                .is_none(),
            "a call within the rules goes through"
        );

        /* The case the whole feature exists for. This is checked with no
        network and no tool: the money has not moved, and cannot. */
        let refused = harness
            .before("refund", &json!({ "amount": -1 }))
            .expect("a negative refund is refused");
        assert_eq!(refused.rule, "arguments.invalid");
        assert!(
            refused.detail.contains("refund"),
            "the message names the tool: {}",
            refused.detail
        );

        assert!(
            harness
                .before("refund", &json!({ "amount": 900_000 }))
                .is_some(),
            "and so is one above the ceiling"
        );
        assert!(
            harness.before("refund", &json!({})).is_some(),
            "and one that omits the amount entirely"
        );
    }

    #[test]
    fn a_tool_outside_the_allowlist_is_refused_by_name() {
        let harness = agent_with(REFUNDS).expect("parses").expect("a harness");
        let refused = harness
            .before("delete_customer", &json!({}))
            .expect("not on the list");
        assert_eq!(refused.rule, "tool.not_allowed");
        assert!(
            refused.detail.contains("refund"),
            "and is told what it may use instead: {}",
            refused.detail
        );
    }

    #[test]
    fn an_output_guard_is_a_schema_and_a_pattern_at_once() {
        let harness = agent_with(
            "      harness:\n        tools:\n          lookup:\n            output_schema:\n              \
             type: object\n              required: [id]\n              properties:\n                id:\n                  \
             type: string\n                  pattern: \"^cus_\"\n",
        )
        .expect("parses")
        .expect("a harness");

        assert!(harness.after("lookup", &json!({ "id": "cus_9" })).is_none());
        assert!(
            harness
                .after("lookup", &json!({ "id": "acct_9" }))
                .is_some(),
            "the pattern is enforced, which is what makes a regex guard and a shape guard one thing"
        );
        assert!(harness.after("lookup", &json!({})).is_some());
    }

    #[test]
    fn a_harness_that_does_not_parse_stops_the_run() {
        /* Every one of these used to be a way to deploy a control that does
        nothing. A harness is only worth having if a broken one is loud. */
        for (what, block) in [
            (
                "a schema that is not a schema",
                "      harness:\n        tools:\n          t:\n            args_schema:\n              type: \"not-a-type\"\n",
            ),
            (
                "an unknown action",
                "      harness:\n        on_violation: warn\n",
            ),
            (
                "a pattern that does not compile",
                "      harness:\n        stop:\n          output_matches: [\"(unclosed\"]\n",
            ),
            (
                "a tool with no rules block",
                "      harness:\n        tools:\n          t: 3\n",
            ),
            (
                "zero retries",
                "      harness:\n        tools:\n          t:\n            retry:\n              attempts: 0\n",
            ),
        ] {
            assert!(
                agent_with(block).is_err(),
                "{what} should refuse to deploy, not be ignored"
            );
        }
    }

    #[test]
    fn approval_is_refused_rather_than_half_implemented() {
        let refused = agent_with("      harness:\n        on_violation: approval\n")
            .expect_err("approval is not available");
        assert!(
            refused.contains("re-run tools it already called"),
            "and says why, because the reason is the whole argument: {refused}"
        );
    }

    #[test]
    fn the_loop_stops_before_its_budget_when_it_is_clearly_stuck() {
        let harness = agent_with(
            "      harness:\n        stop:\n          consecutive_errors: 3\n          \
             output_matches: [\"(?i)i cannot\"]\n",
        )
        .expect("parses")
        .expect("a harness");

        assert!(harness.should_stop(2, "working on it").is_none());
        let stopped = harness
            .should_stop(3, "working on it")
            .expect("three in a row");
        assert_eq!(stopped.rule, "stop.consecutive_errors");

        let gave_up = harness
            .should_stop(0, "I cannot help with that")
            .expect("the model said so");
        assert_eq!(gave_up.rule, "stop.output_matches");
    }

    #[test]
    fn a_different_harness_is_a_different_version() {
        /* The property the whole design rests on: the rules are in the
        definition, so they are in the hash. Nobody can change what an agent is
        allowed to do without it being a deploy somebody can see. */
        let one = agent_with(REFUNDS).expect("parses").expect("a harness");
        let loosened = REFUNDS.replace("maximum: 5000", "maximum: 500000");
        let two = agent_with(&loosened).expect("parses").expect("a harness");

        assert_ne!(
            one.hash, two.hash,
            "raising a refund ceiling is a new harness"
        );
    }
}
