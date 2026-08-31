//! Bring your own retrieval: RAG and GraphRAG against what you already run.
//!
//! Trazium does not host a vector database. One that insisted would be asking
//! every customer to move their corpus into a second place with a second set
//! of access rules, which is the opposite of what a governance plane is for.
//! So these nodes point outwards — at a managed service, or at something on
//! the customer's own network.
//!
//! # Why a node and not a `connection.http`
//!
//! The shape of the answer. Every retrieval service returns the same idea —
//! matches, each with text and a score — under a different name for it, and
//! several return it *sideways*, as parallel arrays rather than a list of
//! objects. A workflow built on raw HTTP has to know which flavour it is
//! talking to in every prompt downstream. This normalises once, at the edge,
//! and everything after reads `matches` no matter what is behind it. Swapping
//! Qdrant for Pinecone becomes a change to one node rather than to every
//! template that quotes it.
//!
//! # What a preset is, and what it is not
//!
//! A `provider` fills in the parts of the request that are fixed for that
//! product: the path, the header its key goes in, what it calls `top_k`. It is
//! not an integration and it does not hide the endpoint — you still say where
//! your cluster is, because on-prem is the case that matters most and a
//! preset that assumed a hostname would be useless for it.
//!
//! Response *shapes* are given as defaults rather than as law, because a
//! service returns your documents under your field names. Every one of them
//! can be overridden with `matches_at` and `text_at`, and a service nobody
//! preset is `provider: custom` — an endpoint, a JSON body, and the same
//! normalisation.
//!
//! # Text or vectors
//!
//! Some of these take a question as text and embed it themselves. Others take
//! a vector and expect you to have embedded it already. That is a property of
//! the product, not a choice this makes, so a preset that needs a vector says
//! so and refuses without one instead of sending a query the service will
//! silently interpret as an empty search.
//!
//! # What is deliberately absent
//!
//! Anything whose authentication is AWS SigV4 — Bedrock Knowledge Bases,
//! Neptune with IAM. Signing a request is not a header, and a half-signed
//! request that 403s is worse than an honest gap: point those at a gateway
//! that signs, and use `custom`.

use serde_json::{Value, json};

use crate::actions::{Bounds, request};
use crate::engine::Step;

/// Where a key goes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Auth {
    /// `Authorization: Bearer …`
    Bearer,
    /// A header of the product's own choosing, holding the key by itself.
    Header(&'static str),
    /// `Authorization: Basic …`, already base64 in the stored secret.
    Basic,
}

/// How a service lays out the answer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    /// A list of objects, one per match. What most return.
    Rows,
    /// Parallel arrays — ids here, documents there, scores somewhere else.
    ///
    /// Chroma and Neo4j's newer endpoint both do this, and it is the reason
    /// auto-detection alone was never going to be enough: there is no object
    /// to detect. The columns are zipped back into matches here.
    Columns,
}

/// What is fixed about talking to one product.
#[derive(Debug, Clone)]
struct Preset {
    /// Appended to the endpoint. `{index}`, `{namespace}` and `{database}`
    /// come from the node's config.
    path: &'static str,
    auth: Auth,
    /// This product searches on a vector and will not embed a question.
    needs_vector: bool,
    shape: Shape,
    /// Where the matches are, when the node does not say.
    matches_at: &'static str,
    /// Where the text is inside one, when the node does not say.
    text_at: &'static str,
    score_at: &'static str,
    id_at: &'static str,
    metadata_at: &'static str,
    /// Column names, for `Shape::Columns`.
    columns: &'static [&'static str],
}

const ROWS: Preset = Preset {
    path: "",
    auth: Auth::Bearer,
    needs_vector: false,
    shape: Shape::Rows,
    matches_at: "",
    text_at: "",
    score_at: "score",
    id_at: "id",
    metadata_at: "metadata",
    columns: &[],
};

