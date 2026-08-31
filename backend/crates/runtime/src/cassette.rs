//! Replaying a recorded run without touching the world.
//!
//! A cassette is what a workflow's nodes produced, captured once. In cassette
//! mode the engine consults it instead of executing: a node that would call a
//! model or an endpoint returns the recording's answer, and no external service
//! is touched at all. That is the whole point — a workflow you can test in CI,
//! for free, with nothing that has to be up.
//!
//! # What the match is over
//!
//! By node, and by **request** — the node's configuration together with its
//! input. Not by input alone, because the thing a prompt change changes is the
//! configuration, not the data flowing in. Keying on both is what lets a
//! cassette catch "somebody edited the system prompt": the request no longer
//! matches, and the run says so rather than serving the stale answer as if
//! nothing moved.
//!
//! # What "no external calls" rests on
//!
//! Only the nodes that touch the world are consulted — the pure ones (a branch,
//! a merge) execute normally, because they are deterministic and free. For an
//! impure node under the `fail` policy, the answer is always a recorded output
//! or a refusal; it is never a live call. So a cassette run with `fail` makes
//! zero external calls, which is a property a network test can hold this to.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use trazium_core::{canon, def::Node};

/// What to do when the recording does not have this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Stop the run and name the drift. The default: a test wants to be told
    /// its fixture no longer matches, not to quietly reach for the network.
    Fail,
    /// Fall through to real execution. For recording new behaviour, or seeing
    /// what a changed prompt actually does — and the one mode that can make a
    /// live call, which is why it is never the default.
    Live,
}

impl Policy {
    pub fn parse(s: &str) -> Self {
        match s {
            "live" => Self::Live,
            _ => Self::Fail,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fail => "fail",
            Self::Live => "live",
        }
    }
}

/// What the cassette had to say about a node.
pub enum Reply {
    /// The recording produced this, for this exact request.
    Hit(Value),
    /// The node is in the recording, but with a different request — a prompt or
    /// an input has changed since it was cut.
    Drift,
    /// The node is not in the recording at all.
    Miss,
}

pub struct Cassette {
    /// `(node, request-hash)` → the output the recording produced.
    entries: HashMap<(String, String), Value>,
    /// Which nodes the recording covers, so a changed request (drift) is told
    /// apart from a node that was never recorded (miss).
    nodes: HashSet<String>,
    pub policy: Policy,
}

impl Cassette {
    /// Parse a stored cassette body. `None` if it is not a cassette shape at
    /// all — a run that cannot load its cassette must fail loudly, not run as
    /// if it had none and start calling out.
    pub fn parse(body: &Value, policy: Policy) -> Option<Self> {
        let list = body.get("entries")?.as_array()?;
        let mut entries = HashMap::new();
        let mut nodes = HashSet::new();
        for entry in list {
            let node = entry.get("node")?.as_str()?.to_string();
            let req = entry.get("req")?.as_str()?.to_string();
            let output = entry.get("output").cloned().unwrap_or(Value::Null);
            nodes.insert(node.clone());
            entries.insert((node, req), output);
        }
        Some(Cassette {
            entries,
            nodes,
            policy,
        })
    }

    /// The request hash for a node: its configuration and its input together.
    ///
    /// The one function both recording and replay call, so the two cannot
    /// hash different things and never match. Config first, so a diff of two
    /// cassettes reads in the order a person thinks.
    pub fn request(node: &Node, input: &Value) -> String {
        let shape = json!({ "config": node.config, "input": input });
        canon::hash(&shape).unwrap_or_default()
    }

    /// What the recording says about running this node with this input.
    pub fn consult(&self, node: &Node, input: &Value) -> Reply {
        let req = Self::request(node, input);
        if let Some(output) = self.entries.get(&(node.id.clone(), req)) {
            Reply::Hit(output.clone())
        } else if self.nodes.contains(&node.id) {
            Reply::Drift
        } else {
            Reply::Miss
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A node built directly — a cassette hashes a node's config and id, and a
    /// whole valid definition would be scaffolding around those two fields.
    fn node(prompt: &str) -> Node {
        Node {
            id: "score".into(),
            kind: "model.llm".into(),
            position: None,
            config: [("prompt".to_string(), json!(prompt))]
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn a_changed_prompt_is_a_changed_request() {
        // The DoD, at the unit level: the prompt lives in config, so editing it
        // moves the request hash even when the input is identical.
        let input = json!({ "candidate": "Ada" });
        let a = Cassette::request(&node("Score {{ candidate }}"), &input);
        let b = Cassette::request(&node("Rank {{ candidate }}"), &input);
        assert_ne!(a, b, "a prompt change changes the request");

        // And the same prompt with the same input is the same request.
        let again = Cassette::request(&node("Score {{ candidate }}"), &input);
        assert_eq!(a, again);
    }

    #[test]
    fn hit_drift_and_miss_are_three_different_answers() {
        let scorer = node("Score {{ candidate }}");
        let input = json!({ "candidate": "Ada" });
        let req = Cassette::request(&scorer, &input);

        let body = json!({
            "entries": [{ "node": "score", "req": req, "output": { "verdict": "advance" } }],
        });
        let cassette = Cassette::parse(&body, Policy::Fail).expect("parses");

        // The recorded request: a hit with the recorded output.
        match cassette.consult(&scorer, &input) {
            Reply::Hit(out) => assert_eq!(out, json!({ "verdict": "advance" })),
            _ => panic!("the recorded request should hit"),
        }

        // The same node, a changed prompt: drift, not a miss — the node was
        // recorded, the request was not.
        let edited = node("Rank {{ candidate }}");
        assert!(matches!(cassette.consult(&edited, &input), Reply::Drift));

        // A node the recording never saw: a miss.
        let other = {
            let mut n = scorer.clone();
            n.id = "notify".into();
            n
        };
        assert!(matches!(cassette.consult(&other, &input), Reply::Miss));
    }

    #[test]
    fn a_body_that_is_not_a_cassette_is_none() {
        // A run that cannot load its cassette must fail loudly rather than run
        // as if it had none — so parse refuses a shape it does not recognise.
        assert!(Cassette::parse(&json!({ "nope": 1 }), Policy::Fail).is_none());
        assert!(Cassette::parse(&json!("string"), Policy::Fail).is_none());
    }
}
