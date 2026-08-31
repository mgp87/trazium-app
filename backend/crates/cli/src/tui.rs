//! `trazium dash` — what is live, what changed it, and whether it still adds up.
//!
//! A terminal is where the launch customer already lives, so this is not a
//! consolation prize for the web app: it is the fastest answer to the three
//! questions a platform team asks between deploys. Which version is in which
//! environment. Who moved it, and when. Does the record still verify.
//!
//! Everything here reads `/v1` with the same token `push` uses. No endpoint
//! exists for this screen — it is composed from the ones a customer's own
//! scripts can call, which is the point.

use std::time::Duration;

use anyhow::Result;
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Cell, Gauge, List, ListItem, ListState, Paragraph, Row,
        Sparkline, Table,
    },
};
use serde_json::Value;

use crate::Client;

/* The design system's ink and copper, as close as a terminal palette gets.
Copper is the accent and is spent sparingly: on the thing that changed and
the thing that is wrong. */
const COPPER: Color = Color::Rgb(199, 122, 72);
const BONE: Color = Color::Rgb(232, 226, 216);
const FAINT: Color = Color::Rgb(126, 122, 116);
const GOOD: Color = Color::Rgb(122, 168, 116);
const BAD: Color = Color::Rgb(198, 92, 84);

/// Everything the screen shows, fetched together so the panels always agree
/// with each other.
#[derive(Default)]
struct Snapshot {
    org: String,
    slug: String,
    plan: String,
    scopes: String,
    environments: Vec<(String, String)>,
    refs: Vec<Value>,
    definitions: Vec<Value>,
    history: Vec<Value>,
    runs: Vec<Value>,
    /// running, queued, limit — what the queue is doing right now.
    slots: (i64, i64, i64),
    /// None until the chain has been verified this session — a badge nobody
    /// asked for is a badge nobody trusts.
    chain: Option<(bool, String)>,
    error: Option<String>,
}

