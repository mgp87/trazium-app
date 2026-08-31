//! What a definition IS.
//!
//! YAML is what a customer writes, reviews and commits; this is what it parses
//! into, and the canonical JSON of *this* shape is what gets hashed. That
//! matters more than it looks: the editor holds a different object internally
//! (a canvas node with `kind`, `x`, `y`), and if the two disagreed about what
//! they were hashing, a definition pushed from the UI and the same definition
//! pushed by `curl` would land as two versions. So the file on disk is the
//! authority, and the browser converts to this shape before it hashes.
//!
//! Two YAML files that differ only in formatting produce the same hash — and
//! that includes the order nodes are written in. Canonical JSON is otherwise
//! order-sensitive for arrays, so [`Definition::canonical`] sorts nodes and
//! edges first. Reordering a list in a text file is formatting; nobody moved a
//! step by moving its paragraph.
//!
//! Per the v6.2 decision, these structs ARE the schema: `schemars` derives the
//! published JSON Schema from them, so a customer's editor validates against
//! exactly what the server will accept, and there is no second toolchain to
//! keep in step.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::canon::{self, CanonError};

/// Every node type the product understands. One list, in one language: the
/// published JSON Schema turns this into an enum, which is what gives a
/// customer autocompletion in their editor for free.
pub const KINDS: &[&str] = &[
    "approval",
    "code.custom",
    "connection.email",
    "connection.http",
    "connection.graphrag",
    "connection.rag",
    "connection.s3",
    "connection.sftp",
    "connection.sheets",
    "connection.slack",
    "connection.sql",
    "integration.bitbucket",
    "integration.braze",
    "integration.brevo",
    "integration.github",
    "integration.gitlab",
    "integration.gmail",
    "integration.hubspot",
    "integration.jira",
    "integration.klaviyo",
    "integration.linear",
    "integration.mailchimp",
    "integration.notion",
    "integration.outlook",
    "integration.resend",
    "integration.salesforce",
    "integration.stripe",
    "integration.teams",
    "integration.telegram",
    "integration.trello",
    "integration.typeform",
    "integration.whatsapp",
    "integration.zendesk",
    "logic.branch",
    "logic.filter",
    "logic.loop",
    "logic.merge",
    "logic.wait",
    "model.agent",
    "model.embed",
    "model.llm",
    "oversight.constraint",
    "oversight.hic",
    "oversight.hotl",
    "oversight.killswitch",
    "oversight.transparency",
    "trigger.cron",
    "trigger.form",
    "trigger.inbox",
    "trigger.manual",
    "trigger.webhook",
    "validate.assert",
    "validate.guard",
    "validate.pii",
    "validate.regex",
    "validate.schema",
];

/// The only version this build understands. A definition that says otherwise
/// is refused rather than guessed at.
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// Definition format version. `1` today.
    pub version: u32,
    /// What this workflow is called.
    pub name: String,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node {
    /// Unique within the definition. Edges refer to it, and so does every
    /// event the node emits — renaming one is a new definition.
    pub id: String,
    /// One of [`KINDS`].
    #[serde(rename = "type")]
    pub kind: String,
    /// Where the node sits on the canvas, when anybody has said. Absent is a
    /// real answer — see [`Position`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    /// Node-specific settings. Not schema-checked here — each node kind owns
    /// the meaning of its own config.
    #[serde(default)]
    pub config: BTreeMap<String, Value>,
}

/// Where the node sits on the canvas. Part of the definition, so moving a node
/// is a new version — a diagram that drifts from the diagram an auditor was
/// shown is not evidence of anything.
///
/// Optional, and absent is not `(0, 0)`. Somebody writing YAML by hand is
/// describing a workflow, not a drawing, and asking them for pixel
/// coordinates before their file will run is asking them to do the canvas's
/// job. A file with no positions is laid out when it is drawn and stored
/// exactly as it was written — inferring coordinates and *keeping* them would
/// mean the definition on the server differs from the file in the repository,
/// which is the one thing this product cannot afford to be true.
///
/// Which also makes "unplaced" a fact rather than a guess. While this was
/// `Position::default()`, a node somebody deliberately dragged to the origin
/// was indistinguishable from one nobody had placed at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Position {
    #[serde(default)]
    pub x: i64,
    #[serde(default)]
    pub y: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// Source node id.
    pub from: String,
    /// Target node id.
    pub to: String,
    /// Branch label: which output of `from` this edge leaves by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DefError {
    /// Carries the line, when the parser knew one — the difference between a
    /// customer fixing their file in a second and opening a support ticket.
    #[error("{message}{}", .line.map(|l| format!(" (line {l})")).unwrap_or_default())]
    Unreadable {
        message: String,
        line: Option<usize>,
    },

    #[error("unsupported definition version {0} — this server understands {VERSION}")]
    Version(u32),

    #[error("{0}")]
    Invalid(String),

    #[error("definition cannot be canonicalised: {0}")]
    Canon(#[from] CanonError),
}

