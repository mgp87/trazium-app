//! Where this process is allowed to send a request.
//!
//! Every node that reaches outside — a model call, an HTTP action, a webhook
//! delivery — sends it from inside our network, holding a tenant's credential.
//! A definition naming its own destination is the point of half these nodes,
//! and it is also how somebody asks this process to fetch a cloud metadata
//! endpoint, an internal service, or a neighbour's port, and report the answer
//! into a run they can read.
//!
//! So the check lives here rather than beside any one caller: a node added
//! next month gets it by using the same function, and there is no second copy
//! to drift.

use crate::EngineError;

/// Refuse an address that points back inside the network this runs in.
///
/// A definition names where it sends things, and that is deliberate: a
/// customer with their own model gateway is the case BYOK exists for (F-030),
/// and an HTTP action calling a customer's own API is the point of the node. But the engine makes that request from inside
/// our network, holding that tenant's credential — so the same field is a way
/// to ask this process to fetch a cloud metadata endpoint, an internal
/// service, or a neighbour's port, and report what came back into a run the
/// author can read.
///
/// So: no loopback, no private range, no link-local, and no bare hostname
/// without a dot, which is how an internal service is usually named. A
/// deployment that genuinely needs one of those — self-hosted, everything on
/// one network — sets `TRAZIUM_ALLOW_INTERNAL_BASE_URLS=1` and takes the
/// decision knowingly.
///
/// ponytail: literals and obvious names only. A hostname that resolves to a
/// private address passes here and is caught by nothing — the proper fix is a
/// connector that checks the address it actually dialled, which also closes
/// DNS rebinding. That is a bigger change than this one and belongs with the
/// security pass, not smuggled in beside it.
pub fn reachable(base: &str) -> Result<(), EngineError> {
    if std::env::var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS").is_ok() {
        return Ok(());
    }

    let refuse = |why: &str| {
        Err(EngineError::Unrunnable(format!(
            "`{base}` is not somewhere this can call: {why}. A model has to \
             live at a public address, or the deployment has to say otherwise."
        )))
    };

    let Some(after_scheme) = base.split("://").nth(1) else {
        return refuse("no scheme");
    };
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        // Strip credentials and port: `user:pass@host:443`.
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();

    if host.is_empty() {
        return refuse("no host");
    }
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".internal") {
        return refuse("it names this machine or an internal name");
    }

    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        let private = match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    // 100.64/10, which is where a cloud puts its own things.
                    || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
            }
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    // fc00::/7 unique-local and fe80::/10 link-local.
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if private {
            return refuse("it is an address inside this network");
        }
        return Ok(());
    }

    /* A name with no dot is a container, a service alias, or a search-domain
    lookup — never a provider on the internet. */
    if !host.contains('.') {
        return refuse("a hostname with no domain is an internal name");
    }
    Ok(())
}

#[cfg(test)]
mod reachability {
    use super::reachable;

    /* The environment is process-wide, so these serialise behind a lock like
    every other env-touching test in this workspace. */
    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_model_has_to_live_somewhere_public() {
        let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::remove_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS") };

        for allowed in [
            "https://api.anthropic.com",
            "https://api.openai.com/v1",
            "https://gateway.acme.example:8443/anthropic",
            "https://user:pass@gateway.acme.example/v1",
        ] {
            assert!(reachable(allowed).is_ok(), "{allowed} is a provider");
        }

        /* Every one of these is a way to ask this process to fetch something
        inside the network it runs in, and report the answer into a run the
        author can read. */
        for refused in [
            "http://localhost:11434",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.5",
            "http://192.168.1.1",
            "http://172.16.0.9",
            "http://100.100.100.200",
            "http://[fd00::1]",
            "http://[fe80::1]",
            "http://postgres:5432",
            "http://api.internal/v1",
            "http://0.0.0.0",
            "not-a-url",
        ] {
            let err = reachable(refused).expect_err("{refused} must be refused");
            let said = err.to_string();
            assert!(
                said.contains(refused),
                "the refusal names what was asked for: {said}"
            );
        }
    }

    #[test]
    fn a_deployment_can_say_otherwise() {
        let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::set_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS", "1") };

        /* Self-hosted, everything on one network, the model next door. The
        decision is the deployment's to take, and taking it is explicit. */
        assert!(reachable("http://ollama:11434").is_ok());
        assert!(reachable("http://127.0.0.1:8080").is_ok());

        unsafe { std::env::remove_var("TRAZIUM_ALLOW_INTERNAL_BASE_URLS") };
    }
}
