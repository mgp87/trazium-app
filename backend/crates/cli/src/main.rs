//! The `trazium` binary: argument parsing, and nothing else.
//!
//! Every command's work lives in the library beside this file, which is what
//! lets the end-to-end test drive the real cycle against a real server without
//! a subprocess.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use trazium_cli::{
    Client, Config, bind_policy, cassettes, export, login, logs, promote, push, release, replay,
    runs, set_secret, stop, stopped, test, tui, validate, verify,
};

#[derive(Parser)]
#[command(
    name = "trazium",
    version,
    about = "Governed workflows, from the terminal",
    after_help = "Exit codes: 0 ok, 1 refused or diverged."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Store an API token for this machine.
    Login {
        /// The token, as issued. Omit to read it from TRAZIUM_TOKEN.
        #[arg(long)]
        token: Option<String>,
        /// The API to talk to.
        #[arg(long, default_value = "https://api.trazium.com")]
        api: String,
    },
    /// Who this token belongs to, and what it may do.
    Whoami,
    /// Check definitions without a network, a token, or an account.
    Validate {
        /// The files to check.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Upload definitions. Every file, or none of them.
    Push {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Point an environment at a version.
    Promote {
        /// The workflow whose pointer moves.
        workflow: String,
        /// The environment to promote into.
        #[arg(long)]
        env: String,
        /// A definition hash, or a path to the file that produces it.
        #[arg(long, value_name = "HASH|PATH")]
        def: String,
    },
    /// Bind a policy to a workflow in an environment.
    ///
    /// A policy is pushed like any definition (`trazium push policy.yaml`). This
    /// points a workflow at it — the workflow's own version is untouched, so
    /// tightening a budget is a change to the binding, not a new deploy.
    Policy {
        /// The workflow the policy governs.
        workflow: String,
        #[arg(long)]
        env: String,
        /// A policy hash, or a path to the policy file that produces it.
        #[arg(long, value_name = "HASH|PATH")]
        policy: String,
    },
    /// Store a secret. The value is read from stdin.
    Secrets {
        #[command(subcommand)]
        action: SecretAction,
    },
    /// Stop a run, at its next safe point.
    ///
    /// Cooperative: nothing is killed. The run stops between steps — and for
    /// an agent, between iterations — so the log never says it was doing
    /// something it never finished.
    Kill {
        /// The run to stop.
        run: String,
        /// Why. Required: an intervention nobody explained is not evidence.
        #[arg(long)]
        reason: String,
    },
    /// Stop a run without ending it. It can be resumed where it was.
    Pause {
        run: String,
        #[arg(long)]
        reason: String,
    },
    /// Let a paused run carry on from exactly where it stopped.
    Resume {
        run: String,
        /// Optional here: letting work continue needs no defence.
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Run a workflow as a test: against a cassette, or with faults injected.
    ///
    /// Makes no external calls. With `--cassette`, replays a recording and
    /// exits 1 if the definition drifted. With `--fault node=kind`, makes that
    /// node misbehave (timeout, 500 or malformed) so the workflow's error path
    /// is what gets exercised.
    Test {
        /// The workflow. Omit when running a suite.
        #[arg(required_unless_present = "suite")]
        workflow: Option<String>,
        /// A suite manifest to run every case of. Exits non-zero if any fails.
        #[arg(long, conflicts_with_all = ["cassette", "faults"])]
        suite: Option<PathBuf>,
        /// A cassette to replay, from `trazium cassettes`. Optional.
        #[arg(long)]
        cassette: Option<String>,
        /// `fail` (stop on drift) or `live` (execute what drifted).
        #[arg(long, default_value = "fail")]
        policy: String,
        /// Inject a fault: `--fault score=timeout`. Repeatable. Kinds are
        /// timeout, 500, malformed.
        #[arg(long = "fault", value_name = "NODE=KIND")]
        faults: Vec<String>,
    },
    /// The cassettes recorded for a workflow.
    Cassettes {
        /// Only this workflow's.
        #[arg(long)]
        workflow: Option<String>,
    },
    /// Take a run's evidence away with you.
    ///
    /// Without `--bundle` this is the chain as one JSON object per line, on
    /// stdout, ready for a pipe. With it, an archive holding the same lines,
    /// the payloads they point at, and a manifest.
    Export {
        /// The run.
        run: String,
        /// Write the archive here instead of the lines to stdout.
        #[arg(long)]
        bundle: Option<PathBuf>,
    },
    /// Stop everything, now. The emergency brake.
    ///
    /// Stops the runs that are going, drains the queue behind them, and
    /// refuses new ones until somebody deliberately releases it. Releasing is
    /// two steps on purpose.
    Stop {
        /// Stop the whole organisation.
        #[arg(long, conflicts_with_all = ["env", "workflow"])]
        org: bool,
        /// Stop one environment.
        #[arg(long)]
        env: Option<String>,
        /// Stop one workflow.
        #[arg(long)]
        workflow: Option<String>,
        /// Why. It is the first thing anybody asks afterwards.
        #[arg(long)]
        reason: String,
    },
    /// Release a kill-switch. Ask once to see what it is, again to release it.
    Release {
        /// The switch, from `trazium stopped`.
        switch: String,
        /// The token the first call gave you.
        #[arg(long)]
        token: Option<String>,
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// What is stopped, and everything that ever was.
    Stopped,
    /// What has executed, newest first.
    Runs {
        /// Only this workflow.
        #[arg(long)]
        workflow: Option<String>,
        /// Only runs in this state.
        #[arg(long)]
        state: Option<String>,
        /// Keep the list current, and stop when nothing is running.
        #[arg(long)]
        watch: bool,
    },
    /// What changed between two versions. Each is a hash or a path.
    Diff { from: String, to: String },
    /// One run, step by step: what ran, how long it took, and what it said.
    Logs {
        /// The run id.
        run: String,
    },
    /// Run it again from the step that broke, with the state it had.
    Replay {
        /// The run to replay.
        run: String,
        /// A seq from `trazium logs`. Steps completed before it are carried
        /// over; that step, and everything after, runs again.
        #[arg(long, value_name = "SEQ")]
        from: i64,
    },
    /// Print a completion script for your shell.
    ///
    /// Generated from the same command tree this binary parses, so a
    /// subcommand added tomorrow completes tomorrow and there is nothing to
    /// keep in step by hand.
    Completions {
        /// bash, zsh, fish, elvish or powershell.
        shell: clap_complete::Shell,
    },
    /// What is live, who moved it, and whether the record still adds up.
    Dash,
    /// Recompute a run's chain. Exits 1 if it diverges.
    Verify {
        /// The run id.
        run: String,
    },
}

#[derive(Subcommand)]
enum SecretAction {
    /// Set or rotate a secret. Reads the value from stdin, so it never lands
    /// in shell history or a process listing.
    Set {
        /// What definitions refer to it by: `{{secrets.<name>}}`.
        name: String,
        /// Which environment's copy. One name, a different value per
        /// environment, which is what lets one definition run everywhere.
        #[arg(long, default_value = "prod")]
        env: String,
    },
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run(Cli::parse()).await {
        Ok(code) => std::process::ExitCode::from(code as u8),
        Err(e) => {
            // One line, no backtrace: this is a tool people run in a terminal.
            eprintln!("trazium: {e:#}");
            std::process::ExitCode::from(1)
        }
    }
}

async fn run(cli: Cli) -> anyhow::Result<i32> {
    match cli.command {
        Command::Login { token, api } => {
            let token = token
                .or_else(|| std::env::var("TRAZIUM_TOKEN").ok())
                .ok_or_else(|| anyhow::anyhow!("pass --token, or set TRAZIUM_TOKEN"))?;
            println!("{}", login(api, token).await?);
        }
        Command::Whoami => {
            let who = Client::new(Config::load()?).me().await?;
            // A key holds scopes, a person holds a role. Saying which is which
            // is half the answer to "why can I not do this?".
            let can = match who["principal"]["kind"].as_str() {
                Some("user") => {
                    format!("role: {}", who["principal"]["role"].as_str().unwrap_or("?"))
                }
                _ => format!(
                    "scopes: {}",
                    who["principal"]["scopes"]
                        .as_array()
                        .map(|s| s
                            .iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default()
                ),
            };
            println!(
                "{} ({}) — {can}",
                who["org"]["name"].as_str().unwrap_or("?"),
                who["org"]["slug"].as_str().unwrap_or("?"),
            );
        }
        Command::Validate { paths } => {
            for line in validate(&paths)? {
                println!("{line}");
            }
        }
        Command::Push { paths } => {
            let client = Client::new(Config::load()?);
            for line in push(&client, &paths).await? {
                println!("{line}");
            }
        }
        Command::Promote { workflow, env, def } => {
            let client = Client::new(Config::load()?);
            println!("{}", promote(&client, &workflow, &env, &def).await?);
        }
        Command::Policy {
            workflow,
            env,
            policy,
        } => {
            let client = Client::new(Config::load()?);
            println!("{}", bind_policy(&client, &workflow, &env, &policy).await?);
        }
        Command::Secrets { action } => match action {
            SecretAction::Set { name, env } => {
                let client = Client::new(Config::load()?);
                println!("{}", set_secret(&client, &name, &env).await?);
            }
        },
        Command::Test {
            workflow,
            suite,
            cassette,
            policy,
            faults,
        } => {
            let client = Client::new(Config::load()?);
            if let Some(path) = suite {
                let ok = trazium_cli::suite::run(&client, &path).await?;
                if !ok {
                    std::process::exit(1);
                }
            } else {
                let workflow = workflow.expect("clap requires a workflow without a suite");
                let mut fault_map = std::collections::BTreeMap::new();
                for pair in &faults {
                    let (node, kind) = pair
                        .split_once('=')
                        .ok_or_else(|| anyhow::anyhow!("a fault is `node=kind`, got `{pair}`"))?;
                    fault_map.insert(node.to_string(), kind.to_string());
                }
                let (lines, ok) =
                    test(&client, &workflow, cassette.as_deref(), &policy, &fault_map).await?;
                for line in lines {
                    println!("{line}");
                }
                if !ok {
                    std::process::exit(1);
                }
            }
        }
        Command::Cassettes { workflow } => {
            let client = Client::new(Config::load()?);
            for line in cassettes(&client, workflow.as_deref()).await? {
                println!("{line}");
            }
        }
        Command::Export { run, bundle } => {
            let client = Client::new(Config::load()?);
            for line in export(&client, &run, bundle.as_deref()).await? {
                println!("{line}");
            }
        }
        Command::Stop {
            org,
            env,
            workflow,
            reason,
        } => {
            let client = Client::new(Config::load()?);
            let (scope, target) = match (org, env, workflow) {
                (true, _, _) => ("org", None),
                (_, Some(env), _) => ("env", Some(env)),
                (_, _, Some(workflow)) => ("workflow", Some(workflow)),
                /* Refusing rather than guessing. The scopes differ by orders
                of magnitude in what they stop, and a default would be the
                wrong one for somebody in a hurry. */
                _ => anyhow::bail!("say what to stop: --org, --env <name> or --workflow <slug>"),
            };
            for line in stop(&client, scope, target.as_deref(), &reason).await? {
                println!("{line}");
            }
        }
        Command::Release {
            switch,
            token,
            reason,
        } => {
            let client = Client::new(Config::load()?);
            for line in release(&client, &switch, token.as_deref(), &reason).await? {
                println!("{line}");
            }
        }
        Command::Stopped => {
            let client = Client::new(Config::load()?);
            for line in stopped(&client).await? {
                println!("{line}");
            }
        }
        Command::Kill { run, reason } => {
            let client = Client::new(Config::load()?);
            println!("{}", client.intervene(&run, "cancel", &reason).await?);
        }
        Command::Pause { run, reason } => {
            let client = Client::new(Config::load()?);
            println!("{}", client.intervene(&run, "pause", &reason).await?);
        }
        Command::Resume { run, reason } => {
            let client = Client::new(Config::load()?);
            println!("{}", client.intervene(&run, "resume", &reason).await?);
        }
        Command::Runs {
            workflow,
            state,
            watch,
        } => {
            let client = Client::new(Config::load()?);
            if watch {
                tui::watch(&client, workflow.as_deref(), state.as_deref()).await?;
            } else {
                for line in runs(&client, workflow.as_deref(), state.as_deref()).await? {
                    println!("{line}");
                }
            }
        }
        Command::Diff { from, to } => {
            for line in trazium_cli::diff(&from, &to).await? {
                println!("{line}");
            }
        }
        Command::Logs { run } => {
            let client = Client::new(Config::load()?);
            for line in logs(&client, &run).await? {
                println!("{line}");
            }
        }
        Command::Replay { run, from } => {
            let client = Client::new(Config::load()?);
            println!("{}", replay(&client, &run, from).await?);
        }
        Command::Completions { shell } => {
            use clap::CommandFactory;
            clap_complete::generate(
                shell,
                &mut Cli::command(),
                "trazium",
                &mut std::io::stdout(),
            );
        }
        Command::Dash => {
            tui::dashboard(&Client::new(Config::load()?)).await?;
        }
        Command::Verify { run } => {
            let client = Client::new(Config::load()?);
            let (code, lines) = verify(&client, &run).await?;
            for line in lines {
                println!("{line}");
            }
            return Ok(code);
        }
    }
    Ok(0)
}