impl Snapshot {
    async fn fetch(client: &Client) -> Self {
        let mut snap = Self::default();

        match client.me().await {
            Ok(me) => {
                snap.org = me["org"]["name"].as_str().unwrap_or("?").into();
                snap.slug = me["org"]["slug"].as_str().unwrap_or("?").into();
                snap.plan = me["org"]["plan"].as_str().unwrap_or("").into();
                // Whichever door this credential came through, say so.
                snap.scopes = match me["principal"]["kind"].as_str() {
                    Some("user") => {
                        format!("role: {}", me["principal"]["role"].as_str().unwrap_or("?"))
                    }
                    _ => me["principal"]["scopes"]
                        .as_array()
                        .map(|s| {
                            s.iter()
                                .filter_map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default(),
                };
            }
            Err(e) => snap.error = Some(e.to_string()),
        }

        snap.environments = client
            .environments()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e["kind"] != "draft")
            .map(|e| {
                (
                    e["slug"].as_str().unwrap_or_default().to_string(),
                    e["name"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        snap.refs = client.refs().await.unwrap_or_default();
        snap.definitions = client.definitions().await.unwrap_or_default();
        snap.history = client.control_history().await.unwrap_or_default();
        snap.runs = client.runs("?limit=8").await.unwrap_or_default();
        if let Ok(slots) = client.slots().await {
            snap.slots = (
                slots["running"].as_i64().unwrap_or(0),
                slots["queued"].as_i64().unwrap_or(0),
                slots["concurrency"].as_i64().unwrap_or(0),
            );
        }
        snap
    }

    fn live_hash(&self, workflow: &str, env: &str) -> Option<&str> {
        self.refs
            .iter()
            .find(|r| r["workflow"] == workflow && r["env"] == env)
            .and_then(|r| r["hash"].as_str())
    }

    fn workflows(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .refs
            .iter()
            .filter_map(|r| r["workflow"].as_str().map(str::to_string))
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

pub async fn dashboard(client: &Client) -> Result<()> {
    let mut snap = Snapshot::fetch(client).await;
    let mut selected = ListState::default();
    selected.select(if snap.definitions.is_empty() {
        None
    } else {
        Some(0)
    });
    let mut status = String::from("r refresh · v verify the record · q quit");

    let mut terminal = ratatui::init();
    let outcome = loop {
        if let Err(e) = terminal.draw(|frame| draw(frame, &snap, &mut selected, &status)) {
            break Err(e.into());
        }

        /* A 250ms poll rather than a stream: this screen has no animation and
        no push channel to listen to, and a redraw four times a second is
        already more than a dashboard needs. */
        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break Ok(()),
            KeyCode::Char('r') => {
                status = "refreshing…".into();
                let _ = terminal.draw(|frame| draw(frame, &snap, &mut selected, &status));
                snap = Snapshot::fetch(client).await;
                status = "r refresh · v verify the record · q quit".into();
            }
            KeyCode::Char('v') => {
                status = "verifying…".into();
                let _ = terminal.draw(|frame| draw(frame, &snap, &mut selected, &status));
                snap.chain = Some(match client.verify_control().await {
                    Ok(report) => {
                        let ok = report["exitCode"].as_i64() == Some(0);
                        let detail = report["checks"]
                            .as_array()
                            .and_then(|c| c.iter().find(|c| c["verdict"] == "fail"))
                            .and_then(|c| c["detail"].as_str())
                            .unwrap_or("every promotion recomputes")
                            .to_string();
                        (ok, detail)
                    }
                    Err(e) => (false, e.to_string()),
                });
                status = "r refresh · v verify the record · q quit".into();
            }
            KeyCode::Down | KeyCode::Char('j') => selected.select_next(),
            KeyCode::Up | KeyCode::Char('k') => selected.select_previous(),
            _ => {}
        }
    };

    ratatui::restore();
    outcome
}

fn draw(frame: &mut Frame, snap: &Snapshot, selected: &mut ListState, status: &str) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // title
            Constraint::Length(3), // the numbers
            Constraint::Min(6),    // the panels
            Constraint::Length(1), // keys
        ])
        .split(frame.area());

    header(frame, rows[0], snap);
    tiles(frame, rows[1], snap);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(rows[2]);

    /* The left column is what changed and what is running; the right is what is
    live and how it got there. */
    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(columns[0]);
    versions(frame, left[0], snap, selected);
    recent_runs(frame, left[1], snap);

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(columns[1]);
    pipeline(frame, right[0], snap, selected);
    history(frame, right[1], snap);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled(status, Style::default().fg(FAINT)),
        ])),
        rows[3],
    );
}

fn header(frame: &mut Frame, area: Rect, snap: &Snapshot) {
    let mut spans = vec![
        Span::styled("  trazium ", Style::default().fg(COPPER).bold()),
        Span::styled(snap.org.clone(), Style::default().fg(BONE)),
        Span::styled(format!("  {}  ", snap.slug), Style::default().fg(FAINT)),
        Span::styled(snap.plan.clone(), Style::default().fg(FAINT)),
    ];
    if !snap.scopes.is_empty() {
        spans.push(Span::styled(
            format!("   {}", snap.scopes),
            Style::default().fg(FAINT),
        ));
    }
    if let Some(error) = &snap.error {
        spans = vec![
            Span::styled("  trazium ", Style::default().fg(COPPER).bold()),
            Span::styled(error.clone(), Style::default().fg(BAD)),
        ];
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The four numbers worth knowing at a glance, and the one badge.
fn tiles(frame: &mut Frame, area: Rect, snap: &Snapshot) {
    let live = snap.refs.iter().filter(|r| !r["hash"].is_null()).count();
    let (badge, badge_style) = match &snap.chain {
        None => ("unverified".to_string(), Style::default().fg(FAINT)),
        Some((true, _)) => ("verified".to_string(), Style::default().fg(GOOD).bold()),
        Some((false, _)) => ("DIVERGED".to_string(), Style::default().fg(BAD).bold()),
    };

    let cells = [
        (
            "versions",
            snap.definitions.len().to_string(),
            Style::default().fg(BONE),
        ),
        ("live pointers", live.to_string(), Style::default().fg(BONE)),
        (
            "environments",
            snap.environments.len().to_string(),
            Style::default().fg(BONE),
        ),
        (
            "promotions",
            snap.history.len().to_string(),
            Style::default().fg(BONE),
        ),
        ("the record", badge, badge_style),
    ];

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, cells.len() as u32); 5])
        .split(area);

    for (i, (label, value, style)) in cells.iter().enumerate() {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .border_style(Style::default().fg(FAINT));
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(value.clone(), *style),
                Span::styled(format!("  {label}"), Style::default().fg(FAINT)),
            ]))
            .block(block),
            columns[i],
        );
    }
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(FAINT))
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(COPPER),
        ))
}

