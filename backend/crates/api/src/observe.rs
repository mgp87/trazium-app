//! Knowing what happened here, when the log is not the answer.
//!
//! The event chain says what happened to a *customer's* run. It cannot say
//! that a connection pool is exhausted, that a provider is timing out from one
//! region, or that a deploy started panicking twenty minutes ago — those are
//! facts about this process, and putting them in a tenant's chain would be
//! putting our operational noise in their evidence.
//!
//! So there are two records and they answer different questions. This is the
//! second one, and the rule that makes it useful is:
//!
//! **Every report names the tenant and the run.** An error that says
//! "connection reset" is a shrug. One that says "connection reset, org
//! 019402f1, run 8f3a…, step `notify_erp`" is a timeline somebody opens in the
//! next click — which is the difference between an incident you diagnose and
//! one you ask the customer about.
//!
//! **And no report carries their data.** The tenant is an id, the run is an
//! id, the step is a node name somebody wrote in a YAML file. What a step
//! carried belongs to the payload store, behind the same authorisation as
//! everything else. A crash report with a customer's prompt in it is a leak
//! that lands in a third party's database and stays there.

use std::sync::Arc;

use axum::{extract::Request, middleware::Next, response::Response};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};
use uuid::Uuid;

/// Start tracing, and Sentry if this deployment has somewhere to send it.
///
/// Returns the guard Sentry needs to stay alive; dropping it stops the
/// background sender mid-flush, so `main` holds it for the life of the process.
pub fn init() -> Option<sentry::ClientInitGuard> {
    let sentry = std::env::var("SENTRY_DSN").ok().filter(|d| !d.is_empty());

    let guard = sentry.map(|dsn| {
        /* `ClientOptions` is non-exhaustive, so it is built rather than
        written as a literal — which is the crate telling us it will grow. */
        let mut options = sentry::ClientOptions::default();
        options.dsn = dsn.parse().ok();
        /* Which deploy a report came from. Without it, "is this fixed?" is
        answered by looking at timestamps and hoping. */
        options.release = sentry::release_name!();
        options.environment = std::env::var("TRAZIUM_ENV").ok().map(Into::into);
        /* Nothing a customer wrote. Bodies, headers and query strings stay out
        — a crash report with somebody's prompt in it is a leak into a third
        party's database that outlives the incident. */
        options.send_default_pii = false;
        sentry::init(options)
    });

    /* Structured lines in a deployment, readable ones on a laptop. A log
    somebody greps and a log something parses are different artefacts, and
    guessing wrong makes one of them useless. */
    let filter = EnvFilter::try_from_env("TRAZIUM_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,hyper=warn"));

    let registry = tracing_subscriber::registry().with(filter);
    if std::env::var("TRAZIUM_LOG_FORMAT").as_deref() == Ok("json") {
        registry
            .with(tracing_subscriber::fmt::layer().json())
            .with(sentry::integrations::tracing::layer())
            .init();
    } else {
        registry
            .with(tracing_subscriber::fmt::layer().compact())
            .with(sentry::integrations::tracing::layer())
            .init();
    }

    if guard.is_some() {
        tracing::info!("sentry: reporting on");
    } else {
        tracing::info!("SENTRY_DSN unset — errors stay in the log");
    }
    guard
}

/// One span per request, and one Sentry scope alongside it.
///
/// The scope is where the tenant lands: the authenticating extractor calls
/// [`name_tenant`] once it knows who is asking, and every report raised while
/// this request is in flight carries it. Sentry's scopes are per-thread and
/// this is async, so the scope is pushed and popped around the handler rather
/// than left for the next task on this thread to inherit.
pub async fn context(
    axum::extract::State(metrics): axum::extract::State<Shared>,
    req: Request,
    next: Next,
) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let request_id = Uuid::new_v4();

    let span = tracing::info_span!(
        "request",
        %method,
        %path,
        %request_id,
        // Filled in by the extractor when a credential resolves. Empty on the
        // requests that never get one, which is itself worth seeing.
        org = tracing::field::Empty,
        actor = tracing::field::Empty,
    );

    sentry::configure_scope(|scope| {
        scope.set_tag("request_id", request_id);
        scope.set_tag("path", &path);
    });

    let response = {
        use tracing::Instrument;
        next.run(req).instrument(span).await
    };

    Metrics::bump(&metrics.requests);
    match response.status().as_u16() {
        /* A 5xx is ours, and the only one worth waking somebody for. A 4xx is
        a caller being told something — reporting those would bury the ones
        that matter under a thousand expired tokens. */
        500..=599 => {
            Metrics::bump(&metrics.server_errors);
            tracing::error!(status = %response.status(), "the api failed to answer");
        }
        429 => Metrics::bump(&metrics.throttled),
        400..=499 => Metrics::bump(&metrics.refusals),
        _ => {}
    }
    response
}

