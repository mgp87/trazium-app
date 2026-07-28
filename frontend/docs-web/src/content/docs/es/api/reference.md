---
title: Referencia de la API
description: Endpoints de ejecuciones, eventos, definiciones, refs, secretos y verificación.
---

:::caution[Estado]
El core en Rust está en desarrollo de cara al lanzamiento del 4 de noviembre de
2026. Las páginas marcadas como **Planificado** describen una superficie
especificada pero todavía no disponible, para que puedas diseñar contra ella sin
llevarte sorpresas.
:::

## Ejecuciones

| Método | Ruta | Scope | Propósito |
| --- | --- | --- | --- |
| `GET` | `/v1/runs` | `read` | Lista. Filtros: `workflow`, `env`, `state`, `since` |
| `GET` | `/v1/runs/:id` | `read` | Una ejecución |
| `GET` | `/v1/runs/:id/events` | `read` | La cadena, en orden de secuencia |
| `POST` | `/v1/runs/:id/verify` | `read` | Recalcula e informa |
| `POST` | `/v1/runs/:id/cancel` | `write` | Parada cooperativa; exige motivo |
| `POST` | `/v1/runs/:id/replay` | `write` | Relanza desde un paso concreto |

```bash
curl "https://trazium.app/v1/runs?env=prod&state=failed" \
  -H "Authorization: Bearer $TRAZIUM_TOKEN"
```

```json
{
  "id": "01J8F4QW7XKD3NPZ",
  "workflow": "recruiting-screen",
  "env": "prod",
  "def_hash": "b41f…9d2a",
  "state": "completed",
  "started_at": "2026-07-24T09:14:22Z",
  "steps": 12,
  "chain_ok": false,
  "diverges_at": 144
}
```

## Definiciones y refs

| Método | Ruta | Scope | Propósito |
| --- | --- | --- | --- |
| `POST` | `/v1/definitions` | `write` | Subir. Idempotente por hash |
| `GET` | `/v1/definitions/:hash` | `read` | Obtener una definición |
| `GET` | `/v1/refs` | `read` | Punteros actuales |
| `PUT` | `/v1/refs/:name` | `deploy` | Mover un puntero; emite `ref.updated` |

## Aprobaciones

| Método | Ruta | Scope | Propósito |
| --- | --- | --- | --- |
| `GET` | `/v1/approvals` | `read` | Ejecuciones detenidas esperando decisión |
| `POST` | `/v1/approvals/:run_id/grant` | `write` | Aprobar. Motivo obligatorio |
| `POST` | `/v1/approvals/:run_id/deny` | `write` | Denegar. Motivo obligatorio |

El motivo se escribe en la cadena junto al actor. Una petición sin motivo se
rechaza con `422 reason_required`.

## Secretos

| Método | Ruta | Scope | Propósito |
| --- | --- | --- | --- |
| `GET` | `/v1/secrets` | `read` | Solo metadatos: nunca un valor |
| `PUT` | `/v1/secrets/:name` | `write` | Crear o rotar |
| `DELETE` | `/v1/secrets/:name` | `write` | Eliminar |

No hay ningún endpoint que devuelva el valor de un secreto. No es un descuido.

## Exportación

:::note[Planificado]
:::

| Método | Ruta | Scope | Propósito |
| --- | --- | --- | --- |
| `GET` | `/v1/runs/:id/export` | `read` | Transmite el paquete de evidencia |
