//! The documentation still describes this build.
//!
//! Documentation rots quietly. Nobody notices an endpoint missing from a
//! reference — the reference looks complete, because a reference always looks
//! complete — and the person who notices is a customer who wanted that
//! endpoint and concluded it did not exist.
//!
//! So the three references that can be checked mechanically are checked:
//! every route the router serves appears in `api.md`, every command the binary
//! accepts appears in `cli.md`, and the list of node types `nodes.md` claims
//! are executable is the list the engine actually dispatches. Each reads the
//! source rather than a list somebody maintains — a list maintained by hand is
//! the thing being guarded against.
//!
//! What this cannot check is whether the prose is true. That is what review is
//! for. It can make sure the prose is at least *about* this build.

use std::collections::BTreeSet;

/// Repository paths, from this crate's manifest.
fn repo(path: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    std::fs::read_to_string(format!("{root}/{path}"))
        .unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

fn source(path: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    std::fs::read_to_string(format!("{root}/{path}"))
        .unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

#[test]
fn every_route_is_in_the_api_reference() {
    let router = source("crates/api/src/lib.rs");
    let reference = repo("docs/api.md");

    let served: BTreeSet<String> = router
        .split(".route(")
        .skip(1)
        .filter_map(|rest| {
            let open = rest.find('"')?;
            let close = rest[open + 1..].find('"')?;
            Some(rest[open + 1..open + 1 + close].to_string())
        })
        .filter(|p| p.starts_with("/v1"))
        .collect();

    assert!(served.len() > 30, "the router parsed to {}", served.len());

    let missing: Vec<&String> = served
        .iter()
        .filter(|path| !reference.contains(path.as_str()))
        .collect();

    assert!(
        missing.is_empty(),
        "the api serves these and docs/api.md does not mention them: {missing:#?}\n\
         An endpoint missing from a reference is an endpoint a customer \
         concludes does not exist."
    );

    /* And the other way: a documented path that no longer exists sends
    somebody to a 404 with our name on it. */
    let documented: BTreeSet<String> = reference
        .split('`')
        .filter(|s| s.starts_with("/v1"))
        .map(|s| s.trim().to_string())
        .collect();

    let gone: Vec<&String> = documented
        .iter()
        .filter(|path| !served.contains(*path))
        .collect();

    assert!(
        gone.is_empty(),
        "docs/api.md documents paths this build does not serve: {gone:#?}"
    );
}

#[test]
fn every_command_is_in_the_cli_reference() {
    let main = source("crates/cli/src/main.rs");
    let reference = repo("docs/cli.md");

    /* The subcommands, as clap sees them: a doc comment, then a variant. The
    parser here is crude on purpose — it reads the same lines a person reads,
    so a variant that stops being documented in the code is also caught. */
    let enum_body = main
        .split("enum Command {")
        .nth(1)
        .expect("the command enum")
        .split("\n}")
        .next()
        .expect("its end");

    let commands: BTreeSet<String> = enum_body
        .lines()
        .map(str::trim)
        .filter(|l| {
            l.chars().next().is_some_and(char::is_uppercase)
                && (l.ends_with(" {") || l.ends_with(',') || l.ends_with('}'))
        })
        /* The identifier only. A variant with fields fits on one line once
        `cargo fmt` has been at it — `Diff { from: String, to: String },` —
        and taking the whole line as a name is how this test failed for a
        command that was in fact documented. */
        .filter_map(|l| {
            let name: String = l
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (!name.is_empty()).then(|| name.to_ascii_lowercase())
        })
        .collect();

    assert!(
        commands.len() >= 8,
        "the binary parsed to {commands:?}, which is not a CLI"
    );

    let missing: Vec<&String> = commands
        .iter()
        .filter(|c| !reference.contains(&format!("`{c}`")))
        .collect();

    assert!(
        missing.is_empty(),
        "the cli accepts these and docs/cli.md does not mention them: {missing:#?}"
    );
}

#[test]
fn the_node_reference_does_not_promise_more_than_the_engine_runs() {
    let engine = source("crates/runtime/src/engine.rs");
    let reference = repo("docs/nodes.md");

    /* What `nodes.md` claims, between its markers. The block is there so this
    is one list in one place rather than a scrape of a table's tick marks. */
    let block = reference
        .split("<!-- executable:begin")
        .nth(1)
        .expect("docs/nodes.md has an executable block")
        .split("<!-- executable:end")
        .next()
        .expect("and closes it");

    // The fenced list inside the markers, not the marker's own sentence.
    let claimed: BTreeSet<String> = block
        .split("```")
        .nth(1)
        .expect("the block is fenced")
        .split_whitespace()
        .filter(|w| w.contains('.') || *w == "approval")
        .map(|w| w.trim_end_matches('*').trim_end_matches('.').to_string())
        .collect();

    /* What the engine dispatches: the match arms of `run_pure` and `run_node`,
    which is the only place a node kind becomes something that runs.
    `"model.llm" => call_model(...)`, read as text because the alternative is a
    macro both sides have to remember to use.

    Scoped to `match node.kind` rather than to the whole file. It used to take
    any quoted dotted string before a `=>` anywhere in the engine, which held
    right up until something else in there matched on strings with dots in them
    — and then `run.pause_requested` was reported as an undocumented node type.
    A test that is wrong about what it is reading teaches people to ignore
    it. */
    let mut dispatched: BTreeSet<String> = BTreeSet::new();
    let mut depth = 0usize;
    for line in engine.lines() {
        if depth == 0 {
            if line.contains("match node.kind") {
                depth = 1;
            }
            continue;
        }
        /* Following the braces rather than trusting indentation: an arm's own
        block is nested, and the match ends when its brace closes. */
        depth = depth + line.matches('{').count() - line.matches('}').count().min(depth);
        if depth == 0 {
            continue;
        }
        if let Some((before, _)) = line.split_once("=>")
            && let Some(quoted) = before
                .trim()
                .strip_prefix('"')
                .and_then(|q| q.strip_suffix('"'))
            && (quoted.contains('.') || quoted == "approval")
        {
            dispatched.insert(quoted.to_string());
        }
    }

    // Triggers are dispatched by prefix rather than one arm each.
    if engine.contains(r#"k.starts_with("trigger.")"#) {
        dispatched.insert("trigger".into());
    }

    let overclaimed: Vec<&String> = claimed
        .iter()
        .filter(|kind| !dispatched.contains(*kind))
        .collect();
    assert!(
        overclaimed.is_empty(),
        "docs/nodes.md says these run and the engine does not dispatch them: \
         {overclaimed:#?}\nA reference that promises a node somebody's workflow \
         then fails on is worse than one that omits it."
    );

    let unclaimed: Vec<&String> = dispatched
        .iter()
        .filter(|kind| !claimed.contains(*kind))
        .collect();
    assert!(
        unclaimed.is_empty(),
        "the engine runs these and docs/nodes.md does not say so: {unclaimed:#?}"
    );

    /* And every type in the vocabulary is described somewhere, running or not
    — a definition may name any of them, so a reader meeting one in a file has
    to be able to look it up. */
    let def = source("crates/core/src/def.rs");
    let vocabulary: BTreeSet<String> = def
        .split("KINDS")
        .nth(1)
        .expect("the vocabulary")
        .split("];")
        .next()
        .expect("its end")
        .split('"')
        .filter(|s| s.contains('.') && !s.contains(' '))
        .map(str::to_string)
        .collect();

    assert!(vocabulary.len() > 40, "parsed {} kinds", vocabulary.len());

    let undocumented: Vec<&String> = vocabulary
        .iter()
        .filter(|kind| {
            // A family documented as a family covers its members.
            let family = kind.split('.').next().unwrap_or_default();
            !reference.contains(kind.as_str()) && !reference.contains(&format!("{family}.*"))
        })
        .collect();

    assert!(
        undocumented.is_empty(),
        "these node types are valid in a definition and appear nowhere in \
         docs/nodes.md: {undocumented:#?}"
    );
}

/// The contract still describes this build.
///
/// Written rather than derived, so this is the thing that makes it true: every
/// path the router serves appears in the spec, and every path the spec
/// documents is served. A client generated from a spec that has drifted is a
/// client that fails at runtime against endpoints its author never doubted.
#[test]
fn the_openapi_spec_matches_the_router() {
    let router = source("crates/api/src/lib.rs");
    let spec = repo("packages/openapi.yaml");

    let served: BTreeSet<String> = router
        .split(".route(")
        .skip(1)
        .filter_map(|rest| {
            let open = rest.find('"')?;
            let close = rest[open + 1..].find('"')?;
            Some(rest[open + 1..open + 1 + close].to_string())
        })
        .filter(|p| p.starts_with("/v1"))
        .collect();

    /* Paths in the spec are the keys under `paths:` — two spaces, a slash, and
    a colon at the end of the line. */
    let documented: BTreeSet<String> = spec
        .lines()
        .filter_map(|line| {
            let path = line.strip_prefix("  ")?.strip_suffix(':')?;
            path.starts_with("/v1").then(|| path.to_string())
        })
        .collect();

    let missing: Vec<&String> = served.difference(&documented).collect();
    assert!(
        missing.is_empty(),
        "the api serves these and packages/openapi.yaml does not describe them: \
         {missing:#?}\nA generated client would not know they exist."
    );

    let gone: Vec<&String> = documented.difference(&served).collect();
    assert!(
        gone.is_empty(),
        "the spec describes paths this build does not serve: {gone:#?}\nA \
         generated client would call them and get a 404 with our name on it."
    );

    /* And the spec is the one the binary serves, not a file beside it that
    drifted — the route reads it at compile time from this path. */
    assert!(
        router.contains("packages/openapi.yaml"),
        "the served spec is no longer this file"
    );
}

#[test]
fn the_documentation_links_resolve() {
    /* A reference whose links 404 is a reference somebody stops trusting after
    the second one. Only relative links are checked — the web is not this
    test's problem. */
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

    for page in [
        "docs/quickstart.md",
        "docs/concepts.md",
        "docs/nodes.md",
        "docs/api.md",
        "docs/cli.md",
        "README.md",
    ] {
        let text = repo(page);
        let from = std::path::Path::new(root)
            .join(page)
            .parent()
            .expect("a directory")
            .to_path_buf();

        for link in text.split("](").skip(1).filter_map(|s| s.split(')').next()) {
            if link.starts_with("http") || link.starts_with('#') {
                continue;
            }
            let target = link.split('#').next().unwrap_or(link);
            assert!(
                from.join(target).exists(),
                "{page} links to `{link}`, which is not there"
            );
        }
    }
}

#[test]
fn the_action_installs_every_target_the_release_publishes() {
    /* The official GitHub Action maps a runner to a release archive. Add a
    target to the release workflow and forget the action, and that runner
    fails on a 404 at somebody else's merge; drop a target from the release
    and forget the action, and it fails on a 404 the same way. Neither is
    visible from either file alone, so the two lists are compared. */

    let release = repo(".github/workflows/release.yml");
    let action = repo("actions/setup/action.yml");

    let published: Vec<&str> = release
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- target: "))
        .map(str::trim)
        .collect();

    assert!(
        published.len() >= 3,
        "the release workflow should publish at least the three launch targets, \
         found {published:?} — if this parser stopped matching, fix the parser"
    );

    for target in &published {
        assert!(
            action.contains(target),
            "the release publishes {target} but actions/setup/action.yml never \
             names it, so a runner of that shape has no archive to download"
        );
    }

    /* And the other way: a target the action offers but nothing publishes is
    a promise that 404s. Read the targets out of the runner `case` arms. */
    for line in action.lines() {
        let Some((_, arm)) = line.trim().split_once(") target=") else {
            continue;
        };
        let target = arm.split_whitespace().next().unwrap_or_default();
        assert!(
            published.contains(&target),
            "actions/setup/action.yml installs {target} but the release \
             workflow never builds it — that download is a 404"
        );
    }
}
