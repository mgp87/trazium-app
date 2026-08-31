//! The agent loop: a model that can reach for the workflow's own nodes.
//!
//! An agent node names tools, and each tool is a node in the same definition —
//! so what an agent may do is drawn on the canvas and reviewed in the same diff
//! as everything else. There is no separate registry of capabilities to keep in
//! step with the workflow, and no way for an agent to acquire one at runtime.
//!
//! Every iteration is bounded twice: by a count, and by a budget in tokens. A
//! loop that only counts is a loop that can spend a fortune in ten turns on a
//! long context, and a loop that only budgets is one that can spin cheaply
//! forever. Both stop cleanly — the run fails with a sentence naming which
//! bound was reached, never a process that has to be killed.
//!
//! Every decision is an event. `agent.decision {iteration, tool, args_hash,
//! text}` per turn, so "why did it call that?" is answerable from the log by
//! somebody who was not there — which is the difference between an agent a
//! regulator will accept and a black box with good intentions.

use serde_json::{Value, json};
use trazium_core::{canon, def::Definition};

/// What bounds one agent node.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub max_iterations: i64,
    /// Total tokens across every turn. Zero means unbounded, which a
    /// definition has to say explicitly.
    pub max_tokens: i64,
}

impl Default for Bounds {
    /// Ten turns is enough for a three-hop task and short of a runaway; the
    /// token budget is what actually protects a customer's bill, and this is a
    /// conservative default somebody will raise deliberately.
    fn default() -> Self {
        Self {
            max_iterations: 10,
            max_tokens: 100_000,
        }
    }
}

impl Bounds {
    pub fn of(node: &trazium_core::def::Node) -> Self {
        let default = Self::default();
        Self {
            max_iterations: node
                .config
                .get("max_iterations")
                .and_then(|v| v.as_i64())
                .unwrap_or(default.max_iterations),
            max_tokens: node
                .config
                .get("budget_tokens")
                .and_then(|v| v.as_i64())
                .unwrap_or(default.max_tokens),
        }
    }

    /// Why the loop stopped, if it has to.
    pub fn exceeded(self, iteration: i64, spent: i64) -> Option<String> {
        if iteration >= self.max_iterations {
            return Some(format!(
                "this agent reached {iteration} iterations; the limit is {}",
                self.max_iterations
            ));
        }
        if self.max_tokens > 0 && spent >= self.max_tokens {
            return Some(format!(
                "this agent spent {spent} tokens; the budget is {}",
                self.max_tokens
            ));
        }
        None
    }
}

/// The tools an agent node may reach for: the nodes it points at.
///
/// Drawn on the canvas, versioned in the definition, and impossible to widen
/// at runtime. A tool's description is the node's own `description`, and its
/// argument schema the node's `input_schema` — both optional, both just fields
/// a person filled in.
pub fn tools_of(def: &Definition, agent: &str) -> Vec<crate::llm::Tool> {
    def.edges
        .iter()
        .filter(|e| e.from == agent)
        .filter_map(|e| def.nodes.iter().find(|n| n.id == e.to))
        .map(|node| crate::llm::Tool {
            name: node.id.clone(),
            description: node
                .config
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("a step of this workflow")
                .to_string(),
            input_schema: node
                .config
                .get("input_schema")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object" })),
        })
        .collect()
}

/// One turn, as the log records it.
///
/// The arguments are hashed rather than written: they can be large, they can
/// contain a customer's data, and the step's payload already holds the whole
/// conversation. The hash is what ties this decision to that payload without
/// duplicating it.
pub fn decision_event(
    iteration: i64,
    tool: Option<&str>,
    arguments: &Value,
    text: &str,
    spent: i64,
) -> Value {
    json!({
        "iteration": iteration,
        "tool": tool,
        "args_hash": canon::hash(arguments).unwrap_or_default(),
        // What the model said on its way to deciding. Truncated: a rationale is
        // for a person reading a timeline, and the whole of it is in the step.
        "rationale": text.chars().take(500).collect::<String>(),
        "tokens_spent": spent,
    })
}

/* ------------------------------------------------------------------- loop

Bounds stop a loop. This is about the loop being worth running.

Three things go wrong in an agent loop long before it hits a budget. The
context grows until the provider refuses the call — and it grows fastest in
exactly the runs that are working, because a tool that answers usefully
answers at length. The model stops asking for tools, which the loop reads as
"done" when it often means "stuck". And nobody can see what any of it cost
until the run is over, by which time the decision to stop it has passed.

So: the context is compacted before it overflows, "done" can be a claim the
output has to satisfy rather than a silence, and every turn reports what it
spent while it is still running. */

