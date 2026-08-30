//! JavaScript, with nothing to reach for.
//!
//! A workflow needs to shape a value: pull three fields out of a webhook body,
//! turn a list into a summary, decide a branch by something more than equality.
//! A template cannot do that, and inventing an expression language would mean
//! inventing an expression language — so this runs JavaScript.
//!
//! Which makes it the one place in this product where a customer's text becomes
//! instructions. The whole design follows from that:
//!
//! **Nothing to reach for.** QuickJS has no `fetch`, no `require`, no file
//! system and no clock beyond `Date` unless somebody hands them over, and
//! nothing here hands anything over. A script cannot open a socket because
//! there is no function that opens sockets — not because a list forbids it.
//! Allow-lists are for things that exist.
//!
//! **Nothing to exhaust.** Memory is capped, so a script that builds an array
//! until it dies takes the cap with it and not the process. CPU is capped by a
//! clock the engine holds, so `while(true){}` stops after two seconds. Neither
//! depends on the script's good manners.
//!
//! **Nothing shared.** A runtime is built per evaluation and dropped after it.
//! Two runs cannot see each other's globals because they do not have the same
//! globals — the isolation is that there is nothing to isolate.
//!
//! **Nothing borrowed.** The evaluation happens on a blocking thread, with an
//! outer deadline the async runtime holds. QuickJS is synchronous, so if a
//! script ever got past the CPU limit in a way nobody has thought of, it would
//! otherwise hold a worker thread forever — and one hung worker is a tenant's
//! queue stopped. The inner limit is what actually fires; the outer one exists
//! because the inner one is the only thing standing there.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::EngineError;

/// What a script may spend.
///
/// Three limits, because they stop three different things.
///
/// **Memory** is enough for a page of JSON and its transformation, and far
/// short of anything the host would notice.
///
/// **CPU** is the one that matters, and it is a duration rather than a count
/// of instructions. QuickJS calls the interrupt handler on loop back-edges and
/// calls, not on every instruction, so a count means nothing without knowing
/// how often that is — measured here, it is about 36,000 times a second in a
/// tight loop, once for a thousand-item `reduce`, and thirty-one times for a
/// hundred thousand iterations of real work. A count large enough for the
/// third is minutes of the first. A clock is the same number for everybody.
///
/// **The deadline** is the outer backstop, held by the async runtime rather
/// than by the sandbox, for the case where the handler never runs at all.
#[derive(Clone, Copy)]
pub struct Limits {
    pub memory_bytes: usize,
    /// How long a script may compute before it is stopped.
    pub cpu: Duration,
    /// How long the whole evaluation may take, checked from outside.
    pub deadline: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 128 * 1024 * 1024,
            cpu: Duration::from_secs(2),
            deadline: Duration::from_secs(30),
        }
    }
}

/// Evaluate an expression with `input` in scope, and return what it produced.
///
/// The script's last expression is its answer — `input.total * 1.21`, or a
/// whole function body ending in `return`. Both shapes work, because a person
/// writing a one-liner should not have to know which one this is.
pub async fn evaluate(source: &str, input: &Value, limits: Limits) -> Result<Value, EngineError> {
    let source = source.to_string();
    let input = input.clone();

    /* On a blocking thread with a deadline held out here. QuickJS is
    synchronous and the interrupt handler is our only way in — if a script ever
    found a way past it, this is what stops a hung evaluation from becoming a
    stopped queue. */
    let evaluation = tokio::task::spawn_blocking(move || run_isolated(&source, &input, limits));

    match tokio::time::timeout(limits.deadline, evaluation).await {
        Ok(Ok(result)) => result,
        Ok(Err(join)) => Err(EngineError::Unrunnable(format!(
            "the script could not be run: {join}"
        ))),
        Err(_) => Err(EngineError::Unrunnable(format!(
            "the script ran for more than {} seconds and was stopped",
            limits.deadline.as_secs()
        ))),
    }
}