fn versions(frame: &mut Frame, area: Rect, snap: &Snapshot, selected: &mut ListState) {
    let items: Vec<ListItem> = snap
        .definitions
        .iter()
        .map(|d| {
            let hash = d["defHash"].as_str().unwrap_or_default();
            let live = snap
                .refs
                .iter()
                .filter(|r| r["hash"].as_str() == Some(hash))
                .filter_map(|r| r["env"].as_str())
                .collect::<Vec<_>>()
                .join(" ");

            ListItem::new(Line::from(vec![
                Span::styled(short(hash), Style::default().fg(BONE)),
                Span::styled(
                    format!("  {:<14.14}", d["name"].as_str().unwrap_or_default()),
                    Style::default().fg(BONE),
                ),
                Span::styled(
                    when(d["createdAt"].as_str().unwrap_or_default()),
                    Style::default().fg(FAINT),
                ),
                // Where this exact version is live, which is the question the
                // list is being read to answer.
                Span::styled(format!("  {live}"), Style::default().fg(COPPER)),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(panel("versions"))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("");

    frame.render_stateful_widget(list, area, selected);
}

/// The last few executions: state, workflow, how long it took. A queue is only
/// interesting when you can see what came out of it.
fn recent_runs(frame: &mut Frame, area: Rect, snap: &Snapshot) {
    let items: Vec<ListItem> = snap
        .runs
        .iter()
        .map(|r| {
            let state = r["state"].as_str().unwrap_or_default();
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{state:<10}"),
                    match state {
                        "completed" => Style::default().fg(GOOD),
                        "failed" => Style::default().fg(BAD),
                        "running" => Style::default().fg(COPPER),
                        _ => Style::default().fg(FAINT),
                    },
                ),
                Span::styled(
                    format!("{:<16.16}", r["workflow"].as_str().unwrap_or_default()),
                    Style::default().fg(BONE),
                ),
                Span::styled(
                    r["durationMs"]
                        .as_i64()
                        .map(|ms| format!("{ms:>6}ms"))
                        .unwrap_or_else(|| "     —".into()),
                    Style::default().fg(FAINT),
                ),
            ]))
        })
        .collect();

    let items = if items.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            "nothing has run yet",
            Style::default().fg(FAINT),
        )))]
    } else {
        items
    };

    frame.render_widget(List::new(items).block(panel("runs")), area);
}

/// Workflows down the side, the customer's pipeline across the top, and what
/// each stage is holding in the cells. The selected version is picked out in
/// copper wherever it is live.
fn pipeline(frame: &mut Frame, area: Rect, snap: &Snapshot, selected: &mut ListState) {
    let chosen = selected
        .selected()
        .and_then(|i| snap.definitions.get(i))
        .and_then(|d| d["defHash"].as_str())
        .unwrap_or_default();

    let header = Row::new(
        std::iter::once(Cell::from("workflow"))
            .chain(
                snap.environments
                    .iter()
                    .map(|(slug, _)| Cell::from(slug.clone())),
            )
            .collect::<Vec<_>>(),
    )
    .style(Style::default().fg(FAINT));

    let rows: Vec<Row> = snap
        .workflows()
        .into_iter()
        .map(|w| {
            let mut cells = vec![Cell::from(w.clone()).style(Style::default().fg(BONE))];
            for (env, _) in &snap.environments {
                cells.push(match snap.live_hash(&w, env) {
                    Some(h) if h == chosen => {
                        Cell::from(short(h)).style(Style::default().fg(COPPER).bold())
                    }
                    Some(h) => Cell::from(short(h)).style(Style::default().fg(BONE)),
                    None => Cell::from("—").style(Style::default().fg(FAINT)),
                });
            }
            Row::new(cells)
        })
        .collect();

    let widths = std::iter::once(Constraint::Length(18))
        .chain(snap.environments.iter().map(|_| Constraint::Length(14)))
        .collect::<Vec<_>>();

    frame.render_widget(
        Table::new(rows, widths).header(header).block(panel("live")),
        area,
    );
}