impl Definition {
    /// Parse the YAML a customer wrote. JSON is valid YAML, so the same path
    /// takes both and there is no second parser to disagree with this one.
    pub fn parse(source: &str) -> Result<Self, DefError> {
        let def: Self = serde_norway::from_str(source).map_err(|e| DefError::Unreadable {
            message: e.to_string(),
            line: e.location().map(|l| l.line()),
        })?;
        def.validate()?;
        Ok(def)
    }

    /// The canonical JSON this definition hashes over: nodes and edges in a
    /// fixed order, so the order they were written in is formatting.
    pub fn canonical(&self) -> Result<String, DefError> {
        let mut sorted = self.clone();
        sorted.nodes.sort_by(|a, b| a.id.cmp(&b.id));
        sorted
            .edges
            .sort_by_key(|e| (e.from.clone(), e.to.clone(), e.when.clone()));

        let value = serde_json::to_value(&sorted).expect("a Definition always serialises");
        Ok(canon::canonicalise(&value)?)
    }

    /// The definition's own identity.
    pub fn hash(&self) -> Result<String, DefError> {
        Ok(canon::hash_bytes(self.canonical()?.as_bytes()))
    }

    /// The same checks the editor runs before it lets someone push, so that a
    /// definition accepted by one door is accepted by the other.
    ///
    /// Secret references are deliberately not checked here: which secrets exist
    /// is a property of the organisation, not of the definition, and a
    /// definition is valid in an account that has not configured them yet.
    /// F-034 owns that check, at deploy time, where it can be answered.
    pub fn validate(&self) -> Result<(), DefError> {
        if self.version != VERSION {
            return Err(DefError::Version(self.version));
        }
        if self.name.trim().is_empty() {
            return Err(DefError::Invalid("a definition needs a name".into()));
        }
        if self.nodes.is_empty() {
            return Err(DefError::Invalid(
                "a definition needs at least one node".into(),
            ));
        }

        let mut seen = std::collections::BTreeSet::new();
        for node in &self.nodes {
            if node.id.trim().is_empty() {
                return Err(DefError::Invalid("every node needs an id".into()));
            }
            if !seen.insert(&node.id) {
                return Err(DefError::Invalid(format!(
                    "two nodes share the id `{}`",
                    node.id
                )));
            }
            if !KINDS.contains(&node.kind.as_str()) {
                return Err(DefError::Invalid(format!(
                    "node `{}` has an unknown type `{}`",
                    node.id, node.kind
                )));
            }
        }

        for edge in &self.edges {
            for (end, id) in [("from", &edge.from), ("to", &edge.to)] {
                if !seen.contains(id) {
                    return Err(DefError::Invalid(format!(
                        "an edge points {end} `{id}`, which is not a node in this definition"
                    )));
                }
            }
        }

        let triggers: Vec<&Node> = self
            .nodes
            .iter()
            .filter(|n| n.kind.starts_with("trigger."))
            .collect();
        match triggers.len() {
            0 => return Err(DefError::Invalid("a definition needs a trigger".into())),
            1 => {}
            n => {
                return Err(DefError::Invalid(format!(
                    "a definition has one trigger, this one has {n}"
                )));
            }
        }

        /* Reachability from the trigger. An unreachable node is dead weight in
        an artifact that is meant to be evidence of what ran. */
        let mut reachable = std::collections::BTreeSet::from([triggers[0].id.clone()]);
        let mut grew = true;
        while grew {
            grew = false;
            for edge in &self.edges {
                if reachable.contains(&edge.from) && reachable.insert(edge.to.clone()) {
                    grew = true;
                }
            }
        }
        if let Some(orphan) = self.nodes.iter().find(|n| !reachable.contains(&n.id)) {
            return Err(DefError::Invalid(format!(
                "node `{}` cannot be reached from the trigger",
                orphan.id
            )));
        }

        Ok(())
    }
}

