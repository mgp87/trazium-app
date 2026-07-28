---
title: Ejecuciones
description: Cómo se planifica una ejecución, qué significan sus estados y qué pasa cuando algo va mal.
---

Una ejecución es una ejecución de una definición, del disparador a un estado
terminal.

## El estado se deriva

```
pending → running → waiting_approval → completed | failed | cancelled
```

No hay columna `status`. El estado es un fold sobre los eventos de la ejecución
en orden de secuencia, y por eso la recuperación, el replay y la evidencia salen
del mismo mecanismo: consulta [La cadena](/es/concepts/chain/).

| Estado | Significado |
| --- | --- |
| `pending` | Reclamada pero no iniciada |
| `running` | Ejecutando un paso |
| `waiting_approval` | Detenida esperando decisión humana, sin ocupar cupo |
| `completed` | Llegó al final del grafo |
| `failed` | Un nodo falló, o se rebasó un límite |
| `cancelled` | Detenida cooperativamente por una persona |

## Planificación

El trabajo se reclama directamente desde Postgres con
`SELECT … FOR UPDATE SKIP LOCKED`. No hay Redis: una sola dependencia con estado
significa una sola historia de backup y un solo simulacro de restauración.

La equidad es un semáforo por tenant acotado por la concurrencia de tu plan. Un
tenant en su límite deja de reclamar trabajo; no puede colarse ni dejar sin comer
a sus vecinos. Una ejecución detenida en `waiting_approval` libera su cupo por
completo, así que un flujo esperando dos días a una persona no cuesta nada.

## Recuperación

Al arrancar, el runtime busca ejecuciones cuyo último evento no sea terminal y
reanuda desde el último paso completado. No hay pasada de reconciliación
comparando una columna de estado contra la realidad, porque el log es la
realidad.

Cuando reanudar no es seguro —un tipo de nodo que no puede reejecutarse de forma
idempotente— eso se documenta por tipo de nodo en lugar de suponerse.

## Cancelación y pausa

Ambas son cooperativas: una señal de control que se comprueba entre pasos, y
entre iteraciones del bucle del agente. El resultado es una parada limpia en el
siguiente punto de control en lugar de un kill, y el evento lleva el actor y el
motivo.

```bash
trazium runs cancel <run_id> --reason "sustituida por una nueva ejecución"
```

## Replay

Desde la línea temporal de una ejecución puedes relanzar exactamente desde el
paso que falló, con el estado que tenía en ese punto. Ese estado es el fold hasta
ese número de secuencia, no una instantánea que alguien se acordó de tomar.

## Cuando se rebasa un límite

La ejecución termina con `run.failed { limit_exceeded }` nombrando el límite y el
valor, no con un crash genérico. Un límite que falla de forma opaca es
indistinguible de un bug. Consulta [Límites](/es/operate/limits/).