/// Who moved production, and when. The chain, read as prose.
fn history(frame: &mut Frame, area: Rect, snap: &Snapshot) {
    let mut items: Vec<ListItem> = snap
        .history
        .iter()
        .rev()
        .map(|e| {
            let p = &e["payload"];
            let from = p["from"]
                .as_str()
                .map(short)
                .unwrap_or_else(|| "nothing".into());
            ListItem::new(Line::from(vec![
                Span::styled(
                    when(e["createdAt"].as_str().unwrap_or_default()),
                    Style::default().fg(FAINT),
                ),
                Span::styled(
                    format!(
                        "  {} @ {}  ",
                        p["workflow"].as_str().unwrap_or("?"),
                        p["env"].as_str().unwrap_or("?")
                    ),
                    Style::default().fg(BONE),
                ),
                Span::styled(from, Style::default().fg(FAINT)),
                Span::styled(" → ", Style::default().fg(FAINT)),
                Span::styled(
                    p["to"].as_str().map(short).unwrap_or_default(),
                    Style::default().fg(COPPER),
                ),
                Span::styled(
                    format!("  by {}", actor(e["actor"].as_str().unwrap_or_default())),
                    Style::default().fg(FAINT),
                ),
            ]))
        })
        .collect();

    if let Some((ok, detail)) = &snap.chain {
        items.insert(
            0,
            ListItem::new(Line::from(Span::styled(
                if *ok {
                    format!("✓ {detail}")
                } else {
                    format!("✗ {detail}")
                },
                Style::default().fg(if *ok { GOOD } else { BAD }),
            ))),
        );
    }
    if items.is_empty() {
        items.push(ListItem::new(Line::from(Span::styled(
            "nothing has been promoted yet",
            Style::default().fg(FAINT),
        ))));
    }

    frame.render_widget(List::new(items).block(panel("promotions")), area);
}

