//! `trazium` — the versioning cycle from a terminal.
//!
//! Everything here goes through `/v1` with a token, exactly as a customer's
//! pipeline does. There is no privileged path: the CLI is a client, and if a
//! command works here it works from `curl`.
//!
//! The commands are the GitOps loop and nothing else — `validate`, `push`,
//! `promote`, `verify` — because the loop is what has to work on day one. The
//! rest (`runs --watch`, `logs`, `diff`, completions) is F-080.
//!
//! Exit codes are the contract with CI:
//!
//!   0  what was asked for happened
//!   1  it did not — a file that will not validate, a rejected request, a run
//!      whose chain diverges
//!
//! `verify` returns the report's own exit code, so `trazium verify $RUN` in a
//! pipeline is a gate without anything to parse.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use trazium_core::def::Definition;

pub mod suite;
pub mod tui;

/// Where the token lives. `~/.trazium/config.json`, or wherever `TRAZIUM_HOME`
/// says — which is how the tests get their own, and how a CI job gets a
/// throwaway one that dies with the container.
pub fn config_dir() -> PathBuf {
    if let Ok(home) = std::env::var("TRAZIUM_HOME") {
        return PathBuf::from(home);
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".trazium")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub api: String,
    pub token: String,
}

impl Config {
    fn path() -> PathBuf {
        config_dir().join("config.json")
    }

    /// The environment wins over the file: a pipeline sets `TRAZIUM_TOKEN` from
    /// its secret store and never writes a credential to a disk it shares.
    pub fn load() -> Result<Self> {
        let file: Option<Self> = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok());

        let api = std::env::var("TRAZIUM_API")
            .ok()
            .or_else(|| file.as_ref().map(|c| c.api.clone()))
            .unwrap_or_else(|| "https://api.trazium.com".into());

        let token = std::env::var("TRAZIUM_TOKEN")
            .ok()
            .or_else(|| file.as_ref().map(|c| c.token.clone()))
            .ok_or_else(|| anyhow!("no token — run `trazium login` or set TRAZIUM_TOKEN"))?;

        Ok(Self { api, token })
    }

    pub fn save(&self) -> Result<()> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = Self::path();
        std::fs::write(&path, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))?;

        /* The file holds a bearer token. On a shared machine, mode 600 is the
        difference between a credential and a published one. */
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .with_context(|| format!("locking down {}", path.display()))?;
        }
        Ok(())
    }
}

/// A thin client over `/v1`. Nothing clever: the api is the interface, and a
/// clever client is a second place for the contract to live.
pub struct Client {
    config: Config,
    http: reqwest::Client,
}