/// Every product this build knows how to address, and how.
///
/// On-prem and managed are the same entry: the difference between a Qdrant in
/// a cluster and Qdrant Cloud is the hostname, which you supply either way.
fn preset(provider: &str) -> Option<Preset> {
    Some(match provider {
        /* Self-hosted or Qdrant Cloud. Searches on a vector; the payload is
        whatever you stored, so the text is under a field you chose — `text` is
        the common name for it and `text_at` covers the rest. */
        "qdrant" => Preset {
            path: "/collections/{index}/points/query",
            auth: Auth::Header("api-key"),
            needs_vector: true,
            matches_at: "result.points",
            text_at: "payload.text",
            metadata_at: "payload",
            ..ROWS
        },

        /* Pinecone's integrated inference: it embeds the text itself, which is
        why this takes a question rather than a vector. The endpoint is the
        index host, which Pinecone gives you per index. */
        "pinecone" => Preset {
            path: "/records/namespaces/{namespace}/search",
            auth: Auth::Header("Api-Key"),
            matches_at: "result.hits",
            text_at: "fields.text",
            score_at: "_score",
            id_at: "_id",
            metadata_at: "fields",
            ..ROWS
        },

        /* Elasticsearch and OpenSearch answer identically and differ in how
        the key is presented; both are overwhelmingly on-prem. The body is
        yours, because what a semantic query looks like depends on how the
        index was mapped — `{{query}}` is rendered in it. */
        "elasticsearch" => Preset {
            path: "/{index}/_search",
            auth: Auth::Header("Authorization"),
            matches_at: "hits.hits",
            text_at: "_source.text",
            score_at: "_score",
            id_at: "_id",
            metadata_at: "_source",
            ..ROWS
        },
        "opensearch" => Preset {
            path: "/{index}/_search",
            auth: Auth::Basic,
            matches_at: "hits.hits",
            text_at: "_source.text",
            score_at: "_score",
            id_at: "_id",
            metadata_at: "_source",
            ..ROWS
        },

        // Text in, matches out, and the score arrives under an odd name.
        "azure_ai_search" => Preset {
            path: "/indexes/{index}/docs/search",
            auth: Auth::Header("api-key"),
            matches_at: "value",
            text_at: "content",
            score_at: "@search.score",
            ..ROWS
        },

        "milvus" => Preset {
            path: "/v2/vectordb/entities/search",
            needs_vector: true,
            matches_at: "data",
            text_at: "text",
            score_at: "distance",
            ..ROWS
        },

        /* Chroma answers sideways: ids, documents, distances and metadatas as
        four parallel arrays, each wrapped in one more array because it
        supports several queries at once. Zipped back into matches below. */
        "chroma" => Preset {
            path: "/api/v1/collections/{index}/query",
            shape: Shape::Columns,
            columns: &["ids", "documents", "distances", "metadatas"],
            score_at: "distances",
            ..ROWS
        },

        /* Weaviate, self-hosted or cloud. Its REST search is GraphQL, so the
        body is yours and `{{query}}` goes in it; what this preset buys is the
        path, the header and where the answer lives. */
        "weaviate" => Preset {
            path: "/v1/graphql",
            matches_at: "data.Get",
            text_at: "text",
            // Weaviate keeps the parts that are not your data out of the way.
            score_at: "_additional.certainty",
            id_at: "_additional.id",
            ..ROWS
        },

        // ----------------------------------------------------------- graphs

        /* Neo4j, self-hosted or Aura. The Query API returns a header row of
        field names and then rows of values — columns, in this module's terms.
        The statement is yours; `{{query}}` and `{{entity}}` render in it. */
        "neo4j" => Preset {
            path: "/db/{database}/query/v2",
            auth: Auth::Basic,
            shape: Shape::Columns,
            matches_at: "data.values",
            columns: &["data.fields"],
            ..ROWS
        },

        /* Neptune with openCypher over a token-authenticating proxy, or
        Neptune Analytics. IAM-signed Neptune is the SigV4 case in the module
        note: point it at a gateway that signs. */
        "neptune" => Preset {
            path: "/openCypher",
            matches_at: "results",
            ..ROWS
        },

        /* An endpoint of your own — a wrapper, a retrieval service you wrote,
        or a product nobody has preset. The default, and the reason none of the
        above is load-bearing. */
        "custom" | "" => ROWS,

        _ => return None,
    })
}

/// The products this build can address, for an error message that helps.
const PROVIDERS: &[&str] = &[
    "qdrant",
    "pinecone",
    "elasticsearch",
    "opensearch",
    "azure_ai_search",
    "milvus",
    "chroma",
    "weaviate",
    "neo4j",
    "neptune",
    "custom",
];