/// Render one frame into a string. Used by the render tests, and by anyone who
/// wants to look at the screen without a terminal.
pub fn preview(width: u16, height: u16) -> String {
    let snap = Snapshot {
        org: "Acme Talent".into(),
        slug: "acme".into(),
        plan: "Early access".into(),
        scopes: "read write deploy".into(),
        environments: vec![
            ("staging".into(), "Staging".into()),
            ("prod".into(), "Production".into()),
        ],
        refs: vec![
            serde_json::json!({"workflow":"screening","env":"prod","hash":"9f3ac21b77de4410"}),
            serde_json::json!({"workflow":"screening","env":"staging","hash":"31bb90ac5512aa02"}),
            serde_json::json!({"workflow":"interviews","env":"prod","hash":"c4471aa0091bbd12"}),
        ],
        definitions: vec![
            serde_json::json!({"defHash":"31bb90ac5512aa02","name":"screening","createdAt":"2026-08-24T11:02:31Z"}),
            serde_json::json!({"defHash":"9f3ac21b77de4410","name":"screening","createdAt":"2026-08-21T09:14:02Z"}),
            serde_json::json!({"defHash":"c4471aa0091bbd12","name":"interviews","createdAt":"2026-08-19T16:40:55Z"}),
        ],
        history: vec![
            serde_json::json!({"actor":"token:ci","createdAt":"2026-08-19T16:41:00Z","payload":{"workflow":"interviews","env":"prod","from":null,"to":"c4471aa0091bbd12"}}),
            serde_json::json!({"actor":"token:ci","createdAt":"2026-08-21T09:15:00Z","payload":{"workflow":"screening","env":"prod","from":null,"to":"9f3ac21b77de4410"}}),
            serde_json::json!({"actor":"token:mgp","createdAt":"2026-08-24T11:03:00Z","payload":{"workflow":"screening","env":"staging","from":"9f3ac21b77de4410","to":"31bb90ac5512aa02"}}),
        ],
        runs: vec![
            serde_json::json!({"state":"completed","workflow":"screening","durationMs":412}),
            serde_json::json!({"state":"running","workflow":"screening","durationMs":null}),
            serde_json::json!({"state":"failed","workflow":"interviews","durationMs":88}),
        ],
        slots: (2, 4, 3),
        chain: Some((true, "every promotion recomputes".into())),
        error: None,
    };

    let mut state = ListState::default();
    state.select(Some(0));
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
        .expect("a test terminal");
    terminal
        .draw(|frame| {
            draw(
                frame,
                &snap,
                &mut state,
                "r refresh · v verify the record · q quit",
            )
        })
        .expect("draw");

    let buffer = terminal.backend().buffer().clone();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn short(hash: &str) -> String {
    hash.chars().take(12).collect()
}

/// `token:9f3a…` → `9f3a…`. The prefix is true of every actor on this screen
/// and therefore tells a reader nothing.
fn actor(raw: &str) -> String {
    raw.strip_prefix("token:")
        .unwrap_or(raw)
        .chars()
        .take(8)
        .collect()
}

/// `2026-08-24T11:02:31.123456Z` → `08-24 11:02`. A dashboard is read at a
/// glance, and the second something happened is never the question.
fn when(iso: &str) -> String {
    let date = iso.get(5..10).unwrap_or_default();
    let time = iso.get(11..16).unwrap_or_default();
    format!("{date} {time}")
}

/* ------------------------------------------------------------------ watch

`trazium runs --watch` — the screen somebody leaves open while a deploy goes
out.

The dashboard answers "what is live". This answers "what is happening", and
the difference is entirely about motion: a run appears, works, and lands,
and the eye should catch each of those without reading a word.

Three things earn their place on it.

**A gauge per running run**, against that tenant's own step limit rather
than a guess. A run at step four of a possible five hundred is nearly
nothing done, and a spinner would have implied otherwise.

**A sparkline that builds as you watch.** Nobody has a history to show at
the moment this starts, so it draws one — how many runs were going at each
poll. A deploy that spikes and drains looks different from one that spikes
and stays, and that shape is the whole reason to leave this open.

**A verdict line** that says the one thing worth knowing: still going, or
everything landed and how many failed. */

/// What the watch has seen since it started.
struct Watching {
    runs: Vec<Value>,
    /// Runs in flight at each poll, oldest first. Bounded by the width of any
    /// terminal anybody uses.
    activity: Vec<u64>,
    limit: i64,
    /// Whether anything has been in flight at all — the difference between
    /// "nothing yet" and "all done".
    saw_activity: bool,
}

impl Watching {
    fn busy(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| matches!(r["state"].as_str(), Some("running" | "pending")))
            .count()
    }

    fn counted(&self, state: &str) -> usize {
        self.runs
            .iter()
            .filter(|r| r["state"].as_str() == Some(state))
            .count()
    }

    fn settled(&self) -> bool {
        self.saw_activity && self.busy() == 0
    }
}

