---
title: MCP server
description: Expose runs, evidence and verification to an agent over the Model Context Protocol.
---

:::note[Planned]
The MCP server is specified but not yet shippable. It is documented here so you
can design against it; the shapes below are the intended contract.
:::

The Model Context Protocol lets an assistant read your Trazium records directly,
so questions like "why did last night's screening run fail?" can be answered
against the actual chain rather than a copied-and-pasted log.

## Connecting

```json
{
  "mcpServers": {
    "trazium": {
      "command": "trazium",
      "args": ["mcp"],
      "env": { "TRAZIUM_TOKEN": "trz_live_…" }
    }
  }
}
```

The server runs under your token and inherits its scopes exactly. A `read`
token exposes only the read tools — there is no elevated MCP path, for the same
reason there is no privileged internal API route.

## Tools

| Tool | Scope | Returns |
| --- | --- | --- |
| `list_runs` | `read` | Runs, with the same filters as `GET /v1/runs` |
| `get_run` | `read` | One run and its current state |
| `get_events` | `read` | The chain for a run, in sequence order |
| `verify_run` | `read` | The five checks and the exit code |
| `get_definition` | `read` | A definition by hash, as canonical YAML |
| `list_approvals` | `read` | Runs parked for a decision |
| `grant_approval` | `write` | Approve, with a mandatory reason |

## Oversight still applies

`grant_approval` writes an `approval.granted` event like any other client, and
the actor recorded is the human who owns the token — with the assistant noted
as the channel. An agent approving its own work is a governance decision you
make deliberately, by choosing to issue a `write` token, not something the
protocol grants quietly.

## Resources

The server also exposes runs as MCP resources under `trazium://runs/<run_id>`,
so an assistant can cite a specific run rather than paraphrasing it.
