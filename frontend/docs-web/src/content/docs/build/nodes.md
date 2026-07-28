---
title: Node reference
description: Every node type, its configuration keys and whether it is available today.
---

:::caution[Status]
The Rust core is in development. Nodes marked **Planned** are designed and
present in the editor, but not yet executable — `docs/architecture.md` is the
authority on what the runtime implements today.
:::

A workflow is a set of nodes and the edges between them. Each node has an `id`
that is unique within the definition, a `type` from the tables below, and a
`config` block whose keys are listed here.

Every node emits at least a start and a completion event. Where a node calls
something outside Trazium, the request and the response are recorded as hashed
payload references — never as inline values.


## Triggers

Every definition needs exactly one. A trigger has no input.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `trigger.webhook` | Webhook | Starts a run when an external system POSTs to a unique URL. Optional HMAC signature check. | `path`, `hmac`, `secret` | Available |
| `trigger.cron` | Schedule | Starts a run on a schedule. The schedule is versioned inside the definition. | `schedule`, `timezone` | Available |
| `trigger.manual` | Manual | Starts a run when a person presses run, from the app or the CLI. | — | Available |
| `trigger.form` | Form response | Starts a run when someone submits a form. Typeform, Google Forms, Tally or Jotform. | `provider`, `credentials`, `form_id` | Planned |
| `trigger.inbox` | Inbound email | Starts a run when a message arrives in a watched mailbox. Gmail, Outlook or plain IMAP. | `provider`, `credentials`, `folder`, `query` | Planned |

## Logic

Control flow inside a run.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `logic.branch` | Branch | Splits the run down a true or false path. Both edges are recorded. | `expression` | Available |
| `logic.filter` | Filter | Drops items that do not match. What was dropped, and why, is an event. | `expression` | Planned |
| `logic.loop` | Loop | Runs the downstream path once per item, bounded by a hard iteration cap. | `over`, `max_iterations`, `concurrency` | Available |
| `logic.merge` | Merge | Waits for several branches and combines their output into one payload. | `mode` | Planned |
| `logic.wait` | Wait | Pauses the run for a fixed duration without holding a concurrency slot. | `duration` | Planned |

## Code

Your own transform, sandboxed.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `code.custom` | Custom code | Your own transform. Runs sandboxed with hard CPU, memory and wall-clock limits, no network and no filesystem. | `language`, `source`, `timeout_ms`, `memory_mb` | Available |

## Models

Always with your own provider keys. Trazium never resells inference.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `model.llm` | Model call | One completion with your own provider key. Records the model the provider actually returned, prompt and response hashes, tokens and latency. | `provider`, `model`, `base_url`, `credentials`, `system`, `prompt`, `max_tokens`, `temperature` | Available |
| `model.embed` | Embed | Turns text into a vector for indexing or retrieval. | `provider`, `model`, `base_url`, `credentials`, `input` | Planned |
| `model.agent` | Agent | A tool-use loop over connected nodes, bounded by iterations and a currency budget. Every decision is an event. | `provider`, `model`, `base_url`, `credentials`, `system`, `tools`, `max_iterations`, `budget_usd` | Available |

## Connections

Protocol-level access to systems you already run.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `connection.http` | HTTP request | Calls any REST API. Request and response are recorded as hashed payload references. | `method`, `url`, `headers`, `body`, `timeout_ms`, `retries` | Available |
| `connection.sql` | SQL query | Runs a parameterised query against a database. The connection string is a secret reference. | `connection`, `query`, `timeout_ms` | Planned |
| `connection.rag` | Vector search | Retrieves context from a vector index. The query, the retrieved chunk ids and their scores are all recorded. | `provider`, `connection`, `index`, `query`, `embedding_model`, `top_k`, `min_score`, `filter` | Planned |
| `connection.slack` | Slack | Posts a message to a channel using the workspace bot token. | `token`, `channel`, `text` | Available |
| `connection.email` | Email | Sends a transactional email through Resend. | `to`, `subject`, `template` | Available |
| `connection.sheets` | Google Sheets | Reads or appends rows using the customer's own service account. | `credentials`, `spreadsheet_id`, `range`, `mode` | Available |
| `connection.sftp` | File transfer | Moves files over SFTP, FTPS or FTP. Credentials stay a secret reference. | `protocol`, `host`, `port`, `username`, `credentials`, `path`, `mode` | Planned |
| `connection.s3` | Object storage | Reads and writes objects on S3, R2, MinIO, Google Cloud Storage or Azure Blob. | `provider`, `endpoint`, `region`, `bucket`, `key`, `credentials`, `mode` | Planned |

## Integrations