/// Watch runs until nothing is left going, or until somebody presses q.
pub async fn watch(client: &Client, workflow: Option<&str>, state: Option<&str>) -> Result<()> {
    let mut filter = String::new();
    for (key, value) in [("workflow", workflow), ("state", state)] {
        if let Some(value) = value {
            filter.push(if filter.is_empty() { '?' } else { '&' });
            filter.push_str(&format!("{key}={value}"));
        }
    }

    /* The tenant's own ceiling, so a progress bar means something. Asked once:
    a limit does not move while somebody watches a deploy. */
    let limit = client
        .send(reqwest::Method::GET, "/v1/usage/slots", None)
        .await
        .ok()
        .and_then(|v| v["maxSteps"].as_i64())
        .unwrap_or(500);

    let mut seen = Watching {
        runs: client.runs(&filter).await.unwrap_or_default(),
        activity: Vec::new(),
        limit,
        saw_activity: false,
    };

    let mut terminal = ratatui::init();
    let mut last_poll = std::time::Instant::now();
    let outcome = loop {
        if seen.busy() > 0 {
            seen.saw_activity = true;
        }

        if let Err(e) = terminal.draw(|frame| draw_watch(frame, &seen, workflow)) {
            break Err(e.into());
        }

        /* Leaves when the deploy has landed. A command that has answered the
        question should give the prompt back rather than wait to be killed —
        but it draws the final state first, which the order above guarantees. */
        if seen.settled() {
            break Ok(());
        }

        if event::poll(Duration::from_millis(200))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Char('q') | KeyCode::Esc)
        {
            break Ok(());
        }

        /* Two seconds between fetches, however often the loop spins for a key
        press. A watch that polled on every keystroke would be a watch that
        rate-limits itself out of its own tenant's budget. */
        if last_poll.elapsed() >= Duration::from_secs(2) {
            seen.runs = client.runs(&filter).await.unwrap_or(seen.runs);
            seen.activity.push(seen.busy() as u64);
            if seen.activity.len() > 240 {
                seen.activity.remove(0);
            }
            last_poll = std::time::Instant::now();
        }
    };

    ratatui::restore();
    outcome
}

fn draw_watch(frame: &mut Frame, seen: &Watching, workflow: Option<&str>) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // what is being watched
            Constraint::Length(4), // how busy it has been
            Constraint::Min(6),    // the runs
            Constraint::Length(1), // the verdict
        ])
        .split(frame.area());

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("  watching  ", Style::default().fg(FAINT)),
            Span::styled(
                workflow.unwrap_or("every workflow"),
                Style::default().fg(BONE).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("   {} in flight", seen.busy()),
                Style::default().fg(if seen.busy() > 0 { COPPER } else { FAINT }),
            ),
        ])),
        rows[0],
    );

    /* The shape of the deploy. A spike that drains looks different from one
    that stays, and that difference is the reason to leave this open. */
    frame.render_widget(
        Sparkline::default()
            .block(panel(" in flight "))
            .data(&seen.activity)
            .style(Style::default().fg(COPPER)),
        rows[1],
    );

    running_runs(frame, rows[2], seen);

    let verdict = if seen.settled() {
        let failed = seen.counted("failed");
        if failed > 0 {
            Span::styled(
                format!(
                    "  everything landed — {} completed, {failed} failed",
                    seen.counted("completed")
                ),
                Style::default().fg(BAD),
            )
        } else {
            Span::styled(
                format!(
                    "  everything landed — {} completed",
                    seen.counted("completed")
                ),
                Style::default().fg(GOOD),
            )
        }
    } else {
        Span::styled("  q to stop watching", Style::default().fg(FAINT))
    };
    frame.render_widget(Paragraph::new(Line::from(verdict)), rows[3]);
}