/// How the conversation is kept small enough to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compaction {
    /// Drop the oldest turns. Free, lossy, and honest about being lossy.
    Window,
    /// Fold the oldest turns into a summary, written by the model itself.
    ///
    /// Not the default: it costs a call, and a summary is a lossy compression
    /// somebody is paying for. A run that can afford to forget its early turns
    /// outright should forget them outright.
    Summarise,
}

/// How the loop is run, as opposed to when it is stopped.
#[derive(Debug, Clone)]
pub struct Policy {
    pub compaction: Compaction,
    /// Compact once a turn's *input* passes this.
    ///
    /// Measured rather than estimated. Counting the characters in a history
    /// and dividing by four is a guess that is wrong differently for every
    /// language; the provider reports exactly how many input tokens the last
    /// call used, and that number is the size of the context that produced it.
    pub max_input_tokens: i64,
    /// Turns kept verbatim when compacting.
    pub keep_turns: usize,
    /// Ask the model to take stock every N iterations. Zero means never.
    pub reflect_every: i64,
    /// What a finished task looks like.
    ///
    /// Without this, the loop ends when the model stops asking for tools —
    /// which is a fact about the model, not about the task. With it, an answer
    /// that does not satisfy the schema is sent back rather than accepted, and
    /// a tool result that *does* satisfy it ends the run early.
    pub done_when: Option<Value>,
    /// What a million tokens costs, if this workflow wants its own arithmetic.
    ///
    /// There is no price catalogue in this build — a price without an
    /// effective date is a number that quietly becomes wrong — so a cost only
    /// appears in the telemetry when a definition supplies the rate itself.
    pub price_per_mtok: Option<(f64, f64)>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            /* On by default, and generous. Every model in use handles a
            hundred thousand tokens of input, and a loop that has grown past
            that is one where the early turns have stopped earning their
            place. A default of "never" would mean the protection only helps
            people who already knew they needed it. */
            compaction: Compaction::Window,
            max_input_tokens: 100_000,
            keep_turns: 6,
            reflect_every: 0,
            done_when: None,
            price_per_mtok: None,
        }
    }
}

impl Policy {
    pub fn of(node: &trazium_core::def::Node) -> Result<Self, String> {
        let mut policy = Self::default();
        let Some(block) = node.config.get("loop") else {
            return Ok(policy);
        };
        let block = block
            .as_object()
            .ok_or("`loop` is a block of settings, not a value")?;

        if let Some(context) = block.get("context").and_then(Value::as_object) {
            if let Some(strategy) = context.get("strategy").and_then(Value::as_str) {
                policy.compaction = match strategy {
                    "window" => Compaction::Window,
                    "summarise" | "summarize" => Compaction::Summarise,
                    other => {
                        return Err(format!(
                            "`loop.context.strategy` is `window` or `summarise`, not `{other}`"
                        ));
                    }
                };
            }
            if let Some(max) = context.get("max_input_tokens").and_then(Value::as_i64) {
                if max < 1000 {
                    /* A ceiling below the system prompt would compact every
                    turn and never fit, which reads as a hang. */
                    return Err(format!(
                        "`loop.context.max_input_tokens` is {max}; anything under 1000 \
                         would compact on every turn and still not fit"
                    ));
                }
                policy.max_input_tokens = max;
            }
            if let Some(keep) = context.get("keep_turns").and_then(Value::as_u64) {
                policy.keep_turns = keep.max(1) as usize;
            }
        }

        policy.reflect_every = block
            .get("reflect_every")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0);

        if let Some(done) = block.get("done_when").and_then(Value::as_object)
            && let Some(schema) = done.get("schema")
        {
            jsonschema::validator_for(schema)
                .map_err(|e| format!("`loop.done_when.schema` is not a valid JSON Schema: {e}"))?;
            policy.done_when = Some(schema.clone());
        }

        if let Some(price) = block.get("price_per_mtok").and_then(Value::as_object) {
            policy.price_per_mtok = Some((
                price.get("input").and_then(Value::as_f64).unwrap_or(0.0),
                price.get("output").and_then(Value::as_f64).unwrap_or(0.0),
            ));
        }

