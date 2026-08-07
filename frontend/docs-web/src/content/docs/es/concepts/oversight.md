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

## Quién responde por el sistema

La supervisión dice que hubo un humano en el bucle. La responsabilidad dice qué
humano responde por el sistema, y no son el mismo registro. A un comité no se le
puede llamar ante un regulador, no explica una decisión ante un tribunal y se
disuelve en la responsabilidad diluida justo en el momento para el que se
formó. Lo que la cadena sí puede demostrar es un nombre.

Lo que existe hoy es el actor en cada decisión: una aprobación, una denegación,
una cancelación y una promoción llevan cada una la persona que la hizo y el
motivo que dio. En la cadena no hay decisiones anónimas.

:::note[Planificado]
La responsabilidad nominal por definición y entorno es una superficie de M17.
Nada de lo de abajo está disponible todavía; se especifica para que puedas
construir contra ello.
:::

El modelo planificado añade cuatro piezas, cada una una definición corriente
—YAML, canon, hash— para que ninguna sea una segunda fuente de verdad:

- **`accountable`** — una persona con nombre que responde por una definición en
  un entorno, con vigencia y delegación que caduca. El bloque `raci` se canoniza
  con la definición, así que cambiar quién responde cambia el `def_hash`. La
  responsabilidad no se puede asignar a un grupo, a un buzón ni a un rol
  vacante: ese es el fallo contra el que se construye, no un caso límite.
- **Un gate de firma en la promoción** — una definición de alto riesgo llega a
  producción solo tras firmar su evaluación de impacto contra ese `def_hash`
  exacto. El evento de firma precede al de promoción en la misma cadena, y
  `verify` comprueba ese orden. Firmar a posteriori no está restringido: es
  imposible, y el intento queda registrado.
- **`veto_authority`** — quién puede accionar el interruptor de parada, en qué
  alcance y con qué suplente nominal. Se comprueba antes de que actúe y se
  escribe en el evento de parada, de modo que una parada nombra a la persona y
  la autoridad que tenía en ese instante.
- **Un catálogo de control convergente** — un control mapeado a la vez sobre el
  Reglamento de IA, ISO/IEC 42001, RGPD, NIS2 y DORA, con la cobertura calculada
  desde el log en vez de declarada en una casilla. Un único evento de aprobación
  humana es evidencia para varios regímenes sin registrarse varias veces.

Trazium no está certificado y no certifica a nadie. Produce la evidencia de que
los controles se ejecutaron de verdad, que es la parte que no se puede montar la
semana antes de una auditoría.

Para el mapa completo artículo por artículo, consulta la
[checklist de evidencia del Reglamento Europeo de IA](https://trazium.ai/es/eu-ai-act-checklist).