/// The runs themselves, with a gauge on the ones still going.
fn running_runs(frame: &mut Frame, area: Rect, seen: &Watching) {
    let inner = panel(" runs ");
    let body = inner.inner(area);
    frame.render_widget(inner, area);

    let shown = body.height as usize;
    let lines = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![Constraint::Length(1); shown])
        .split(body);

    for (row, run) in seen.runs.iter().take(shown).enumerate() {
        let state = run["state"].as_str().unwrap_or("");
        let tone = match state {
            "completed" => GOOD,
            "failed" => BAD,
            "running" | "pending" => COPPER,
            _ => FAINT,
        };

        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(14), // which run
                Constraint::Length(20), // which workflow
                Constraint::Length(12), // state
                Constraint::Min(12),    // progress, or how long it took
            ])
            .split(lines[row]);

        let text = |value: &str, colour: Color| {
            Paragraph::new(Line::from(Span::styled(
                format!(" {value}"),
                Style::default().fg(colour),
            )))
        };

        frame.render_widget(
            text(&short(run["id"].as_str().unwrap_or("")), FAINT),
            columns[0],
        );
        frame.render_widget(
            text(run["workflow"].as_str().unwrap_or(""), BONE),
            columns[1],
        );
        frame.render_widget(text(state, tone), columns[2]);

        if matches!(state, "running" | "pending") {
            /* Against the tenant's own ceiling, so the bar means something. A
            run at step four of a possible five hundred has barely started, and
            a spinner would have implied otherwise. */
            let steps = run["steps"].as_i64().unwrap_or(0);
            let ratio = (steps as f64 / seen.limit.max(1) as f64).clamp(0.0, 1.0);
            frame.render_widget(
                Gauge::default()
                    .gauge_style(Style::default().fg(COPPER))
                    .ratio(ratio)
                    .label(format!("{steps} steps")),
                columns[3],
            );
        } else {
            let took = run["durationMs"]
                .as_i64()
                .map(|ms| format!("{ms}ms"))
                .unwrap_or_else(|| "—".into());
            frame.render_widget(text(&took, FAINT), columns[3]);
        }
    }
}