Product connectors. Each call in and out is an event with request and response references.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `integration.salesforce` | Salesforce | Queries and writes CRM records with SOQL. | `credentials`, `object`, `action`, `soql` | Planned |
| `integration.hubspot` | HubSpot | Reads and updates contacts, companies, deals and tickets. | `credentials`, `object`, `action` | Planned |
| `integration.stripe` | Stripe | Reads customers, invoices, subscriptions and charges. | `credentials`, `resource`, `action` | Planned |
| `integration.github` | GitHub | Works with issues, pull requests, commits, releases and workflow runs. | `credentials`, `repo`, `resource`, `action` | Planned |
| `integration.gitlab` | GitLab | Works with issues, merge requests and pipelines. | `credentials`, `project`, `resource`, `action` | Planned |
| `integration.bitbucket` | Bitbucket | Works with issues, pull requests and pipelines. | `credentials`, `workspace`, `repo`, `resource`, `action` | Planned |
| `integration.jira` | Jira | Searches with JQL, creates issues, transitions them and comments. | `credentials`, `site`, `project`, `action`, `jql` | Planned |
| `integration.linear` | Linear | Searches, creates and updates issues on a team. | `credentials`, `team`, `action` | Planned |
| `integration.trello` | Trello | Creates and moves cards across board lists. | `credentials`, `board`, `list`, `action` | Planned |
| `integration.notion` | Notion | Queries a database and creates or updates pages. | `credentials`, `database_id`, `action` | Planned |
| `integration.zendesk` | Zendesk | Searches, creates and updates support tickets. | `credentials`, `subdomain`, `action` | Planned |
| `integration.gmail` | Gmail | Sends, replies, drafts and labels using a Google account. | `credentials`, `action`, `to`, `subject`, `body` | Planned |
| `integration.outlook` | Outlook | Sends, replies and searches through Microsoft Graph. | `credentials`, `action`, `to`, `subject`, `body` | Planned |
| `integration.teams` | Microsoft Teams | Posts a message to a team channel. | `credentials`, `team`, `channel`, `text` | Planned |
| `integration.telegram` | Telegram | Sends a message through a bot to a chat or channel. | `credentials`, `chat_id`, `text`, `parse_mode` | Planned |
| `integration.whatsapp` | WhatsApp | Sends a template or session message through the WhatsApp Business API. | `credentials`, `phone_number_id`, `to`, `template`, `text` | Planned |
| `integration.typeform` | Typeform | Reads form responses on demand, rather than waiting for a submission. | `credentials`, `form_id`, `action` | Planned |
| `integration.resend` | Resend | Sends a transactional email. Delivery result is recorded as an event. | `credentials`, `from`, `to`, `subject`, `html` | Planned |
| `integration.brevo` | Brevo | Sends email or SMS and maintains contacts and lists. | `credentials`, `action`, `to`, `template_id` | Planned |
| `integration.marketing_cloud` | Marketing Cloud | Triggers a Salesforce journey or upserts a data extension. | `credentials`, `subdomain`, `action`, `key` | Planned |
| `integration.mailchimp` | Mailchimp | Maintains audience members, tags and campaigns. | `credentials`, `list_id`, `action` | Planned |
| `integration.klaviyo` | Klaviyo | Tracks events and profiles that drive ecommerce flows. | `credentials`, `action`, `metric` | Planned |
| `integration.braze` | Braze | Tracks users and triggers campaigns or canvases. | `credentials`, `endpoint`, `action` | Planned |

## Validation

Check an input or an output before the run acts on it.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `validate.schema` | Schema check | Validates an input or output against a JSON Schema before it moves on. | `target`, `schema`, `on_invalid` | Planned |
| `validate.regex` | Pattern check | Checks a single field against a regular expression. | `field`, `pattern`, `on_invalid` | Planned |
| `validate.pii` | PII check | Finds personal data and redacts, hashes, blocks or flags it before the payload is stored. | `entities`, `action`, `locales` | Planned |
| `validate.guard` | Output guard | Checks a model's output for groundedness, denied content and confidence before it is acted on. | `checks`, `deny_patterns`, `min_confidence`, `on_fail` | Planned |
| `validate.assert` | Assertion | Asserts an invariant. A failed assertion ends the run with a named reason. | `expression`, `message` | Planned |

## Oversight

The EU AI Act Article 14 taxonomy, plus the records that go with it.

| Type | Name | What it does | Config keys | Status |
|---|---|---|---|---|
| `oversight.hotl` | Human on the loop | The run proceeds while a person watches and can intervene. EU AI Act Article 14. | `notify`, `intervene_window`, `auto_proceed` | Planned |
| `oversight.hic` | Human in command | Names the person with authority to override or stop the system, and records that they held it. | `authority`, `scope`, `requires_justification` | Planned |
| `oversight.killswitch` | Kill switch | Halts a workflow, an environment or the whole organisation, draining work in flight. | `scope`, `trigger`, `drain`, `rearm` | Planned |
| `oversight.constraint` | Agent constraint | The harness around an agent: which tools it may call, how long it may loop, what it may spend. | `applies_to`, `allowed_tools`, `denied_tools`, `max_iterations`, `budget_usd`, `stop_conditions` | Planned |
| `oversight.transparency` | AI disclosure | Tells the person they are interacting with an AI system, and records that it was told. EU AI Act Article 50. | `channel`, `notice`, `record_ack` | Planned |
| `oversight.risk_log` | Risk record | Writes a risk, mitigation, incident or substantial modification into the register. EU AI Act Articles 9 and 12. | `category`, `severity`, `note`, `reference` | Planned |
| `approval` | Approval | Parks the run until a person decides. The actor and their reason are written to the chain. | `assignee`, `question`, `timeout_hours` | Available |


## Reading a config key

Keys marked as a secret reference take `{{secrets.name}}` rather than a value.
The name must exist in the target environment or the definition cannot be
promoted. See [Secrets](/concepts/secrets/) and
[Expressions](/build/expressions/).

Numeric limits are bounded by your plan. A run that breaches one ends with
`run.failed { limit_exceeded }` naming the limit and the value — see
[Limits](/operate/limits/).