        Ok(policy)
    }

    /// Whether the last turn's input was big enough to act on.
    pub fn should_compact(&self, last_input_tokens: i64) -> bool {
        last_input_tokens >= self.max_input_tokens
    }

    /// Whether this iteration is a reflection point.
    pub fn should_reflect(&self, iteration: i64) -> bool {
        self.reflect_every > 0 && iteration > 0 && iteration % self.reflect_every == 0
    }

    /// Whether a value is the finished task.
    ///
    /// Text is tried as JSON first, because a model asked for a structured
    /// answer usually gives one wrapped in a sentence.
    pub fn satisfied_by(&self, candidate: &Value) -> Option<Value> {
        let schema = self.done_when.as_ref()?;
        let validator = jsonschema::validator_for(schema).ok()?;

        let parsed = match candidate {
            Value::String(text) => text
                .find('{')
                .zip(text.rfind('}'))
                .and_then(|(a, b)| serde_json::from_str::<Value>(&text[a..=b]).ok())?,
            other => other.clone(),
        };
        validator.is_valid(&parsed).then_some(parsed)
    }

    /// What one turn cost, when this workflow supplied the rate.
    pub fn cost(&self, input: i64, output: i64) -> Option<f64> {
        let (in_rate, out_rate) = self.price_per_mtok?;
        Some((input as f64 * in_rate + output as f64 * out_rate) / 1_000_000.0)
    }
}