/// The watch screen, rendered into a string. Same reason as `preview`: a
/// layout is only checked by drawing it.
pub fn watch_preview(width: u16, height: u16, still_going: bool) -> String {
    let seen = Watching {
        runs: vec![
            serde_json::json!({"id":"019402f1-0000-7000-8000-000000000000","workflow":"screening",
                               "state": if still_going { "running" } else { "completed" },
                               "steps":140,"durationMs": if still_going { serde_json::Value::Null } else { serde_json::json!(9_400) }}),
            serde_json::json!({"id":"019402f0-0000-7000-8000-000000000000","workflow":"onboarding",
                               "state":"completed","steps":9,"durationMs":412}),
            serde_json::json!({"id":"019402ef-0000-7000-8000-000000000000","workflow":"screening",
                               "state":"failed","steps":4,"durationMs":1200}),
        ],
        activity: vec![0, 1, 3, 5, 4, 2, 1, 1],
        limit: 500,
        saw_activity: true,
    };

    let backend = ratatui::backend::TestBackend::new(width, height);
    let mut terminal = ratatui::Terminal::new(backend).expect("a terminal");
    terminal
        .draw(|frame| draw_watch(frame, &seen, Some("screening")))
        .expect("a frame");

    let buffer = terminal.backend().buffer();
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn timestamps_shrink_to_what_a_glance_needs() {
        assert_eq!(when("2026-08-24T11:02:31.123456Z"), "08-24 11:02");
        assert_eq!(when(""), " ");
    }

    /// One frame, rendered into a buffer. It catches what a human eye would on
    /// the first run — a panel that panics on a narrow terminal, a column that
    /// swallows its own text — without anyone having to look at it.
    #[test]
    fn the_screen_draws_what_it_was_given() {
        let snap = Snapshot {
            org: "Acme".into(),
            slug: "acme".into(),
            plan: "Early access".into(),
            scopes: "read write deploy".into(),
            environments: vec![
                ("staging".into(), "Staging".into()),
                ("prod".into(), "Production".into()),
            ],
            refs: vec![json!({
                "workflow": "screening",
                "env": "prod",
                "hash": "aaaabbbbccccddddeeee"
            })],
            definitions: vec![json!({
                "defHash": "aaaabbbbccccddddeeee",
                "name": "screening",
                "createdBy": "token:x",
                "createdAt": "2026-08-24T11:02:31.123456Z"
            })],
            history: vec![json!({
                "actor": "token:x",
                "createdAt": "2026-08-24T11:02:31.123456Z",
                "payload": { "workflow": "screening", "env": "prod", "from": null, "to": "aaaabbbbccccddddeeee" }
            })],
            runs: vec![json!({"state":"completed","workflow":"screening","durationMs":412})],
            slots: (1, 0, 3),
            chain: Some((false, "seq 3: stored abc, recomputed def".into())),
            error: None,
        };

        let mut state = ListState::default();
        state.select(Some(0));
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 24))
            .expect("a test terminal");
        terminal
            .draw(|frame| draw(frame, &snap, &mut state, "q quit"))
            .expect("draw");

        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        for expected in [
            "trazium",
            "Acme",
            "Early access", // who this is
            "versions",
            "live",
            "promotions", // the panels
            "screening",
            "aaaabbbbcccc", // the data
            "staging",
            "prod",     // the pipeline, in order
            "DIVERGED", // the badge that matters most
            "q quit",
        ] {
            assert!(
                rendered.contains(expected),
                "the screen does not show `{expected}`"
            );
        }
    }

    /// A terminal nobody resized to fit us still has to render, and the panels
    /// still have to say what they are.
    /// What somebody watching a deploy actually sees.
    #[test]
    fn the_watch_says_what_is_happening() {
        let screen = watch_preview(100, 24, true);

        assert!(
            screen.contains("screening"),
            "what is being watched: {screen}"
        );
        assert!(
            screen.contains("in flight"),
            "how busy it has been, as a shape rather than a number: {screen}"
        );

        /* A run still going shows how far it has got against the tenant's own
        ceiling. A spinner would have implied that step four of five hundred
        was progress. */
        assert!(
            screen.contains("140 steps"),
            "a gauge on the running one: {screen}"
        );

        // And one that has landed shows what it took instead.
        assert!(screen.contains("412ms"), "{screen}");

        // While anything is still going, the footer offers the way out.
        assert!(screen.contains("q to stop"), "{screen}");

        /* And once everything has landed, the verdict — which is the line
        somebody came back to the terminal to read. One failure means the
        deploy is not fine, so saying "everything landed" without the count
        would be the wrong answer. */
        let after = watch_preview(100, 24, false);
        assert!(after.contains("everything landed"), "{after}");
        assert!(
            after.contains("1 failed"),
            "the verdict counts them: {after}"
        );
    }

    #[test]
    fn the_watch_survives_any_terminal() {
        /* Same reasoning as the dashboard: a layout that panics on a narrow
        terminal is a layout that panics on somebody's split pane. */
        for (width, height) in [(40, 10), (80, 24), (200, 60), (30, 8)] {
            let screen = watch_preview(width, height, true);
            assert!(
                screen.lines().count() <= height as usize,
                "{width}x{height} drew outside itself"
            );
        }
    }

    #[test]
    fn any_terminal_size_renders() {
        for (w, h) in [(20u16, 8u16), (40, 12), (80, 24), (200, 60)] {
            let rendered = preview(w, h);
            assert!(!rendered.is_empty(), "{w}x{h} rendered nothing");
            if w >= 80 {
                assert!(rendered.contains("screening"), "{w}x{h}: {rendered}");
                assert!(rendered.contains("promotions"), "{w}x{h}: {rendered}");
            }
        }
    }

    #[test]
    fn the_pipeline_reads_the_refs_it_was_given() {
        let snap = Snapshot {
            refs: vec![
                json!({ "workflow": "screening", "env": "prod", "hash": "abc123def456789" }),
                json!({ "workflow": "screening", "env": "staging", "hash": null }),
                json!({ "workflow": "billing", "env": "prod", "hash": "999" }),
            ],
            ..Default::default()
        };

        assert_eq!(snap.workflows(), vec!["billing", "screening"]);
        assert_eq!(snap.live_hash("screening", "prod"), Some("abc123def456789"));
        assert_eq!(
            snap.live_hash("screening", "staging"),
            None,
            "a stage holding nothing is not a stage holding something"
        );
        assert_eq!(snap.live_hash("screening", "nowhere"), None);
    }
}
