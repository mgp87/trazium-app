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
}