const MATCH_KEYS: &[&str] = &["matches", "results", "documents", "chunks", "hits", "data"];
const TEXT_KEYS: &[&str] = &[
    "text",
    "content",
    "chunk",
    "page_content",
    "body",
    "document",
];
const SCORE_KEYS: &[&str] = &["score", "relevance", "similarity", "distance"];
const ENTITY_KEYS: &[&str] = &["entities", "nodes", "vertices"];
const RELATION_KEYS: &[&str] = &["relations", "relationships", "edges", "triples"];

/// The value at a dotted path.
///
/// A literal key wins over a path, because some products use a dot inside a
/// field name — Azure AI Search returns `@search.score`, which is one key and
/// not a `score` under a `@search`. Reading it as a path would look for
/// something that is not there.
fn at<'a>(body: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() {
        return None;
    }
    body.get(path)
        .or_else(|| body.pointer(&format!("/{}", path.replace('.', "/"))))
}

/// An explicit path, then a preset's default, then the usual names.
///
/// An explicit path that finds nothing is `None` rather than a fall back:
/// somebody who wrote `matches_at: data.hits` and silently got the
/// auto-detected answer instead would have a workflow that works until the day
/// their service adds a field.
fn pick<'a>(
    body: &'a Value,
    explicit: Option<&str>,
    default: &str,
    keys: &[&str],
) -> Option<&'a Value> {
    if let Some(path) = explicit {
        return at(body, path);
    }
    at(body, default).or_else(|| keys.iter().find_map(|key| body.get(*key)))
}

/// One match, in the shape everything downstream reads.
fn as_match(raw: &Value, preset: &Preset, text_at: Option<&str>) -> Value {
    // A service that returns bare strings is returning the text itself.
    if let Value::String(text) = raw {
        return json!({ "id": Value::Null, "text": text, "score": Value::Null, "metadata": {} });
    }

    let text = pick(raw, text_at, preset.text_at, TEXT_KEYS)
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();

    json!({
        "id": at(raw, preset.id_at)
            .or_else(|| raw.get("id"))
            .or_else(|| raw.get("_id"))
            .cloned()
            .unwrap_or(Value::Null),
        "text": text,
        "score": at(raw, preset.score_at)
            .or_else(|| SCORE_KEYS.iter().find_map(|k| raw.get(*k)))
            .cloned()
            .unwrap_or(Value::Null),
        /* Kept whole rather than flattened. Citations, permissions and filters
        all live here, and a node that dropped what it did not recognise would
        be the reason a source link cannot be rendered. */
        "metadata": at(raw, preset.metadata_at)
            .or_else(|| raw.get("metadata"))
            .or_else(|| raw.get("meta"))
            .cloned()
            .unwrap_or_else(|| json!({})),
    })
}

/// Chroma and Neo4j answer sideways. Zip the columns back into matches.
///
/// Chroma nests one more level because it supports several queries at once;
/// this asks one, so the first row of each column is the answer.
fn from_columns(answer: &Value, preset: &Preset) -> Vec<Value> {
    let column = |name: &str| -> Vec<Value> {
        match at(answer, name).or_else(|| answer.get(name)) {
            // `[[...]]` — one list per query, and there is one query.
            Some(Value::Array(rows)) => match rows.first() {
                Some(Value::Array(inner)) => inner.clone(),
                _ => rows.clone(),
            },
            _ => Vec::new(),
        }
    };

    let ids = column("ids");
    let documents = column("documents");
    let scores = column(preset.score_at);
    let metadatas = column("metadatas");

    /* Neo4j's rows are lists of values with the field names in a header, so
    the row itself is the match and there is nothing to zip. Recognised by
    having no `documents` column. */
    if documents.is_empty() {
        let rows = match at(answer, preset.matches_at) {
            Some(Value::Array(rows)) => rows.clone(),
            _ => Vec::new(),
        };
        let fields = preset
            .columns
            .first()
            .and_then(|f| at(answer, f))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        return rows
            .iter()
            .map(|row| {
                /* Named by the header, so a Cypher `RETURN c.text AS text`
                lands where the rest of this module expects text to be. */
                let named: serde_json::Map<String, Value> = fields
                    .iter()
                    .filter_map(Value::as_str)
                    .zip(row.as_array().cloned().unwrap_or_default())
                    .map(|(k, v)| (k.to_string(), v))
                    .collect();
                let named = Value::Object(named);
                json!({
                    "id": named.get("id").cloned().unwrap_or(Value::Null),
                    "text": TEXT_KEYS
                        .iter()
                        .find_map(|k| named.get(*k))
                        .map(|v| match v {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        })
                        .unwrap_or_default(),
                    "score": SCORE_KEYS.iter().find_map(|k| named.get(*k)).cloned().unwrap_or(Value::Null),
                    "metadata": named,
                })
            })
            .collect();
    }

    documents
        .iter()
        .enumerate()
        .map(|(i, text)| {
            json!({
                "id": ids.get(i).cloned().unwrap_or(Value::Null),
                "text": match text {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                },
                "score": scores.get(i).cloned().unwrap_or(Value::Null),
                "metadata": metadatas.get(i).cloned().unwrap_or_else(|| json!({})),
            })
        })
        .collect()
}