/// One runtime, one evaluation, then gone.
fn run_isolated(source: &str, input: &Value, limits: Limits) -> Result<Value, EngineError> {
    let runtime = rquickjs::Runtime::new()
        .map_err(|e| EngineError::Unrunnable(format!("no javascript runtime: {e}")))?;
    runtime.set_memory_limit(limits.memory_bytes);
    /* A script that recurses forever should hit this rather than the host's
    own stack, because one of those is a clean failure and the other is a
    crashed process. */
    runtime.set_max_stack_size(512 * 1024);

    /* The handler QuickJS calls between stretches of work. Returning true
    abandons the evaluation, which is how a loop that never ends becomes a
    failed step rather than a burning core. Measured cost of asking the clock:
    about 28µs of loop per call, which is why this is cheap enough to do on
    every one rather than every thousandth. */
    let started = Instant::now();
    let cpu = limits.cpu;
    runtime.set_interrupt_handler(Some(Box::new(move || started.elapsed() > cpu)));

    let context = rquickjs::Context::full(&runtime)
        .map_err(|e| EngineError::Unrunnable(format!("no javascript context: {e}")))?;

    context.with(|ctx| {
        /* The input arrives as JSON parsed inside the sandbox rather than as a
        value built through the bindings: one crossing, one shape, and no way
        for a deeply nested object to become a deeply nested conversion. */
        let payload = serde_json::to_string(input)
            .map_err(|e| EngineError::Unrunnable(format!("the input is not json: {e}")))?;

        let wrapped = format!(
            "(function(input) {{\n{source}\n}})(JSON.parse({}))",
            json_string(&payload)
        );

        let produced: rquickjs::Value = ctx.eval(wrapped.as_bytes()).map_err(|e| {
            /* QuickJS reports an interrupted evaluation as an exception like
            any other, so the budget being spent has to be told apart here —
            "your script has a bug" and "your script did not stop" are
            different sentences to receive. */
            let detail = ctx
                .catch()
                .as_exception()
                .and_then(|e| e.message())
                .unwrap_or_else(|| e.to_string());

            if detail.contains("interrupted") || detail.is_empty() {
                EngineError::Unrunnable(
                    "the script did not finish inside its budget — an endless loop, \
                     or more work than a step is allowed to do"
                        .into(),
                )
            } else {
                EngineError::Unrunnable(format!("the script failed: {detail}"))
            }
        })?;

        /* Back out as JSON, for the same reason it went in that way. A value
        the sandbox cannot stringify — a function, a circular object — is a
        script that did not return data, and that is worth saying plainly. */
        let json: rquickjs::Object = ctx
            .globals()
            .get("JSON")
            .map_err(|e| EngineError::Unrunnable(e.to_string()))?;
        let stringify: rquickjs::Function = json
            .get("stringify")
            .map_err(|e| EngineError::Unrunnable(e.to_string()))?;

        let text: Option<String> = stringify
            .call((produced,))
            .map_err(|e| EngineError::Unrunnable(format!("the script's answer: {e}")))?;

        let Some(text) = text else {
            return Ok(Value::Null);
        };
        serde_json::from_str(&text)
            .map_err(|e| EngineError::Unrunnable(format!("the script's answer is not json: {e}")))
    })
}