/// The published JSON Schema, generated from the structs above. Checked into
/// the repo and served from trazium.dev, which is what makes a customer's YAML
/// language server validate against the same rules the server enforces.
pub fn json_schema() -> serde_json::Value {
    let mut schema = schemars::schema_for!(Definition);
    let object = schema.as_object_mut().expect("a schema is an object");
    object.insert(
        "$id".into(),
        Value::String("https://trazium.dev/schema/workflow-v1.json".into()),
    );
    object.insert(
        "title".into(),
        Value::String("Trazium workflow definition (v1)".into()),
    );

    /* The kind list lives in Rust; teaching the schema about it here keeps one
    source of truth and still gives editors an enum to complete from. */
    if let Some(node) = object
        .get_mut("$defs")
        .and_then(|d| d.get_mut("Node"))
        .and_then(|n| n.get_mut("properties"))
        .and_then(|p| p.get_mut("type"))
        .and_then(|t| t.as_object_mut())
    {
        node.insert(
            "enum".into(),
            Value::Array(KINDS.iter().map(|k| Value::String((*k).into())).collect()),
        );
    }

    schema.to_value()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = r#"
version: 1
name: demo
nodes:
  - id: inbound
    type: trigger.webhook
    position: { x: 0, y: 0 }
    config:
      path: /hooks/demo
  - id: notify
    type: connection.slack
    position: { x: 240, y: 0 }
edges:
  - { from: inbound, to: notify }
"#;

    #[test]
    fn formatting_is_not_content() {
        let base = Definition::parse(DEMO).expect("valid").hash().unwrap();

        // Reordered keys, reordered nodes, quoted scalars, block instead of
        // flow, a trailing comment — the same definition, said differently.
        let restyled = r#"
name: "demo"
version: 1
edges:
  - from: inbound
    to: notify
nodes:
  - type: connection.slack
    id: notify
    position:
      y: 0
      x: 240
  - config: { path: "/hooks/demo" }
    id: inbound
    type: trigger.webhook
    position: { x: 0, y: 0 }   # where it sits
"#;
        assert_eq!(
            Definition::parse(restyled).expect("valid").hash().unwrap(),
            base,
            "two spellings of one definition are one version"
        );

        // JSON is YAML, and goes down the same path to the same hash.
        let as_json = serde_json::to_string(&Definition::parse(DEMO).unwrap()).unwrap();
        assert_eq!(Definition::parse(&as_json).unwrap().hash().unwrap(), base);
    }

    #[test]
    fn a_real_change_moves_the_hash() {
        let base = Definition::parse(DEMO).unwrap().hash().unwrap();

        let mut moved = Definition::parse(DEMO).unwrap();
        moved.nodes[1].position = Some(Position {
            x: moved.nodes[1].position.unwrap_or_default().x + 1,
            ..moved.nodes[1].position.unwrap_or_default()
        });
        assert_ne!(moved.hash().unwrap(), base, "position is part of it");

        /* And absent is not (0, 0). A file that says nothing about where a
        node goes is a different file from one that pins it to the origin, so
        it is a different version — otherwise a hand-written definition would
        silently become the drawing somebody else's canvas made of it. */
        let mut unplaced = Definition::parse(DEMO).unwrap();
        unplaced.nodes[1].position = None;
        assert_ne!(
            unplaced.hash().unwrap(),
            base,
            "dropping a position is a change"
        );
        let mut origin = Definition::parse(DEMO).unwrap();
        origin.nodes[1].position = Some(Position::default());
        assert_ne!(
            unplaced.hash().unwrap(),
            origin.hash().unwrap(),
            "and unplaced is not the origin"
        );

        let mut renamed = Definition::parse(DEMO).unwrap();
        renamed.name = "demo 2".into();
        assert_ne!(renamed.hash().unwrap(), base);

        let mut reconfigured = Definition::parse(DEMO).unwrap();
        reconfigured.nodes[0]
            .config
            .insert("path".into(), Value::String("/hooks/other".into()));
        assert_ne!(reconfigured.hash().unwrap(), base);
    }

    #[test]
    fn unreadable_yaml_names_its_line() {
        let err = Definition::parse("version: 1\nname: x\nnodes: [oops\n").unwrap_err();
        match err {
            DefError::Unreadable { line, .. } => assert!(line.is_some(), "the line is reported"),
            other => panic!("expected a parse error, got {other}"),
        }

        // A key nobody defined is a typo, and a typo that silently does nothing
        // is worse than a rejection.
        let err = Definition::parse(&DEMO.replace("name: demo", "nmae: demo")).unwrap_err();
        assert!(matches!(err, DefError::Unreadable { .. }), "{err}");
    }

    #[test]
    fn the_graph_has_to_make_sense() {
        let cases = [
            (
                DEMO.replace("trigger.webhook", "connection.http"),
                "needs a trigger",
            ),
            (
                DEMO.replace("type: connection.slack", "type: trigger.cron"),
                "one trigger",
            ),
            (DEMO.replace("to: notify", "to: nowhere"), "not a node"),
            (
                DEMO.replace("type: trigger.webhook", "type: trigger.invented"),
                "unknown type",
            ),
            (
                DEMO.replace("version: 1", "version: 2"),
                "unsupported definition version",
            ),
        ];
        for (source, expected) in cases {
            let err = Definition::parse(&source).unwrap_err().to_string();
            assert!(
                err.contains(expected),
                "expected an error about `{expected}`, got: {err}"
            );
        }

        // A node with no path from the trigger.
        let orphaned = DEMO.replace("edges:\n  - { from: inbound, to: notify }\n", "");
        let err = Definition::parse(&orphaned).unwrap_err().to_string();
        assert!(err.contains("cannot be reached"), "{err}");
    }

    #[test]
    fn the_schema_knows_the_node_kinds() {
        let schema = json_schema();
        let kinds = schema["$defs"]["Node"]["properties"]["type"]["enum"]
            .as_array()
            .expect("the type property carries an enum");
        assert_eq!(kinds.len(), KINDS.len());
        assert!(kinds.iter().any(|k| k == "trigger.webhook"));
    }
}