/// The history, made smaller.
///
/// The oldest turns go and the newest `keep_turns` stay. What is dropped is
/// folded into the *first* message rather than added as a new one: the first
/// message is the question, every provider requires it to be there, and
/// appending a second user message where an assistant reply belongs is how a
/// compaction turns into a 400.
///
/// Returns the new history and how many messages were dropped. `None` when
/// there was nothing worth dropping — compacting a short conversation costs a
/// call and saves nothing.
pub fn compact(
    history: &[Value],
    keep_turns: usize,
    summary: Option<&str>,
) -> Option<(Vec<Value>, usize)> {
    /* One turn is the model's message and the tool's answer, so keeping N
    turns is keeping 2N messages after the opening question. */
    let keep = keep_turns * 2;
    if history.len() <= keep + 1 {
        return None;
    }

    let mut kept: Vec<Value> = Vec::with_capacity(keep + 1);
    let mut first = history[0].clone();

    let dropped = history.len() - keep - 1;
    let note = match summary {
        Some(text) => format!("\n\nEarlier in this task, since compacted:\n{text}"),
        /* The window strategy says what it lost rather than pretending the
        conversation was always this short. A model that is told it has
        forgotten something behaves differently from one that believes it
        remembers everything. */
        None => format!(
            "\n\n[{dropped} earlier messages were dropped to keep this within context. \
             If you need what was in them, ask again rather than assuming.]"
        ),
    };

    match first.get_mut("content") {
        Some(Value::String(text)) => text.push_str(&note),
        /* The block form, which is what a provider that takes content as a
        list wants. The note goes in its own text block. */
        Some(Value::Array(blocks)) => blocks.push(json!({ "type": "text", "text": note })),
        _ => {
            first = json!({ "role": "user", "content": note });
        }
    }

    kept.push(first);
    kept.extend(history[history.len() - keep..].iter().cloned());
    Some((kept, dropped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use trazium_core::def::Definition;

    const AGENT: &str = r#"
version: 1
name: screening
nodes:
  - id: start
    type: trigger.manual
  - id: agent
    type: model.agent
    config:
      max_iterations: 3
      budget_tokens: 500
  - id: lookup
    type: logic.merge
    config:
      description: Look a candidate up
      input_schema: { type: object, properties: { name: { type: string } } }
  - id: score
    type: validate.assert
    config: { path: ok, equals: true }
  - id: elsewhere
    type: logic.merge
edges:
  - { from: start, to: agent }
  - { from: agent, to: lookup }
  - { from: agent, to: score }
  - { from: score, to: elsewhere }
"#;

    #[test]
    fn an_agents_tools_are_the_nodes_it_points_at() {
        let def = Definition::parse(AGENT).expect("valid");
        let tools = tools_of(&def, "agent");

        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["lookup", "score"],
            "what an agent may do is drawn on the canvas, not configured elsewhere"
        );
        assert!(
            !names.contains(&"elsewhere"),
            "a node further down the graph is not the agent's to call"
        );

        assert_eq!(tools[0].description, "Look a candidate up");
        assert_eq!(tools[0].input_schema["type"], "object");

        // A node nobody described still has a schema, so a model can call it.
        assert_eq!(tools[1].description, "a step of this workflow");
        assert_eq!(tools[1].input_schema, json!({ "type": "object" }));
    }

    #[test]
    fn a_loop_is_bounded_by_both_a_count_and_a_bill() {
        let def = Definition::parse(AGENT).expect("valid");
        let node = def.nodes.iter().find(|n| n.id == "agent").expect("node");
        let bounds = Bounds::of(node);
        assert_eq!(bounds.max_iterations, 3);
        assert_eq!(bounds.max_tokens, 500);

        assert!(bounds.exceeded(0, 0).is_none());
        assert!(bounds.exceeded(2, 499).is_none(), "still inside both");

        let by_count = bounds.exceeded(3, 10).expect("stopped");
        assert!(by_count.contains("3 iterations"), "{by_count}");

        let by_budget = bounds.exceeded(1, 500).expect("stopped");
        assert!(by_budget.contains("500 tokens"), "{by_budget}");

        /* A loop that only counted could spend a fortune in ten turns on a long
        context; one that only budgeted could spin cheaply forever. */
        let unbounded_budget = Bounds {
            max_iterations: 2,
            max_tokens: 0,
        };
        assert!(unbounded_budget.exceeded(1, 10_000_000).is_none());
        assert!(unbounded_budget.exceeded(2, 0).is_some());
    }

    #[test]
    fn a_node_that_says_nothing_gets_the_conservative_defaults() {
        let def = Definition::parse(
            "version: 1\nname: n\nnodes:\n  - id: t\n    type: trigger.manual\n  - id: a\n    type: model.agent\nedges:\n  - { from: t, to: a }\n",
        )
        .expect("valid");
        let node = def.nodes.iter().find(|n| n.id == "a").expect("the agent");
        let bounds = Bounds::of(node);
        assert_eq!(bounds.max_iterations, 10);
        assert_eq!(bounds.max_tokens, 100_000);
    }

    #[test]
    fn a_decision_names_the_tool_and_hashes_its_arguments() {
        let args = json!({ "name": "Ada" });
        let event = decision_event(2, Some("lookup"), &args, "I should look her up first.", 340);

        assert_eq!(event["iteration"], 2);
        assert_eq!(event["tool"], "lookup");
        assert_eq!(event["tokens_spent"], 340);
        assert_eq!(
            event["args_hash"].as_str().map(str::len),
            Some(64),
            "hashed, because arguments carry a customer's data and the step \
             already holds the whole conversation"
        );
        assert_eq!(event["rationale"], "I should look her up first.");

        // The turn where it answers instead of reaching for anything.
        let answered = decision_event(3, None, &json!(null), "She scores 91.", 700);
        assert!(answered["tool"].is_null());
    }

    fn agent_node(config: &str) -> trazium_core::def::Node {
        let yaml = format!(
            "version: 1\nname: n\nnodes:\n  - id: t\n    type: trigger.manual\n  - id: a\n    \
             type: model.agent\n    config:\n{config}\nedges:\n  - {{ from: t, to: a }}\n"
        );
        Definition::parse(&yaml)
            .expect("the fixture parses")
            .nodes
            .into_iter()
            .find(|n| n.id == "a")
            .expect("the agent")
    }

    #[test]
    fn a_loop_protects_its_context_without_being_asked() {
        /* The default matters more than the setting. A protection that only
        helps people who already knew they needed it is not a protection. */
        let policy = Policy::of(&agent_node("      prompt: hi\n")).expect("no block is fine");
        assert_eq!(policy.compaction, Compaction::Window);
        assert!(policy.should_compact(120_000), "a large context compacts");
        assert!(!policy.should_compact(4_000), "a small one is left alone");

        /* Window is the default rather than summarise, because a summary
        costs a call and is itself lossy. */
        let asked = Policy::of(&agent_node(
            "      loop:\n        context:\n          strategy: summarise\n          \
             max_input_tokens: 20000\n          keep_turns: 2\n",
        ))
        .expect("parses");
        assert_eq!(asked.compaction, Compaction::Summarise);
        assert!(asked.should_compact(20_000));
        assert_eq!(asked.keep_turns, 2);
    }

    #[test]
    fn a_ceiling_nothing_could_fit_under_is_refused() {
        let refused = Policy::of(&agent_node(
            "      loop:\n        context:\n          max_input_tokens: 10\n",
        ))
        .expect_err("ten tokens is not a context");
        assert!(refused.contains("every turn"), "{refused}");

        let unknown = Policy::of(&agent_node(
            "      loop:\n        context:\n          strategy: forget\n",
        ))
        .expect_err("an unknown strategy is not a default");
        assert!(unknown.contains("window"), "{unknown}");

        let bad_schema = Policy::of(&agent_node(
            "      loop:\n        done_when:\n          schema:\n            type: \"not-a-type\"\n",
        ))
        .expect_err("a schema that is not a schema");
        assert!(bad_schema.contains("JSON Schema"), "{bad_schema}");
    }

    #[test]
    fn compaction_keeps_the_question_and_says_what_it_lost() {
        /* The first message is the question. Every provider requires it, and
        appending a second user message where an assistant reply belongs is
        how a compaction turns into a 400. */
        let mut history = vec![json!({ "role": "user", "content": "the task" })];
        for i in 0..10 {
            history.push(json!({ "role": "assistant", "content": format!("turn {i}") }));
            history.push(json!({ "role": "user", "content": format!("result {i}") }));
        }

        let (smaller, dropped) = compact(&history, 3, None).expect("there is plenty to drop");
        assert_eq!(smaller.len(), 7, "the question plus three turns");
        assert_eq!(dropped, 14);
        assert_eq!(smaller[0]["role"], "user", "the question is still first");
        assert_eq!(
            smaller[1]["role"], "assistant",
            "and the turns still alternate"
        );

        let question = smaller[0]["content"].as_str().expect("text");
        assert!(question.starts_with("the task"), "{question}");
        /* A model told it has forgotten something behaves differently from
        one that believes it remembers everything. */
        assert!(question.contains("were dropped"), "{question}");
        assert_eq!(smaller.last(), history.last(), "the newest turn survives");

        let (summarised, _) = compact(&history, 3, Some("we checked the rubric")).expect("drops");
        assert!(
            summarised[0]["content"]
                .as_str()
                .unwrap_or_default()
                .contains("we checked the rubric"),
            "the summary is folded into the question, not added after it"
        );

        // Nothing to gain from compacting a short conversation.
        assert!(compact(&history[..5], 3, None).is_none());
    }

    #[test]
    fn done_is_a_claim_the_output_has_to_satisfy() {
        let policy = Policy::of(&agent_node(
            "      loop:\n        done_when:\n          schema:\n            type: object\n            \
             required: [decision]\n            properties:\n              decision:\n                \
             type: string\n",
        ))
        .expect("parses");

        /* A model asked for a structured answer usually gives one wrapped in
        a sentence, so the text is tried as JSON before being rejected. */
        let wrapped =
            Value::String("Here you go: {\"decision\": \"advance\"} — hope that helps".into());
        assert_eq!(
            policy.satisfied_by(&wrapped),
            Some(json!({ "decision": "advance" }))
        );

        // A tool result can finish the task without another turn.
        assert!(
            policy
                .satisfied_by(&json!({ "decision": "reject" }))
                .is_some()
        );

        /* And the case the feature exists for: the model stopped talking, but
        the task is not done. Silence is a fact about the model. */
        assert!(
            policy
                .satisfied_by(&Value::String("I think we are done!".into()))
                .is_none()
        );
        assert!(policy.satisfied_by(&json!({ "notes": "nearly" })).is_none());

        // With no schema, nothing is a claim and the loop ends as it always did.
        let plain = Policy::of(&agent_node("      prompt: hi\n")).expect("parses");
        assert!(
            plain
                .satisfied_by(&json!({ "decision": "advance" }))
                .is_none()
        );
    }

    #[test]
    fn reflection_and_cost_are_off_until_asked_for() {
        let plain = Policy::of(&agent_node("      prompt: hi\n")).expect("parses");
        assert!(!plain.should_reflect(5));
        /* No price catalogue in this build: a price without an effective date
        is a number that quietly becomes wrong, so a cost only appears when a
        definition supplies the rate. */
        assert_eq!(plain.cost(1_000_000, 1_000_000), None);

        let asked = Policy::of(&agent_node(
            "      loop:\n        reflect_every: 3\n        price_per_mtok:\n          input: 3.0\n          \
             output: 15.0\n",
        ))
        .expect("parses");
        assert!(!asked.should_reflect(0), "not before it has done anything");
        assert!(asked.should_reflect(3));
        assert!(!asked.should_reflect(4));
        assert!(asked.should_reflect(6));

        let cost = asked.cost(1_000_000, 100_000).expect("a rate was given");
        assert!((cost - 4.5).abs() < 1e-9, "{cost}");
    }
}