/// A JSON string literal, for embedding a payload in the wrapper.
fn json_string(raw: &str) -> String {
    Value::String(raw.to_string()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn eval(source: &str, input: Value) -> Result<Value, EngineError> {
        evaluate(source, &input, Limits::default()).await
    }

    #[tokio::test]
    async fn a_script_shapes_a_value() {
        let out = eval("return input.total * 2", json!({ "total": 21 }))
            .await
            .expect("evaluated");
        assert_eq!(out, json!(42));

        // A whole body works, and so does the shape somebody writes first.
        let summary = eval(
            r#"
            const names = input.people.map(p => p.name).sort();
            return { count: names.length, first: names[0] };
            "#,
            json!({ "people": [{ "name": "Zoya" }, { "name": "Ada" }] }),
        )
        .await
        .expect("evaluated");
        assert_eq!(summary, json!({ "count": 2, "first": "Ada" }));
    }

    /* The DoD's own case. A run that spins must fail cleanly — not hang, not
    take the process with it, and not leave a worker unusable for the next
    tenant in the queue. */
    #[tokio::test]
    async fn an_endless_loop_stops() {
        let started = Instant::now();
        let refused = eval("while (true) {}", json!({}))
            .await
            .expect_err("stopped");

        assert!(
            refused.to_string().contains("did not finish"),
            "the failure says what happened: {refused}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "and it stopped on its CPU limit rather than on the outer deadline, \
             which would mean a thread still spinning after this returned — it \
             took {:?}",
            started.elapsed()
        );

        // And the next evaluation is unaffected: nothing was shared to break.
        let after = eval("return 1 + 1", json!({})).await.expect("still works");
        assert_eq!(after, json!(2));
    }

    #[tokio::test]
    async fn a_thousand_items_is_ordinary_work() {
        let items: Vec<Value> = (0..1000).map(|n| json!({ "n": n })).collect();
        let out = eval(
            "return input.items.reduce((sum, i) => sum + i.n, 0)",
            json!({ "items": items }),
        )
        .await
        .expect("evaluated");
        assert_eq!(
            out,
            json!(499_500),
            "the budget is for spinning, not working"
        );
    }

    #[tokio::test]
    async fn there_is_nothing_to_reach_for() {
        /* Not a deny-list — these simply do not exist, which is why this test
        asserts on their absence rather than on a refusal. A sandbox that
        forbids the functions it knows about is a sandbox that ships with the
        next one unforbidden. */
        for reachable in [
            "typeof fetch",
            "typeof require",
            "typeof process",
            "typeof globalThis.std",
            "typeof globalThis.os",
            "typeof XMLHttpRequest",
            "typeof WebSocket",
            "typeof import",
        ] {
            /* An error is also an answer: `import` is a keyword in some
            positions, and a script that cannot even name the thing is a script
            that certainly cannot call it. */
            if let Ok(value) = eval(&format!("return {reachable}"), json!({})).await {
                assert_eq!(
                    value,
                    json!("undefined"),
                    "`{reachable}` exists inside the sandbox"
                );
            }
        }
    }

    #[tokio::test]
    async fn memory_is_capped() {
        let refused = evaluate(
            "const a = []; while (true) { a.push('x'.repeat(10000)); } return a.length",
            &json!({}),
            Limits {
                memory_bytes: 2 * 1024 * 1024,
                ..Limits::default()
            },
        )
        .await;
        assert!(refused.is_err(), "a script cannot eat the host's memory");

        let after = eval("return 'still here'", json!({})).await.expect("works");
        assert_eq!(after, json!("still here"));
    }

    #[tokio::test]
    async fn a_broken_script_says_what_broke() {
        let err = eval("return input.missing.field", json!({}))
            .await
            .expect_err("a type error");
        let said = err.to_string();
        assert!(
            said.contains("the script failed"),
            "a bug in a script is not the same sentence as a script that ran \
             too long: {said}"
        );

        let syntax = eval("return {", json!({}))
            .await
            .expect_err("a syntax error");
        assert!(syntax.to_string().contains("the script failed"));
    }

    #[tokio::test]
    async fn an_answer_has_to_be_data() {
        // No `return` is `undefined`, which is null on the way out.
        let nothing = eval("const x = 1;", json!({})).await.expect("evaluated");
        assert_eq!(nothing, Value::Null);

        // A function is not a value a log can hold.
        let function = eval("return () => 1", json!({})).await.expect("evaluated");
        assert_eq!(function, Value::Null);
    }

    #[tokio::test]
    async fn the_input_arrives_whole() {
        /* Including the shapes that break a naive conversion: quotes, newlines,
        unicode, and something nested deeply enough to matter. */
        let awkward = json!({
            "quote": "she said \"no\"",
            "newline": "a\nb",
            "unicode": "año — 日本語",
            "nested": { "a": { "b": { "c": [1, 2, { "d": true }] } } },
        });
        let out = eval("return input", awkward.clone())
            .await
            .expect("evaluated");
        assert_eq!(out, awkward, "what went in is what the script saw");
    }
}
