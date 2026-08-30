//! The `trazium` binary: argument parsing, and nothing else.
//!
//! Every command's work lives in the library beside this file, which is what
//! lets the end-to-end test drive the real cycle against a real server without
//! a subprocess.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use trazium_cli::{
    Client, Config, login, logs, promote, push, replay, runs, set_secret, tui, validate, verify,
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
    /// Store a secret. The value is read from stdin.
    Secrets {
        #[command(subcommand)]
        action: SecretAction,
    },
    /// What has executed, newest first.
    Runs {
        /// Only this workflow.
        #[arg(long)]
        workflow: Option<String>,
        /// Only runs in this state.
        #[arg(long)]
        state: Option<String>,
    },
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
        Command::Secrets { action } => match action {
            SecretAction::Set { name, env } => {
                let client = Client::new(Config::load()?);
                println!("{}", set_secret(&client, &name, &env).await?);
            }
        },
        Command::Runs { workflow, state } => {
            let client = Client::new(Config::load()?);
            for line in runs(&client, workflow.as_deref(), state.as_deref()).await? {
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