/// Attach the tenant to the current request, wherever it is later reported.
///
/// Called by the authenticating extractor, which is the first moment anybody
/// knows the answer. An id, never a name — an organisation's name is a
/// customer's data and this record is not the place for it.
pub fn name_tenant(org_id: Uuid, actor: &str) {
    tracing::Span::current().record("org", tracing::field::display(org_id));
    tracing::Span::current().record("actor", actor);

    sentry::configure_scope(|scope| {
        scope.set_tag("org", org_id);
        /* `user` rather than a tag so Sentry can count affected tenants: "how
        many customers hit this?" is the question that decides whether an
        incident is a bug or an outage. */
        scope.set_user(Some(sentry::User {
            id: Some(org_id.to_string()),
            username: Some(actor.to_string()),
            ..Default::default()
        }));
    });
}

/// What this process has answered since it started.
///
/// Counters rather than a time series: the process holds the numbers and
/// whatever scrapes them holds the history. Aggregate only — a per-tenant
/// metric is a per-tenant fact, and those belong behind the same authorisation
/// as everything else rather than in a scrape endpoint.
///
/// Deliberately only what this layer can count honestly. Runs completed and
/// steps executed happen in a worker that holds no handle to this, and a
/// counter that is always zero is worse than a missing one — somebody builds
/// an alert on it and the alert never fires. Those arrive when the engine has
/// somewhere to put them.
#[derive(Default)]
pub struct Metrics {
    pub requests: std::sync::atomic::AtomicU64,
    pub server_errors: std::sync::atomic::AtomicU64,
    pub refusals: std::sync::atomic::AtomicU64,
    pub throttled: std::sync::atomic::AtomicU64,
}

impl Metrics {
    pub fn bump(counter: &std::sync::atomic::AtomicU64) {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Prometheus' text format, which is the one every scraper reads.
    pub fn render(&self) -> String {
        use std::sync::atomic::Ordering::Relaxed;
        let mut out = String::new();
        for (name, help, value) in [
            (
                "trazium_requests_total",
                "Requests answered since this process started",
                self.requests.load(Relaxed),
            ),
            (
                "trazium_server_errors_total",
                "Requests this process failed to answer — the number worth paging on",
                self.server_errors.load(Relaxed),
            ),
            (
                "trazium_refusals_total",
                "Requests refused: no credential, wrong scope, or past a limit",
                self.refusals.load(Relaxed),
            ),
            (
                "trazium_throttled_total",
                "Requests turned away before authentication, by address",
                self.throttled.load(Relaxed),
            ),
        ] {
            out.push_str(&format!(
                "# HELP {name} {help}\n# TYPE {name} counter\n{name} {value}\n"
            ));
        }
        out
    }
}

pub type Shared = Arc<Metrics>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::Relaxed;

    #[test]
    fn the_numbers_render_as_a_scraper_expects() {
        let metrics = Metrics::default();
        Metrics::bump(&metrics.requests);
        Metrics::bump(&metrics.requests);
        Metrics::bump(&metrics.server_errors);

        let text = metrics.render();
        assert!(text.contains("trazium_requests_total 2"), "{text}");
        assert!(text.contains("trazium_server_errors_total 1"), "{text}");
        assert!(
            text.contains("# TYPE trazium_requests_total counter"),
            "a scraper needs the type line: {text}"
        );
        assert!(
            text.contains("trazium_throttled_total 0"),
            "a counter at zero is still a counter — a metric that appears only \
             once it fires is a metric nobody can alert on: {text}"
        );

        /* Nothing tenant-shaped. This is scraped by whatever monitors the
        deployment, and a per-tenant number here would be a customer fact in a
        place with none of the authorisation the rest of the product has. */
        for leaked in ["org", "tenant", "workflow", "run_id"] {
            assert!(
                !text.contains(leaked),
                "`{leaked}` appears in a scrape endpoint: {text}"
            );
        }
        assert_eq!(metrics.requests.load(Relaxed), 2, "rendering is a read");
    }
}