/// What the node is asking for, before any product's spelling of it.
struct Ask<'a> {
    query: &'a str,
    /// Already embedded, for the products that will not embed for you.
    vector: Option<&'a Value>,
    top_k: u64,
    index: &'a str,
    filters: Option<&'a Value>,
    graph: bool,
    hops: u64,
    entity: Option<&'a str>,
}

/// The body a product expects, with what the node asked for in it.
fn body_for(provider: &str, ask: &Ask) -> Value {
    let Ask {
        query,
        vector,
        top_k,
        index,
        filters,
        graph,
        hops,
        entity,
    } = *ask;

    let mut body = match provider {
        "qdrant" => json!({
            "query": vector,
            "limit": top_k,
            "with_payload": true,
        }),
        "pinecone" => json!({
            "query": { "inputs": { "text": query }, "top_k": top_k },
        }),
        "azure_ai_search" => json!({ "search": query, "top": top_k }),
        "milvus" => json!({
            "collectionName": index,
            "data": [vector],
            "limit": top_k,
            "outputFields": ["*"],
        }),
        "chroma" => json!({ "query_texts": [query], "n_results": top_k }),
        "neptune" => json!({ "query": query }),

        /* Elasticsearch, OpenSearch, Weaviate and Neo4j all need a body only
        the customer can write — a query DSL against their mapping, a GraphQL
        selection against their class, a Cypher statement against their model.
        `body` carries it and `{{query}}` renders inside it. */
        _ => json!({ "query": query }),
    };

    if let Some(object) = body.as_object_mut() {
        if let Some(filters) = filters {
            let key = match provider {
                "qdrant" => "filter",
                "azure_ai_search" => "filter",
                "chroma" => "where",
                _ => "filters",
            };
            object.insert(key.into(), filters.clone());
        }
        if graph {
            /* How far the service may walk from what it matched. Bounded here
            as well as there: a depth somebody typed as 50 is a request that
            will either time out or return a subgraph nothing downstream can
            read. */
            object.insert("hops".into(), json!(hops.min(6)));
            if let Some(entity) = entity {
                object.insert("entity".into(), json!(entity));
            }
        }
    }
    body
}

