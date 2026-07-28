---
title: Límites y cuotas
description: Las cotas bajo las que se ejecuta una ejecución, y qué pasa en el borde.
---

Los límites por ejecución existen para que ninguna ejecución degrade la
plataforma para el resto. Están escalonados por plan.

| Límite | Por defecto | Qué pasa al rebasarlo |
| --- | --- | --- |
| Tiempo de reloj por ejecución | 30 min | `run.failed { limit_exceeded }` |
| Payload por paso | 10 MB | `run.failed { limit_exceeded }` |
| Pasos por ejecución | 500 | `run.failed { limit_exceeded }` |
| Ejecuciones concurrentes | según plan | La ejecución espera; no falla |
| Ejecuciones al mes | según plan | Las nuevas se rechazan con `429` |
| Retención de evidencia | según plan | Se descarta la partición al vencer |

## Rebasar se explica, no se estrella

```json
{
  "event_type": "run.failed",
  "reason": "limit_exceeded",
  "limit": "max_step_payload_mb",
  "value": 11.4
}
```

El evento nombra el límite y el valor. Un límite que falla de forma opaca es
indistinguible de un bug, y la conversación de soporte cuesta más de lo que el
límite ahorró.

## Límites del sandbox

`code.custom` se ejecuta bajo sus propias cotas, independientes de las de la
ejecución:

| Cota | Por defecto |
| --- | --- |
| Interrupción de CPU | ~2 s |
| Memoria | 128 MB |
| Tiempo de reloj | 30 s |
| Red | ninguna |
| Sistema de ficheros | ninguno |

`while (true) {}` hace fallar limpiamente esa ejecución y no toca ninguna otra.

## Cotas de agente

Un nodo de agente está acotado dos veces: por `max_iterations` y por un
presupuesto en dinero. La que se alcance primero termina el bucle, y el motivo
queda registrado.

## La concurrencia es justa, no por orden de llegada

Un semáforo por tenant acotado por tu plan significa que un tenant no puede
consumir la capacidad de otro. Una ejecución detenida en `waiting_approval`
libera su cupo por completo.

## Almacenamiento de payloads

Los payloads que superan el umbral en línea van a almacenamiento de objetos
direccionado por contenido y se descargan bajo demanda con URLs firmadas. El
direccionamiento por contenido da deduplicación gratis: el mismo documento
adjunto a cien ejecuciones se guarda una vez.
