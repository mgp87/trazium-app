---
title: Referencia de eventos
description: Cada tipo de evento, cuándo se emite y qué lleva su payload.
---

Los eventos son el producto. Todo lo demás es una proyección de ellos.

## Sobre

Todo evento, sea del tipo que sea, lleva el mismo sobre:

```json
{
  "seq": 144,
  "run_id": "01J8F4QW7XKD3NPZ",
  "event_type": "approval.granted",
  "actor": "user:d.okoye",
  "node": "approve",
  "payload_hash": "5ad9…c410",
  "prev_hash": "a19c…0517",
  "event_hash": "7e21…b8cf",
  "created_at": "2026-07-24T09:16:41Z"
}
```

| Campo | Significado |
| --- | --- |
| `seq` | Posición en la cadena de la ejecución. Los huecos son imposibles; la discrepancia es detectable |
| `actor` | Quién o qué lo causó: `user:…`, `node:…`, `provider:…`, `trigger:…`, `runtime` |
| `payload_hash` | Hash del payload, que puede vivir en almacenamiento de objetos |
| `prev_hash` | El `event_hash` del predecesor |
| `event_hash` | `blake3(canon(event) ‖ prev_hash)` |

## Ciclo de vida

| Tipo | Se emite cuando |
| --- | --- |
| `run.started` | Un disparador se activa y la ejecución se admite |
| `run.completed` | El grafo llegó a su final |
| `run.failed` | Un nodo falló, o se rebasó un límite |
| `run.cancelled` | Una persona la detuvo cooperativamente |

`run.failed` lleva `reason`; si es por un límite, lleva además `limit` y
`value`.

## Nodos

| Tipo | Se emite cuando |
| --- | --- |
| `node.started` | Un nodo empieza |
| `node.completed` | Un nodo termina |
| `http.request` / `http.response` | Una llamada saliente y su resultado |
| `secret.resolved` | Una referencia a secreto se materializó en memoria |

Los cuerpos de petición y respuesta son referencias de payload, no valores en
línea.

## Modelo y agente

| Tipo | El payload lleva |
| --- | --- |
| `llm.request` | Cadena de modelo solicitada, hash del prompt, lista de herramientas, tokens máximos |
| `llm.response` | **El modelo que el proveedor devolvió realmente**, recuento de tokens, latencia, hash de la respuesta |
| `agent.decision` | Iteración, herramienta, hash de argumentos, razonamiento |

La distinción entre el modelo pedido y el devuelto es deliberada: los
proveedores usan alias y actualizan en silencio, y «qué modelo decidió esto» es
una pregunta que un auditor va a hacer.

## Supervisión

| Tipo | El payload lleva |
| --- | --- |
| `approval.requested` | Paso, responsable, la pregunta planteada a la persona |
| `approval.granted` | Actor y **motivo**, que es obligatorio |
| `approval.denied` | Actor y motivo |

## Plano de control

| Tipo | Se emite cuando |
| --- | --- |
| `ref.updated` | Un puntero de entorno se movió. Lleva `from`, `to`, `actor` |

## Cómo leerlos

```bash
trazium runs events <run_id> --json
```

```http
GET /v1/runs/:id/events
```

Los eventos vuelven en orden de secuencia. Son la entrada de `verify`, y son lo
que contiene una exportación: consulta [Evidencia](/es/concepts/evidence/).
