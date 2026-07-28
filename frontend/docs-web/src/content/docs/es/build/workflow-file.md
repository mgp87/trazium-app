---
title: El fichero de flujo
description: El YAML que versionas, qué significa cada clave y qué se hace con él.
---

El YAML es la fuente de la verdad versionable: el artefacto que revisas en una
pull request y guardas en git. Internamente siempre se transforma, a JSON/JSONB
en Postgres y a structs de Rust en el core, por seguridad de tipos.

## Forma

```yaml
version: 1
name: recruiting-screen

nodes:
  - id: inbound
    type: trigger.webhook
    position: { x: 0, y: 120 }
    config:
      path: /hooks/applications
      hmac: true

  - id: screen
    type: model.agent
    position: { x: 520, y: 120 }
    config:
      provider: anthropic
      model: claude-sonnet-5
      max_iterations: 6
      budget_usd: 0.5
      tools:
        - score_candidate

  - id: gate
    type: logic.branch
    position: { x: 780, y: 120 }
    config:
      expression: score < 50

  - id: approve
    type: approval
    position: { x: 1040, y: 24 }
    config:
      assignee: recruiting@example.com
      question: ¿Rechazar a este candidato?

edges:
  - { from: inbound, to: screen }
  - { from: screen, to: gate }
  - { from: gate, to: approve, when: "true" }
```

## Claves

| Clave | Obligatoria | Notas |
| --- | --- | --- |
| `version` | sí | Versión del esquema. Hoy, `1` |
| `name` | sí | Tipo slug, único por organización |
| `nodes[].id` | sí | Único en la definición; lo referencian las aristas |
| `nodes[].type` | sí | Ver la [referencia de nodos](/es/build/nodes/) |
| `nodes[].position` | sí | Coordenadas del lienzo, parte de la definición |
| `nodes[].config` | depende | Claves según el tipo de nodo |
| `edges[].from`, `edges[].to` | sí | Ids de nodo |
| `edges[].when` | solo bifurcación | De qué salida etiquetada sale la arista |

### Por qué la posición va en el fichero

La definición es lo que el sistema ejecutó **y** lo que un revisor miró. Si la
disposición viviera fuera, esas dos cosas podrían discrepar, y un diff no
mostraría que alguien reorganizó el grafo. Por eso mover un nodo cambia el hash.

## Qué pasa al hacer push

1. Se parsea el fichero.
2. El documento parseado —no el fichero— se canonicaliza: las claves se ordenan,
   los números se normalizan, las cadenas pasan a NFC y el espacio en blanco
   insignificante no sobrevive.
3. Los bytes canónicos se hashean con BLAKE3. Ese hash **es** la definición.
4. La inserción es idempotente por hash, así que subir el mismo contenido dos
   veces no hace nada.

Reindentar un fichero no crea una versión nueva. Cambiar un valor sí.

## Validación

Se rechaza antes de aceptarse:

- sin disparador, o con más de uno;
- un nodo inalcanzable desde el disparador;
- una referencia a un secreto que no existe en el entorno de destino.

El editor ejecuta las mismas comprobaciones en el navegador, así que el botón de
subir se deshabilita antes de que la API tenga que decir que no.

```bash
trazium push --dry-run    # imprime el hash, no sube nada
```