impl Client {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            http: reqwest::Client::new(),
        }
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<(&'static str, String)>,
    ) -> Result<serde_json::Value> {
        let url = format!("{}{path}", self.config.api.trim_end_matches('/'));
        let mut req = self
            .http
            .request(method, &url)
            .bearer_auth(&self.config.token);
        if let Some((content_type, body)) = body {
            req = req
                .header(reqwest::header::CONTENT_TYPE, content_type)
                .body(body);
        }

        let res = req.send().await.with_context(|| format!("calling {url}"))?;
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        let parsed: serde_json::Value =
            serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);

        if status.is_success() {
            return Ok(parsed);
        }

        /* The api's error body is `{code, message}` — show the message, which
        is the sentence written for a person, and fall back to the status
        when something else answered (a proxy, a wrong URL). */
        let message = parsed
            .get("message")
            .and_then(|m| m.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{status}"));
        bail!("{message}")
    }

    pub async fn me(&self) -> Result<serde_json::Value> {
        self.send(reqwest::Method::GET, "/v1/me", None).await
    }

    pub async fn push(&self, source: &str) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::POST,
            "/v1/definitions",
            Some(("application/yaml", source.to_string())),
        )
        .await
    }

    pub async fn promote(
        &self,
        workflow: &str,
        env: &str,
        def_hash: &str,
    ) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::PUT,
            &format!("/v1/workflows/{workflow}/refs/{env}"),
            Some((
                "application/json",
                serde_json::json!({ "defHash": def_hash }).to_string(),
            )),
        )
        .await
    }

    pub async fn bind_policy(
        &self,
        workflow: &str,
        env: &str,
        policy_hash: &str,
    ) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::PUT,
            &format!("/v1/workflows/{workflow}/policies/{env}"),
            Some((
                "application/json",
                serde_json::json!({ "policyHash": policy_hash }).to_string(),
            )),
        )
        .await
    }

    pub async fn environments(&self) -> Result<Vec<serde_json::Value>> {
        Ok(self
            .send(reqwest::Method::GET, "/v1/environments", None)
            .await?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    pub async fn refs(&self) -> Result<Vec<serde_json::Value>> {
        Ok(self
            .send(reqwest::Method::GET, "/v1/refs", None)
            .await?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// One stored version, by hash.
    pub async fn definition(&self, hash: &str) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::GET,
            &format!("/v1/definitions/{hash}"),
            None,
        )
        .await
    }

    pub async fn definitions(&self) -> Result<Vec<serde_json::Value>> {
        Ok(self
            .send(reqwest::Method::GET, "/v1/definitions", None)
            .await?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// The organisation's control-plane chain: the promotion history, derived
    /// from the org id rather than looked up, exactly as the server derives it.
    async fn control(&self) -> Result<uuid::Uuid> {
        let me = self.me().await?;
        let org: uuid::Uuid = me["org"]["id"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| anyhow!("the api did not name an organisation"))?;
        Ok(trazium_core::event::control_run(org))
    }

    pub async fn control_history(&self) -> Result<Vec<serde_json::Value>> {
        let run = self.control().await?;
        let page = self
            .send(
                reqwest::Method::GET,
                &format!("/v1/runs/{run}/events?limit=200"),
                None,
            )
            .await
            // A tenant that has never promoted anything has no chain, and that
            // is an empty history rather than a failure.
            .unwrap_or(serde_json::Value::Null);
        Ok(page["events"].as_array().cloned().unwrap_or_default())
    }

    pub async fn verify_control(&self) -> Result<serde_json::Value> {
        let run = self.control().await?;
        self.verify(&run.to_string()).await
    }

    pub async fn set_secret(&self, name: &str, env: &str, value: &str) -> Result<()> {
        self.send(
            reqwest::Method::PUT,
            &format!("/v1/secrets/{name}"),
            Some((
                "application/json",
                serde_json::json!({ "env": env, "value": value }).to_string(),
            )),
        )
        .await?;
        Ok(())
    }

    pub async fn slots(&self) -> Result<serde_json::Value> {
        self.send(reqwest::Method::GET, "/v1/usage/slots", None)
            .await
    }

    /// Pause, resume or stop a run, and say what it became.
    ///
    /// One method for the three because they differ only in the verb — and a
    /// reason, which the API requires for the two that stop work. An
    /// intervention nobody explained is not evidence a year later.
    pub async fn intervene(&self, run: &str, what: &str, reason: &str) -> Result<String> {
        let answer = self
            .send(
                reqwest::Method::POST,
                &format!("/v1/runs/{run}/{what}"),
                Some((
                    "application/json",
                    serde_json::json!({ "reason": reason }).to_string(),
                )),
            )
            .await?;
        Ok(format!(
            "{run}  {}",
            answer
                .get("state")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
        ))
    }

    pub async fn engage(
        &self,
        scope: &str,
        target: Option<&str>,
        reason: &str,
    ) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::POST,
            "/v1/killswitch",
            Some((
                "application/json",
                serde_json::json!({ "scope": scope, "target": target, "reason": reason })
                    .to_string(),
            )),
        )
        .await
    }

    pub async fn disarm(
        &self,
        switch: &str,
        token: Option<&str>,
        reason: &str,
    ) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::POST,
            &format!("/v1/killswitch/{switch}/disarm"),
            Some((
                "application/json",
                serde_json::json!({ "token": token, "reason": reason }).to_string(),
            )),
        )
        .await
    }

    pub async fn switches(&self) -> Result<Vec<serde_json::Value>> {
        Ok(self
            .send(reqwest::Method::GET, "/v1/killswitch", None)
            .await?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// A run's evidence, as bytes.
    ///
    /// Not JSON, so it does not go through `send` — the whole point of this
    /// endpoint is that what comes back is a file rather than an object.
    pub async fn export(&self, run: &str, bundle: bool) -> Result<Vec<u8>> {
        let query = if bundle { "?format=bundle" } else { "" };
        let url = format!(
            "{}/v1/runs/{run}/export{query}",
            self.config.api.trim_end_matches('/')
        );
        let response = self
            .http
            .get(&url)
            .bearer_auth(&self.config.token)
            .send()
            .await?;

        let status = response.status();
        let bytes = response.bytes().await?;
        if !status.is_success() {
            anyhow::bail!(
                "{status}: {}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(200)
                    .collect::<String>()
            );
        }
        Ok(bytes.to_vec())
    }

    pub async fn cassettes(&self, workflow: Option<&str>) -> Result<Vec<serde_json::Value>> {
        let path = match workflow {
            Some(w) => format!("/v1/cassettes?workflow={w}"),
            None => "/v1/cassettes".into(),
        };
        Ok(self
            .send(reqwest::Method::GET, &path, None)
            .await?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    pub async fn start_test(
        &self,
        workflow: &str,
        cassette: Option<&str>,
        policy: &str,
        faults: &std::collections::BTreeMap<String, String>,
    ) -> Result<serde_json::Value> {
        self.start_test_input(workflow, cassette, policy, faults, &serde_json::Value::Null)
            .await
    }

    pub async fn start_test_input(
        &self,
        workflow: &str,
        cassette: Option<&str>,
        policy: &str,
        faults: &std::collections::BTreeMap<String, String>,
        input: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let mut body = serde_json::json!({ "workflow": workflow });
        if !input.is_null() {
            body["input"] = input.clone();
        }
        if let Some(cassette) = cassette {
            body["mode"] = "cassette".into();
            body["cassetteId"] = cassette.into();
            body["driftPolicy"] = policy.into();
        }
        if !faults.is_empty() {
            body["faults"] = serde_json::to_value(faults).unwrap_or_default();
        }
        self.send(
            reqwest::Method::POST,
            "/v1/runs",
            Some(("application/json", body.to_string())),
        )
        .await
    }

    pub async fn run(&self, id: &str) -> Result<serde_json::Value> {
        self.send(reqwest::Method::GET, &format!("/v1/runs/{id}"), None)
            .await
    }

    pub async fn runs(&self, filter: &str) -> Result<Vec<serde_json::Value>> {
        Ok(self
            .send(reqwest::Method::GET, &format!("/v1/runs{filter}"), None)
            .await?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }

    /// A run's chain, following the cursor to the end.
    ///
    /// A timeline that stopped at the first page would be a timeline that lies
    /// about the log, and the page it stopped on is the one before the failure
    /// as often as not.
    pub async fn events(&self, run: &str) -> Result<Vec<serde_json::Value>> {
        let mut out = Vec::new();
        let mut after = 0_i64;
        loop {
            let page = self
                .send(
                    reqwest::Method::GET,
                    &format!("/v1/runs/{run}/events?after={after}&limit=500"),
                    None,
                )
                .await?;
            out.extend(page["events"].as_array().cloned().unwrap_or_default());
            match page["nextAfter"].as_i64() {
                Some(next) => after = next,
                None => break,
            }
        }
        Ok(out)
    }

    pub async fn replay(&self, run: &str, from_seq: i64) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::POST,
            &format!("/v1/runs/{run}/replay"),
            Some((
                "application/json",
                serde_json::json!({ "fromSeq": from_seq }).to_string(),
            )),
        )
        .await
    }

    pub async fn verify(&self, run: &str) -> Result<serde_json::Value> {
        self.send(
            reqwest::Method::POST,
            &format!("/v1/runs/{run}/verify"),
            None,
        )
        .await
    }
}

/* ------------------------------------------------------------- commands */

/// `trazium login` — store the token, and prove it works before saying so.
pub async fn login(api: String, token: String) -> Result<String> {
    let config = Config { api, token };
    let who = Client::new(config.clone())
        .me()
        .await
        .context("that token was not accepted")?;
    config.save()?;

    Ok(format!(
        "logged in to {} as {}",
        config.api,
        who["org"]["name"].as_str().unwrap_or("an organisation")
    ))
}

/// `trazium validate` — the pre-push hook. No network, no token, no account:
/// the same parser and the same rules the server applies, run against files on
/// disk, so a broken definition fails in the editor rather than in the pipeline.
pub fn validate(paths: &[PathBuf]) -> Result<Vec<String>> {
    if paths.is_empty() {
        bail!("nothing to validate");
    }

    let mut lines = Vec::new();
    let mut failed = 0;
    for path in paths {
        match read_definition(path) {
            Ok(def) => lines.push(format!(
                "ok    {}  {}  {}",
                path.display(),
                def.hash().map_err(|e| anyhow!("{e}"))?,
                def.name
            )),
            Err(e) => {
                failed += 1;
                lines.push(format!("FAIL  {}  {e}", path.display()));
            }
        }
    }

    if failed > 0 {
        // The lines are the report; the error is the exit code.
        for line in &lines {
            println!("{line}");
        }
        bail!("{failed} of {} definitions did not validate", paths.len());
    }
    Ok(lines)
}

/// `trazium push` — every file, or none of them.
///
/// Each file is validated locally first: a set of definitions where the third
/// is broken should not leave two of them pushed and a pipeline to reason
/// about. Pushing an unchanged file is a no-op the server already handles.
pub async fn push(client: &Client, paths: &[PathBuf]) -> Result<Vec<String>> {
    if paths.is_empty() {
        bail!("nothing to push");
    }

    let mut sources = Vec::new();
    for path in paths {
        let def = read_definition(path)?;
        let source = std::fs::read_to_string(path)?;
        sources.push((path.clone(), def, source));
    }

    let mut lines = Vec::new();
    for (path, def, source) in sources {
        let stored = client.push(&source).await?;
        let hash = stored["defHash"].as_str().unwrap_or_default();

        /* The server hashes what it parsed; the CLI hashed the same file
        before sending it. They must agree, and if they ever do not, the
        customer hears it here rather than discovering two versions of one
        definition in their history. */
        let local = def.hash().map_err(|e| anyhow!("{e}"))?;
        if local != hash {
            bail!(
                "{}: the server stored {hash}, this build hashes the same file as {local} — \
                 do not trust either until the versions of the CLI and the api match",
                path.display()
            );
        }
        lines.push(format!("{hash}  {}  {}", def.name, path.display()));
    }
    Ok(lines)
}

/// `trazium promote` — point an environment at a version.
///
/// `what` is a hash or a path: a pipeline that just pushed a file should not
/// have to scrape the hash out of the previous command's output.
pub async fn promote(client: &Client, workflow: &str, env: &str, what: &str) -> Result<String> {
    let def_hash = if is_hash(what) {
        what.to_string()
    } else {
        read_definition(Path::new(what))?
            .hash()
            .map_err(|e| anyhow!("{e}"))?
    };

    let moved = client.promote(workflow, env, &def_hash).await?;
    let from = moved["previousHash"]
        .as_str()
        .map(short)
        .unwrap_or_else(|| "nothing".into());

    Ok(format!(
        "{workflow} @ {env}: {from} -> {}",
        short(moved["hash"].as_str().unwrap_or(&def_hash))
    ))
}

/// Point a workflow at a policy. A hash, or a path to the policy file.
pub async fn bind_policy(client: &Client, workflow: &str, env: &str, what: &str) -> Result<String> {
    let policy_hash = if is_hash(what) {
        what.to_string()
    } else {
        let source =
            std::fs::read_to_string(Path::new(what)).with_context(|| format!("reading {what}"))?;
        trazium_core::policy::Policy::parse(&source)
            .map_err(|e| anyhow!("{e}"))?
            .hash()
            .map_err(|e| anyhow!("{e}"))?
    };

    let bound = client.bind_policy(workflow, env, &policy_hash).await?;
    let from = bound["previousHash"]
        .as_str()
        .map(short)
        .unwrap_or_else(|| "nothing".into());
    Ok(format!(
        "{workflow} @ {env} policy: {from} -> {}",
        short(bound["policyHash"].as_str().unwrap_or(&policy_hash))
    ))
}

/// `trazium secrets set` — the value comes from stdin.
///
/// From stdin because that is what a pipeline can do without writing a secret
/// into a command line, where it lands in shell history and in every process
/// listing on the machine:
///
/// ```text
/// echo "$SLACK_TOKEN" | trazium secrets set slack_token --env prod
/// ```
pub async fn set_secret(client: &Client, name: &str, env: &str) -> Result<String> {
    use std::io::Read as _;

    let mut value = String::new();
    std::io::stdin()
        .read_to_string(&mut value)
        .context("reading the value from stdin")?;
    let value = value.trim_end_matches(['\n', '\r']);
    if value.is_empty() {
        bail!("nothing on stdin — pipe the value in");
    }

    client.set_secret(name, env, value).await?;
    // Never the value, not even a hint of it: this line ends up in a CI log.
    Ok(format!("{name} set in {env}"))
}

/// `trazium runs` — what has executed, newest first.
pub async fn runs(
    client: &Client,
    workflow: Option<&str>,
    state: Option<&str>,
) -> Result<Vec<String>> {
    let mut filter = String::new();
    for (key, value) in [("workflow", workflow), ("state", state)] {
        if let Some(value) = value {
            filter.push(if filter.is_empty() { '?' } else { '&' });
            filter.push_str(&format!("{key}={value}"));
        }
    }

    Ok(client
        .runs(&filter)
        .await?
        .iter()
        .map(|r| {
            format!(
                "{}  {:<10} {:<18} {:<8} {:>7}  {}",
                r["id"].as_str().unwrap_or_default(),
                r["state"].as_str().unwrap_or_default(),
                r["workflow"].as_str().unwrap_or_default(),
                r["env"].as_str().unwrap_or_default(),
                r["durationMs"]
                    .as_i64()
                    .map(|ms| format!("{ms}ms"))
                    .unwrap_or_else(|| "—".into()),
                short(r["defHash"].as_str().unwrap_or_default()),
            )
        })
        .collect())
}

/// `trazium diff` — what changed between two versions.
///
/// Between two definitions, not two files: the arguments are hashes or paths,
/// and either way what is compared is the canonical form. Two files that
/// differ only in whitespace or key order are the same version, and a diff
/// that showed them as different would be a diff about typing rather than
/// about meaning.
pub async fn diff(from: &str, to: &str) -> Result<Vec<String>> {
    /* Two files need no account, exactly like `validate` — the canonical form
    is computed here and comparing two things on disk is nobody else's
    business. A stored version is the only reason to reach for a token, so it
    is the only case that asks for one. */
    let client = (is_hash(from) || is_hash(to))
        .then(Config::load)
        .transpose()?
        .map(Client::new);

    let left = resolve(client.as_ref(), from).await?;
    let right = resolve(client.as_ref(), to).await?;

    if left.hash().map_err(|e| anyhow!("{e}"))? == right.hash().map_err(|e| anyhow!("{e}"))? {
        return Ok(vec!["identical — same canonical form, same version".into()]);
    }

    let mut lines = Vec::new();
    let by_id = |d: &Definition| -> std::collections::BTreeMap<String, trazium_core::def::Node> {
        d.nodes.iter().map(|n| (n.id.clone(), n.clone())).collect()
    };
    let (before, after) = (by_id(&left), by_id(&right));

    for (id, node) in &after {
        match before.get(id) {
            None => lines.push(format!("+ node  {id}  ({})", node.kind)),
            Some(was) if was.kind != node.kind => {
                lines.push(format!("~ node  {id}  {} -> {}", was.kind, node.kind));
            }
            Some(was) if was.config != node.config || was.position != node.position => {
                /* Which settings moved, rather than the whole config twice. A
                diff that reprints an unchanged prompt is a diff nobody reads
                to the end. */
                for key in was
                    .config
                    .keys()
                    .chain(node.config.keys())
                    .collect::<std::collections::BTreeSet<_>>()
                {
                    let (old, new) = (was.config.get(key), node.config.get(key));
                    if old != new {
                        lines.push(format!(
                            "~ {id}.{key}  {} -> {}",
                            summarise(old),
                            summarise(new)
                        ));
                    }
                }

                /* Position is part of the definition, so moving a node is a
                new version. Named without its coordinates and after the
                settings: autolayout moves every node at once, and a real
                change buried under a wall of numbers is a real change nobody
                read. Before this, dragging one node produced a new hash and a
                diff that said it could not name the change. */
                match (was.position, node.position) {
                    (Some(_), Some(_)) => lines.push(format!("~ node  {id}  moved")),
                    /* Placed and unplaced are not two coordinates, they are
                    two different statements — one file says where this node
                    goes and the other leaves it to the canvas. Calling either
                    "moved" would describe a change in kind as a change in
                    degree. */
                    (None, Some(_)) => lines.push(format!("~ node  {id}  given a position")),
                    (Some(_), None) => lines.push(format!("~ node  {id}  position dropped")),
                    (None, None) => {}
                }
            }
            Some(_) => {}
        }
    }
    for id in before.keys() {
        if !after.contains_key(id) {
            lines.push(format!("- node  {id}"));
        }
    }

    let edges = |d: &Definition| -> std::collections::BTreeSet<String> {
        d.edges
            .iter()
            .map(|e| match &e.when {
                Some(when) => format!("{} -> {} [{when}]", e.from, e.to),
                None => format!("{} -> {}", e.from, e.to),
            })
            .collect()
    };
    let (was, now) = (edges(&left), edges(&right));
    for edge in now.difference(&was) {
        lines.push(format!("+ edge  {edge}"));
    }
    for edge in was.difference(&now) {
        lines.push(format!("- edge  {edge}"));
    }

    if lines.is_empty() {
        /* Different hashes with nothing above means something changed that
        this does not know how to describe — a version field, a name. Saying
        so is better than printing nothing and implying equality. */
        lines.push("the versions differ in something this diff does not name yet".into());
    }
    Ok(lines)
}

/// A hash or a path, as a definition.
async fn resolve(client: Option<&Client>, what: &str) -> Result<Definition> {
    if is_hash(what) {
        let client = client.ok_or_else(|| anyhow!("a stored version needs an account"))?;
        let stored = client.definition(what).await?;
        let content = stored
            .get("content")
            .ok_or_else(|| anyhow!("{what} has no content"))?;
        return serde_json::from_value(content.clone())
            .map_err(|e| anyhow!("{what} is not a definition this build understands: {e}"));
    }
    read_definition(Path::new(what))
}

/// A value, short enough for one line of a diff.
fn summarise(value: Option<&serde_json::Value>) -> String {
    match value {
        None => "—".into(),
        Some(serde_json::Value::String(s)) if s.chars().count() > 40 => {
            format!("\"{}…\"", s.chars().take(40).collect::<String>())
        }
        Some(v) => {
            let text = v.to_string();
            if text.chars().count() > 40 {
                format!("{}…", text.chars().take(40).collect::<String>())
            } else {
                text
            }
        }
    }
}

/// `trazium logs` — a run as steps, in the order the chain records them.
///
/// The same fold the timeline screen does, printed. Events are grouped into
/// the step that owns them, so a failure and the model call that led to it sit
/// under one heading rather than scattered through two hundred lines. A step
/// heading carries what a person actually arrives asking: how long it took,
/// what it spent, and whether it finished.
///
/// Grouping is by consecutive events of the same node, so a step that ran
/// twice — an agent looping, a run resumed — prints twice, where it happened.
pub async fn logs(client: &Client, run: &str) -> Result<Vec<String>> {
    let events = client.events(run).await?;
    let mut lines = Vec::new();
    let mut group: Vec<serde_json::Value> = Vec::new();

    for event in events {
        let same = group
            .first()
            .is_some_and(|first| first["node"] == event["node"]);
        if !same && !group.is_empty() {
            lines.extend(step_lines(&group));
            group.clear();
        }
        group.push(event);
    }
    if !group.is_empty() {
        lines.extend(step_lines(&group));
    }

    if lines.is_empty() {
        lines.push(format!("run {run} has no events"));
    }
    Ok(lines)
}

/// One step: a heading, then the events it folds.
fn step_lines(group: &[serde_json::Value]) -> Vec<String> {
    let types: Vec<&str> = group
        .iter()
        .map(|e| e["type"].as_str().unwrap_or_default())
        .collect();
    let done = types.contains(&"step.completed");
    let broke = types.contains(&"step.failed") || types.contains(&"run.failed");

    /* A step still running has a start and no end; printing the time so far
    would be a number that changes meaning the moment it finishes. */
    let elapsed = (done || broke)
        .then(|| {
            let at = |e: &serde_json::Value| {
                DateTime::parse_from_rfc3339(e["createdAt"].as_str().unwrap_or_default()).ok()
            };
            let (first, last) = (at(group.first()?)?, at(group.last()?)?);
            Some((last - first).num_milliseconds())
        })
        .flatten();

    let tokens: i64 = group
        .iter()
        .filter(|e| e["type"] == "llm.called")
        .map(|e| {
            e["payload"]["input_tokens"].as_i64().unwrap_or(0)
                + e["payload"]["output_tokens"].as_i64().unwrap_or(0)
        })
        .sum();

    let mut lines = vec![format!(
        "{}  {:<20} {:>9}{}",
        if broke {
            "FAIL"
        } else if done {
            "ok  "
        } else {
            "····"
        },
        group[0]["node"].as_str().unwrap_or("run"),
        elapsed
            .map(|ms| format!("{ms}ms"))
            .unwrap_or_else(|| "—".into()),
        if tokens > 0 {
            format!("  {tokens} tok")
        } else {
            String::new()
        },
    )];

    for event in group {
        let error = event["payload"]["error"].as_str();
        lines.push(format!(
            "      {:>6}  {:<18} {}",
            event["seq"].as_i64().unwrap_or_default(),
            event["type"].as_str().unwrap_or_default(),
            /* The failure's own sentence, where there is one — that is the
            line somebody ran this command to read. */
            error.unwrap_or(event["actor"].as_str().unwrap_or_default()),
        ));
    }
    lines
}

/// `trazium replay` — the same run again, from the step that broke.
///
/// The seq comes from `trazium logs`, which prints one per line: a person reads
/// the failure, and the number is on the line above it.
pub async fn replay(client: &Client, run: &str, from_seq: i64) -> Result<String> {
    let child = client.replay(run, from_seq).await?;
    Ok(format!(
        "{} — replaying {run} from seq {from_seq}",
        child["id"].as_str().unwrap_or_default(),
    ))
}

/// `trazium verify` — the gate. Returns the report's own exit code, so a
/// pipeline needs no parser: 0 is intact, 1 is not.
pub async fn verify(client: &Client, run: &str) -> Result<(i32, Vec<String>)> {
    let report = client.verify(run).await?;
    let exit = report["exitCode"].as_i64().unwrap_or(1) as i32;

    let mut lines = vec![format!(
        "run {run}  chain head {}",
        short(report["chainHead"].as_str().unwrap_or_default())
    )];
    for check in report["checks"].as_array().unwrap_or(&Vec::new()) {
        lines.push(format!(
            "  {}  {:<16} {}",
            if check["verdict"] == "pass" {
                "ok  "
            } else {
                "FAIL"
            },
            check["name"].as_str().unwrap_or_default(),
            check["detail"].as_str().unwrap_or_default()
        ));
    }
    Ok((exit, lines))
}

fn read_definition(path: &Path) -> Result<Definition> {
    let source =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Definition::parse(&source).map_err(|e| anyhow!("{e}"))
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn short(hash: &str) -> String {
    hash.chars().take(12).collect()
}

/// A run's evidence, to stdout or to a file.
///
/// The lines go to stdout because that is what makes `trazium export <run> |
/// jq` work, and a tool that insists on writing a file before you can look at
/// anything is a tool people write a wrapper around. The bundle goes to a path
/// because a tar down a terminal is a mistake somebody makes once.
pub async fn export(client: &Client, run: &str, bundle: Option<&Path>) -> Result<Vec<String>> {
    let bytes = client.export(run, bundle.is_some()).await?;

    let Some(path) = bundle else {
        use std::io::Write;
        std::io::stdout().write_all(&bytes)?;
        return Ok(Vec::new());
    };

    std::fs::write(path, &bytes)?;
    Ok(vec![
        format!("{} — {} bytes", path.display(), bytes.len()),
        "  tar xf it; shasum -a 256 -c SHA256SUMS".into(),
    ])
}

/* ------------------------------------------------------------- the brake */

/// Engage a kill-switch, and say what it caught.
///
/// The count matters more than the confirmation. "Stopped" tells somebody the
/// request worked; "stopped 14 runs" tells them what just happened.
pub async fn stop(
    client: &Client,
    scope: &str,
    target: Option<&str>,
    reason: &str,
) -> Result<Vec<String>> {
    let switch = client.engage(scope, target, reason).await?;
    let what = match target {
        Some(t) => format!("{scope} {t}"),
        None => "this organisation".into(),
    };
    Ok(vec![
        format!(
            "stopped {what} — {} run(s) told to stop",
            switch.get("stopped").and_then(|v| v.as_i64()).unwrap_or(0)
        ),
        format!(
            "nothing new starts until this is released:\n  trazium release {}",
            switch.get("id").and_then(|v| v.as_str()).unwrap_or("?")
        ),
    ])
}

/// Release one, in two steps.
///
/// The first prints what is about to be released and the command that does it.
/// Printing the second command rather than asking interactively is what makes
/// this work the same over SSH, in a runbook and in a pipeline.
pub async fn release(
    client: &Client,
    switch: &str,
    token: Option<&str>,
    reason: &str,
) -> Result<Vec<String>> {
    let answer = client.disarm(switch, token, reason).await?;

    if let Some(confirm) = answer.get("confirm") {
        let text = |key: &str| {
            confirm
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        return Ok(vec![
            format!(
                "about to release: {} {}",
                text("scope"),
                confirm
                    .get("target")
                    .and_then(|v| v.as_str())
                    .unwrap_or("(everything)")
            ),
            format!("engaged by {} — {}", text("engagedBy"), text("reason")),
            String::new(),
            format!(
                "trazium release {switch} --token {} --reason \"...\"",
                text("token")
            ),
        ]);
    }

    Ok(vec![
        "released — new runs may start again".into(),
        "nothing that was stopped is restarted".into(),
    ])
}

/// What is stopped, newest first.
pub async fn stopped(client: &Client) -> Result<Vec<String>> {
    let all = client.switches().await?;
    let live: Vec<&serde_json::Value> = all
        .iter()
        .filter(|s| s.get("disarmedAt").is_none_or(serde_json::Value::is_null))
        .collect();

    if live.is_empty() {
        return Ok(vec!["nothing is stopped".into()]);
    }

    Ok(live
        .iter()
        .map(|s| {
            let text = |key: &str| s.get(key).and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{}  {} {}  {}  — {}",
                text("id"),
                text("scope"),
                s.get("target").and_then(|v| v.as_str()).unwrap_or(""),
                text("engagedBy"),
                text("reason")
            )
        })
        .collect())
}

/// Replay a cassette and say whether the workflow still matches it.
///
/// Returns the lines to print and whether it passed. A drift is a normal
/// outcome of a test, not an error of the tool — so it is a `false`, and the
/// caller exits 1, rather than an `Err`.
pub async fn test(
    client: &Client,
    workflow: &str,
    cassette: Option<&str>,
    policy: &str,
    faults: &std::collections::BTreeMap<String, String>,
) -> Result<(Vec<String>, bool)> {
    let started = client
        .start_test(workflow, cassette, policy, faults)
        .await?;
    let id = started
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("no run id"))?;

    // Settle. A cassette run makes no external calls, so it finishes fast.
    let mut run = started.clone();
    for _ in 0..400 {
        run = client.run(id).await?;
        if matches!(
            run.get("state").and_then(|v| v.as_str()),
            Some("completed" | "failed" | "cancelled")
        ) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    let state = run.get("state").and_then(|v| v.as_str()).unwrap_or("?");
    if state == "completed" {
        return Ok((
            vec![format!("{workflow}  ✓ matches the cassette  ({id})")],
            true,
        ));
    }

    /* On drift the run failed. The reason is in the log, at the node that
    drifted — the exact thing the person running the test wants to see. */
    let why = client
        .events(id)
        .await?
        .into_iter()
        .find(|e| e.get("type").and_then(|v| v.as_str()) == Some("run.failed"))
        .and_then(|e| {
            e.get("payload")
                .and_then(|p| p.get("error"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "the run did not match".into());
    Ok((vec![format!("{workflow}  ✗ {why}  ({id})")], false))
}

/// The cassettes recorded for a workflow.
pub async fn cassettes(client: &Client, workflow: Option<&str>) -> Result<Vec<String>> {
    let all = client.cassettes(workflow).await?;
    if all.is_empty() {
        return Ok(vec!["no cassettes yet — record one from a run".into()]);
    }
    Ok(all
        .iter()
        .map(|c| {
            let s = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("");
            format!(
                "{}  {}  {}  {} entries",
                s("id"),
                s("workflowSlug"),
                s("name"),
                c.get("entries").and_then(|v| v.as_i64()).unwrap_or(0)
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_heading_says_how_long_and_what_it_spent() {
        let group = vec![
            serde_json::json!({"seq": 12, "node": "screen", "type": "step.started",
                               "actor": "runtime", "createdAt": "2026-08-24T11:02:31Z"}),
            serde_json::json!({"seq": 13, "node": "screen", "type": "llm.called",
                               "actor": "provider:anthropic", "createdAt": "2026-08-24T11:02:33Z",
                               "payload": {"input_tokens": 3211, "output_tokens": 604}}),
            serde_json::json!({"seq": 14, "node": "screen", "type": "step.completed",
                               "actor": "runtime", "createdAt": "2026-08-24T11:02:34Z"}),
        ];

        let lines = step_lines(&group);
        assert!(lines[0].starts_with("ok  "), "{}", lines[0]);
        assert!(lines[0].contains("screen"));
        assert!(lines[0].contains("3000ms"), "{}", lines[0]);
        assert!(lines[0].contains("3815 tok"), "the whole bill, both halves");
        assert_eq!(lines.len(), 4, "a heading and the events it folds");
        assert!(lines[2].contains("llm.called") && lines[2].contains("provider:anthropic"));
    }

    #[test]
    fn a_failure_prints_its_own_sentence() {
        let group = vec![
            serde_json::json!({"seq": 20, "node": "notify", "type": "step.started",
                               "actor": "runtime", "createdAt": "2026-08-24T11:03:00Z"}),
            serde_json::json!({"seq": 21, "node": "notify", "type": "step.failed",
                               "actor": "runtime", "createdAt": "2026-08-24T11:03:01Z",
                               "payload": {"error": "550 unknown recipient"}}),
        ];

        let lines = step_lines(&group);
        assert!(lines[0].starts_with("FAIL"), "{}", lines[0]);
        assert!(
            lines[0].contains("1000ms"),
            "a step that failed still ended"
        );
        assert!(
            lines[2].contains("550 unknown recipient"),
            "the line somebody ran this command to read: {}",
            lines[2]
        );
    }

    #[test]
    fn a_step_still_running_claims_no_duration() {
        let group = vec![
            serde_json::json!({"seq": 30, "node": "wait", "type": "step.started",
                                            "actor": "runtime", "createdAt": "2026-08-24T11:04:00Z"}),
        ];
        let lines = step_lines(&group);
        assert!(lines[0].starts_with("····"), "{}", lines[0]);
        assert!(
            lines[0].contains('—'),
            "time so far changes meaning the moment it finishes: {}",
            lines[0]
        );
    }

    /// Written as raw strings with real line breaks: YAML squeezed through
    /// Rust's escapes is YAML nobody can read and a test that fails for the
    /// wrong reason, which it did.
    const PLAIN: &str = r#"
version: 1
name: w
nodes:
  - id: t
    type: trigger.manual
  - id: n
    type: logic.merge
edges:
  - { from: t, to: n }
"#;

    /// The same definition, typed differently: keys reordered, a type quoted,
    /// the edge written long-hand.
    /// `PLAIN` with positions written down. Nothing about the workflow
    /// changed, but the file now says where to draw it — which is a different
    /// file and therefore a different version.
    const PLACED: &str = r#"
version: 1
name: w
nodes:
  - id: t
    type: trigger.manual
    position: { x: 0, y: 0 }
  - id: n
    type: logic.merge
    position: { x: 240, y: 0 }
edges:
  - { from: t, to: n }
"#;

    /// `PLACED` with one node dragged.
    const MOVED: &str = r#"
version: 1
name: w
nodes:
  - id: t
    type: trigger.manual
    position: { x: 0, y: 0 }
  - id: n
    type: logic.merge
    position: { x: 240, y: 80 }
edges:
  - { from: t, to: n }
"#;

    const TYPED_DIFFERENTLY: &str = r#"
name: w
version: 1

nodes:
  - id: t
    type: "trigger.manual"

  - id: n
    type: logic.merge

edges:
  - from: t
    to: n
"#;

    const GROWN: &str = r#"
version: 1
name: w
nodes:
  - id: t
    type: trigger.manual
  - id: n
    type: logic.merge
  - id: extra
    type: logic.merge
edges:
  - { from: t, to: n }
  - { from: n, to: extra }
"#;

    #[tokio::test]
    async fn a_diff_is_about_meaning_and_not_about_typing() {
        let dir = std::env::temp_dir().join(format!("trazium-diff-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("workdir");
        let write = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, body).expect("write");
            path.to_str().expect("path").to_string()
        };

        let a = write("a.yaml", PLAIN);
        let b = write("b.yaml", TYPED_DIFFERENTLY);
        let c = write("c.yaml", GROWN);

        /* A version is the hash of the canonical form, so two files that
        differ only in typing are one version — and a diff that showed them as
        different would be a diff about whitespace. */
        let same = diff(&a, &b).await.expect("diffed");
        assert_eq!(same.len(), 1, "{same:?}");
        assert!(same[0].contains("identical"), "{same:?}");

        let grown = diff(&a, &c).await.expect("diffed");
        assert!(
            grown.iter().any(|l| l == "+ node  extra  (logic.merge)"),
            "{grown:?}"
        );
        assert!(
            grown.iter().any(|l| l.contains("+ edge  n -> extra")),
            "{grown:?}"
        );

        // The same pair the other way round is the same change, inverted.
        let shrunk = diff(&c, &a).await.expect("diffed");
        assert!(shrunk.iter().any(|l| l == "- node  extra"), "{shrunk:?}");
        assert!(
            shrunk.iter().any(|l| l.contains("- edge  n -> extra")),
            "{shrunk:?}"
        );

        /* Moving a node is a new version, and before this was named it landed
        in the "differs in something this diff does not name yet" bucket — the
        most common edit in the product, reported as a thing we do not
        understand. */
        let p = write("p.yaml", PLACED);
        let d = write("d.yaml", MOVED);
        let moved = diff(&p, &d).await.expect("diffed");
        assert!(
            moved.iter().any(|l| l == "~ node  n  moved"),
            "a dragged node is named: {moved:?}"
        );
        assert!(
            !moved.iter().any(|l| l.contains("does not name yet")),
            "and is not the unnamed case: {moved:?}"
        );
        assert_eq!(moved.len(), 1, "only the node that moved: {moved:?}");

        /* A file with no positions and the same file with them is not the
        same version — the second one says where to draw the graph and the
        first leaves it to whatever draws it. Two different statements, so the
        diff names the difference in kind rather than calling it a move. */
        let placed = diff(&a, &p).await.expect("diffed");
        assert!(
            placed.iter().any(|l| l == "~ node  n  given a position"),
            "{placed:?}"
        );
        assert!(
            diff(&p, &a)
                .await
                .expect("diffed")
                .iter()
                .any(|l| l == "~ node  n  position dropped"),
            "and the other way round"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_long_value_is_summarised_rather_than_printed() {
        let long = serde_json::json!("x".repeat(200));
        let said = summarise(Some(&long));
        assert!(
            said.chars().count() < 50,
            "a diff line stays a line: {said}"
        );
        assert!(said.contains('…'), "and says it was cut: {said}");

        assert_eq!(summarise(None), "—", "a setting that was not there");
        assert_eq!(summarise(Some(&serde_json::json!(512))), "512");
    }

    #[test]
    fn a_hash_is_told_from_a_path() {
        assert!(is_hash(&"a".repeat(64)));
        assert!(!is_hash(&"a".repeat(63)));
        assert!(!is_hash("workflows/screening.yaml"));
        // A file could be named 64 hex characters, and then it is a hash. That
        // is a trade for not needing a flag on the common case.
        assert!(is_hash(&"0123456789abcdef".repeat(4)));
    }

    #[test]
    fn the_environment_outranks_the_file() {
        let dir = std::env::temp_dir().join(format!("trazium-cli-{}", std::process::id()));
        unsafe {
            std::env::set_var("TRAZIUM_HOME", &dir);
            std::env::remove_var("TRAZIUM_TOKEN");
            std::env::remove_var("TRAZIUM_API");
        }

        Config {
            api: "https://file.example".into(),
            token: "from-file".into(),
        }
        .save()
        .expect("save");

        let loaded = Config::load().expect("load");
        assert_eq!(loaded.token, "from-file");
        assert_eq!(loaded.api, "https://file.example");

        unsafe {
            std::env::set_var("TRAZIUM_TOKEN", "from-env");
        }
        assert_eq!(
            Config::load().expect("load").token,
            "from-env",
            "a pipeline's secret store beats a file on a shared disk"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("config.json"))
                .expect("stat")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "the token file is not world-readable");
        }

        unsafe {
            std::env::remove_var("TRAZIUM_TOKEN");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