/// Ask a retrieval service, and normalise what it says.
pub async fn retrieve(
    node: &trazium_core::def::Node,
    input: &Value,
    graph: bool,
) -> Result<Step, String> {
    let config = &node.config;
    let string = |key: &str| config.get(key).and_then(Value::as_str);
    let rendered = |key: &str| string(key).map(|t| crate::llm::render(t, input));

    let provider = string("provider").unwrap_or("custom");
    let preset = preset(provider).ok_or_else(|| {
        format!(
            "`{}` names provider `{provider}`, which this build does not know. \
             It knows: {}. Anything else works as `custom` with an `endpoint`.",
            node.id,
            PROVIDERS.join(", ")
        )
    })?;

    let endpoint = rendered("endpoint").unwrap_or_default();
    if endpoint.is_empty() {
        return Err(format!(
            "`{}` needs an `endpoint` — this is bring-your-own retrieval, so it \
             points at the service you already run, on-prem or managed",
            node.id
        ));
    }

    let query = rendered("query").unwrap_or_default();
    let entity = rendered("entity");
    if query.trim().is_empty() && entity.is_none() {
        return Err(format!("`{}` needs a `query` to retrieve for", node.id));
    }

    /* Some products embed the question themselves; others search on a vector
    and expect one. That is a property of the product, so a preset that needs
    one refuses without it rather than sending a search the service will read
    as empty. */
    let vector = config.get("vector").filter(|v| v.is_array());
    if preset.needs_vector && vector.is_none() {
        return Err(format!(
            "`{provider}` searches on a vector rather than on text, so `{}` needs \
             a `vector` — embed the question in a step before this one and pass it in",
            node.id
        ));
    }

    let index = rendered("index").unwrap_or_default();
    let url = format!(
        "{}{}",
        endpoint.trim_end_matches('/'),
        preset
            .path
            .replace("{index}", &index)
            .replace(
                "{namespace}",
                &rendered("namespace").unwrap_or_else(|| "__default__".into())
            )
            .replace(
                "{database}",
                &rendered("database").unwrap_or_else(|| "neo4j".into())
            )
    );

    let mut body = body_for(
        provider,
        &Ask {
            query: &query,
            vector,
            top_k: config.get("top_k").and_then(Value::as_u64).unwrap_or(5),
            index: &index,
            filters: config.get("filters"),
            graph,
            hops: config.get("hops").and_then(Value::as_u64).unwrap_or(2),
            entity: entity.as_deref(),
        },
    );
    /* The customer's own body, last, so it wins. For the products whose query
    language only they can write, this *is* the request. */
    if let Some(extra) = config.get("body") {
        let extra = match extra {
            Value::String(template) => {
                serde_json::from_str(&crate::llm::render(template, input))
                    .map_err(|e| format!("`{}` has a `body` that is not JSON: {e}", node.id))?
            }
            other => other.clone(),
        };
        match (body.as_object_mut(), extra.as_object()) {
            (Some(base), Some(extra)) => {
                for (k, v) in extra {
                    base.insert(k.clone(), v.clone());
                }
            }
            _ => body = extra,
        }
    }

    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    /* Resolved before this step ran, so a `{{secrets.*}}` here is already the
    key — and already known to the redactor, which is why it can go in a header
    without appearing in the log. */
    if let Some(key) = string("credentials").filter(|k| !k.is_empty()) {
        let (name, value) = match preset.auth {
            Auth::Bearer => ("authorization".to_string(), format!("Bearer {key}")),
            Auth::Basic => ("authorization".to_string(), format!("Basic {key}")),
            /* Elasticsearch puts its key in `Authorization` with a scheme of
            its own. A preset that hard-coded `ApiKey` would be wrong for a
            deployment using basic auth, so the scheme comes from the secret
            and this only decides which header. */
            Auth::Header("Authorization") => ("authorization".to_string(), key.to_string()),
            Auth::Header(name) => (name.to_ascii_lowercase(), key.to_string()),
        };
        headers.push((name, value));
    }
    if let Some(extra) = config.get("headers").and_then(Value::as_object) {
        for (k, v) in extra {
            headers.push((
                k.clone(),
                crate::llm::render(v.as_str().unwrap_or_default(), input),
            ));
        }
    }

    let sent = request(
        "POST",
        &url,
        &headers,
        Some(&body.to_string()),
        Bounds::of(config),
    )
    .await?;

    if !(200..300).contains(&sent.status) {
        return Err(format!(
            "`{url}` answered {} — {}",
            sent.status,
            sent.body.chars().take(200).collect::<String>()
        ));
    }

    let answer = sent.parsed();
    let matches =
        normalise(&answer, &preset, string("matches_at"), string("text_at")).ok_or_else(|| {
            format!(
                "`{}` could not find the matches in what `{url}` returned — \
                 set `matches_at` to the field they are under",
                node.id
            )
        })?;

    let mut output = json!({
        "input": input,
        "query": query,
        "count": matches.len(),
        /* One joined string alongside the structured matches. Nearly every use
        of this ends up in a prompt, and making every workflow write the same
        join is making every workflow get the separator slightly different. */
        "context": matches
            .iter()
            .filter_map(|m| m["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        "matches": matches,
    });

    if graph {
        let object = output.as_object_mut().expect("just built");
        for (field, keys) in [("entities", ENTITY_KEYS), ("relations", RELATION_KEYS)] {
            object.insert(
                field.into(),
                pick(&answer, string(&format!("{field}_at")), "", keys)
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            );
        }
    }

    Ok(Step {
        output,
        branch: None,
        metrics: Some(json!({
            "url": url,
            "provider": provider,
            "method": "POST",
            "status": sent.status,
            "latency_ms": sent.latency_ms,
            "attempts": sent.attempts,
            "matches": matches.len(),
        })),
    })
}

/// Whatever came back, as matches.
fn normalise(
    answer: &Value,
    preset: &Preset,
    matches_at: Option<&str>,
    text_at: Option<&str>,
) -> Option<Vec<Value>> {
    if preset.shape == Shape::Columns {
        return Some(from_columns(answer, preset));
    }

    // A response that is already a list is the list.
    let found = match answer {
        Value::Array(_) => Some(answer),
        other => pick(other, matches_at, preset.matches_at, MATCH_KEYS),
    }?;

    /* Weaviate's GraphQL answer is `data.Get.{ClassName}: [...]`, and the
    class is the customer's. One object with one list inside it is that. */
    let found = match found {
        Value::Object(map) if map.len() == 1 => map.values().next().unwrap_or(found),
        other => other,
    };

    Some(
        found
            .as_array()?
            .iter()
            .map(|m| as_match(m, preset, text_at))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(pairs: &[(&str, Value)]) -> trazium_core::def::Node {
        trazium_core::def::Node {
            id: "context".into(),
            kind: "connection.rag".into(),
            position: None,
            config: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        }
    }

    #[tokio::test]
    async fn a_retrieval_node_says_what_it_needs() {
        let missing = retrieve(&node(&[]), &json!({}), false).await.unwrap_err();
        assert!(
            missing.contains("bring-your-own"),
            "and says why there is no default: {missing}"
        );

        let unknown = retrieve(
            &node(&[
                ("provider", json!("pgvector")),
                ("endpoint", json!("https://x.test")),
            ]),
            &json!({}),
            false,
        )
        .await
        .unwrap_err();
        /* pgvector is not an HTTP service — it is Postgres, and it is reached
        with `connection.sql`. Naming what this build does know is the
        difference between a dead end and a next step. */
        assert!(unknown.contains("qdrant"), "{unknown}");
        assert!(unknown.contains("custom"), "{unknown}");

        /* A product that searches on a vector will not embed a question, and
        an empty vector is an empty search rather than an error — so this is
        refused rather than sent. */
        let no_vector = retrieve(
            &node(&[
                ("provider", json!("qdrant")),
                ("endpoint", json!("https://q.test")),
                ("index", json!("clauses")),
                ("query", json!("who signed?")),
            ]),
            &json!({}),
            false,
        )
        .await
        .unwrap_err();
        assert!(
            no_vector.contains("embed the question in a step before this one"),
            "{no_vector}"
        );
    }

    #[test]
    fn every_product_lands_on_the_same_shape() {
        /* The reason this is a node rather than a `connection.http`. Each of
        these is the answer a real product gives; a workflow built on raw HTTP
        would need a different template for each one. */
        let cases: Vec<(&str, Value)> = vec![
            (
                "qdrant",
                json!({ "result": { "points": [
                    { "id": 7, "score": 0.91, "payload": { "text": "hello", "url": "s/1" } }
                ]}}),
            ),
            (
                "pinecone",
                json!({ "result": { "hits": [
                    { "_id": "7", "_score": 0.91, "fields": { "text": "hello" } }
                ]}}),
            ),
            (
                "elasticsearch",
                json!({ "hits": { "hits": [
                    { "_id": "7", "_score": 0.91, "_source": { "text": "hello" } }
                ]}}),
            ),
            (
                "azure_ai_search",
                json!({ "value": [{ "id": "7", "@search.score": 0.91, "content": "hello" }] }),
            ),
            (
                "milvus",
                json!({ "data": [{ "id": 7, "distance": 0.09, "text": "hello" }] }),
            ),
            (
                "chroma",
                json!({
                    "ids": [["7"]],
                    "documents": [["hello"]],
                    "distances": [[0.09]],
                    "metadatas": [[{ "url": "s/1" }]],
                }),
            ),
            (
                "weaviate",
                json!({ "data": { "Get": { "Clause": [
                    { "text": "hello", "_additional": { "id": "7", "certainty": 0.91 } }
                ]}}}),
            ),
            (
                "custom",
                json!({ "results": [{ "id": "7", "content": "hello", "relevance": 0.91 }] }),
            ),
        ];

        for (provider, answer) in cases {
            let preset = preset(provider).unwrap_or_else(|| panic!("{provider} is preset"));
            let matches =
                normalise(&answer, &preset, None, None).unwrap_or_else(|| panic!("{provider}"));

            assert_eq!(matches.len(), 1, "{provider}");
            assert_eq!(matches[0]["text"], "hello", "{provider}: {:?}", matches[0]);
            assert!(
                !matches[0]["score"].is_null(),
                "{provider} carries its score under whatever it calls it"
            );
            assert!(
                !matches[0]["id"].is_null(),
                "{provider} carries its id: {:?}",
                matches[0]
            );
        }
    }

    #[test]
    fn a_graph_answer_arrives_as_rows_of_named_fields() {
        /* Neo4j's Query API returns a header of field names and then rows of
        values, which is a shape auto-detection could never have found: there
        is no object to detect. A Cypher `RETURN c.id AS id, c.text AS text`
        lands where everything downstream looks for it. */
        let answer = json!({ "data": {
            "fields": ["id", "text", "score"],
            "values": [["c1", "signed by Ada", 0.8], ["c2", "countersigned", 0.6]],
        }});
        let preset = preset("neo4j").expect("preset");
        let matches = normalise(&answer, &preset, None, None).expect("rows");

        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0]["id"], "c1");
        assert_eq!(matches[0]["text"], "signed by Ada");
        assert_eq!(matches[1]["score"], 0.6);
    }

    #[test]
    fn metadata_is_kept_whole() {
        // Citations, permissions and filters all live here.
        let preset = preset("qdrant").expect("preset");
        let answer = json!({ "result": { "points": [
            { "id": 1, "payload": { "text": "x", "url": "https://s/1", "page": 4 } }
        ]}});
        let matches = normalise(&answer, &preset, None, None).expect("matches");
        assert_eq!(matches[0]["metadata"]["url"], "https://s/1");
        assert_eq!(matches[0]["metadata"]["page"], 4);
    }

    #[test]
    fn an_explicit_path_beats_the_preset_and_does_not_fall_back() {
        /* Your documents are under your field names, so a preset's idea of
        where the text is has to be a default rather than a law — and an
        explicit path that finds nothing must not quietly become a guess. */
        let preset = preset("qdrant").expect("preset");
        let answer = json!({ "result": { "points": [
            { "id": 1, "payload": { "passage": "right", "text": "wrong" } }
        ]}});

        let matches = normalise(&answer, &preset, None, Some("payload.passage")).expect("matches");
        assert_eq!(matches[0]["text"], "right");

        assert!(
            normalise(&answer, &preset, Some("nowhere"), None).is_none(),
            "a matches_at that finds nothing is an error, not a fall back"
        );
    }

    #[test]
    fn the_body_is_the_one_each_product_actually_wants() {
        let vector = json!([0.1, 0.2]);
        let filters = json!({ "must": [] });
        let base = Ask {
            query: "q",
            vector: None,
            top_k: 5,
            index: "",
            filters: None,
            graph: false,
            hops: 2,
            entity: None,
        };
        let qdrant = body_for(
            "qdrant",
            &Ask {
                vector: Some(&vector),
                index: "clauses",
                filters: Some(&filters),
                ..base
            },
        );
        assert_eq!(qdrant["limit"], 5);
        assert_eq!(qdrant["with_payload"], true);
        assert!(qdrant["filter"].is_object(), "Qdrant calls it `filter`");

        let pinecone = body_for("pinecone", &Ask { ..base });
        assert_eq!(pinecone["query"]["inputs"]["text"], "q");
        assert_eq!(pinecone["query"]["top_k"], 5);

        let lang = json!({ "lang": "en" });
        let chroma = body_for(
            "chroma",
            &Ask {
                filters: Some(&lang),
                ..base
            },
        );
        assert_eq!(chroma["query_texts"][0], "q");
        assert_eq!(chroma["n_results"], 5);
        assert!(chroma["where"].is_object(), "Chroma calls it `where`");

        // A walk somebody typed as 50 is a timeout, not a search.
        let graph = body_for(
            "custom",
            &Ask {
                graph: true,
                hops: 50,
                entity: Some("acme"),
                ..base
            },
        );
        assert_eq!(graph["hops"], 6);
        assert_eq!(graph["entity"], "acme");
    }
}
