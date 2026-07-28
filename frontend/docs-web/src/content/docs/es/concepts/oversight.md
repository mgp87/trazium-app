---
title: Supervisión humana
description: La taxonomía del artículo 14 del Reglamento Europeo de IA, registrada como eventos.
---

El Reglamento pide evidencia de que una persona podía supervisar el sistema, y
lo hizo. Trazium registra la supervisión como eventos de primera clase, no como
una línea de log escrita al lado del trabajo de verdad.

## Los tres modos

| Modo | Qué significa | Nodo |
| --- | --- | --- |
| Humano en el bucle | La ejecución se detiene y espera una decisión | `approval` |
| Humano sobre el bucle | La ejecución avanza mientras alguien puede intervenir | `oversight.hotl` |
| Humano al mando | Una persona con nombre tiene autoridad para anular o parar | `oversight.hic` |

Una ejecución detenida en aprobación no ocupa cupo de concurrencia. Un flujo
esperando a una persona durante dos días no cuesta nada.

## Cada transición lleva actor y motivo

La cancelación y la pausa son cooperativas: una señal de control que se comprueba
entre pasos, y entre iteraciones del bucle del agente, produciendo una parada
limpia en el siguiente punto de control en vez de un kill. El evento registra
quién lo pidió y por qué.

```json
{
  "seq": 144,
  "event_type": "approval.granted",
  "step": "approve",
  "actor": "user:d.okoye",
  "reason": "Transcripción revisada; resultado coherente con el brief del puesto.",
  "payload_hash": "5ad9…c410",
  "prev_hash": "a19c…0517"
}
```

La supervisión humana solo es evidencia si alterarla es detectable. Para eso
está la cadena.

## Interruptor de parada

:::note[Planificado]
El interruptor de parada jerárquico es una superficie de fase 2.
:::

El interruptor es jerárquico —flujo, entorno u organización entera— y drena la
cola y bloquea nuevos lanzamientos hasta un rearmado explícito en dos pasos con
motivo obligatorio.

## Transparencia y registro de riesgos

`oversight.transparency` registra que se informó a una persona de que trataba
con un sistema de IA (artículo 50). `oversight.risk_log` escribe un riesgo, una
mitigación, un incidente o una modificación sustancial en el registro
(artículos 9 y 12).

Para el mapa completo artículo por artículo, consulta la
[checklist de evidencia del Reglamento Europeo de IA](https://trazium.ai/es/eu-ai-act-checklist).
