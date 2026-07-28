---
title: Servidor MCP
description: Expón ejecuciones, evidencia y verificación a un agente por el Model Context Protocol.
---

:::note[Planificado]
El servidor MCP está especificado pero todavía no disponible. Se documenta aquí
para que puedas diseñar contra él; las formas de abajo son el contrato previsto.
:::

El Model Context Protocol permite que un asistente lea tus registros de Trazium
directamente, de modo que preguntas como «¿por qué falló anoche la ejecución de
cribado?» se responden contra la cadena real y no contra un log copiado y
pegado.

## Conexión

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

El servidor se ejecuta con tu token y hereda sus scopes exactamente. Un token
`read` expone solo las herramientas de lectura: no hay una ruta MCP elevada,
por la misma razón por la que no hay una ruta interna privilegiada en la API.

## Herramientas

| Herramienta | Scope | Devuelve |
| --- | --- | --- |
| `list_runs` | `read` | Ejecuciones, con los filtros de `GET /v1/runs` |
| `get_run` | `read` | Una ejecución y su estado actual |
| `get_events` | `read` | La cadena de una ejecución, en orden |
| `verify_run` | `read` | Las cinco comprobaciones y el código de salida |
| `get_definition` | `read` | Una definición por hash, como YAML canónico |
| `list_approvals` | `read` | Ejecuciones detenidas esperando decisión |
| `grant_approval` | `write` | Aprobar, con motivo obligatorio |

## La supervisión sigue aplicando

`grant_approval` escribe un evento `approval.granted` como cualquier otro
cliente, y el actor registrado es la persona dueña del token, con el asistente
anotado como canal. Que un agente apruebe su propio trabajo es una decisión de
gobernanza que tomas deliberadamente, al emitir un token `write`, no algo que el
protocolo conceda en silencio.

## Recursos

El servidor expone además las ejecuciones como recursos MCP en
`trazium://runs/<run_id>`, para que un asistente pueda citar una ejecución
concreta en vez de parafrasearla.
