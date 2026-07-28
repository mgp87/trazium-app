---
title: Expresiones y plantillas
description: Cómo alcanza un nodo valores del disparador, de pasos anteriores y del almacén de secretos.
---

Cualquier cadena dentro de `config` puede interpolar con `{{ … }}`.

## Espacios de nombres

| Espacio | Resuelve a | Ejemplo |
| --- | --- | --- |
| `trigger` | El payload que inició la ejecución | `{{trigger.id}}` |
| `input` | La salida del nodo inmediatamente anterior | `{{input.score}}` |
| `steps` | La salida de cualquier nodo anterior, por id | `{{steps.screen.rationale}}` |
| `run` | Metadatos de la ejecución | `{{run.id}}`, `{{run.env}}` |
| `secrets` | El almacén de secretos, resuelto en memoria al ejecutar | `{{secrets.slack_bot_token}}` |

```yaml
config:
  url: https://api.example/applications/{{trigger.id}}
  channel: "#hiring-ops"
  token: "{{secrets.slack_bot_token}}"
```

## Los secretos no son una interpolación normal

`{{secrets.x}}` se deja intacto en la definición guardada y en el registro de
eventos. Solo se sustituye en memoria, justo antes de ejecutar el nodo, y el
valor resuelto se añade a la lista de denegación del logger durante el resto de
la ejecución. Consulta [Secretos](/es/concepts/secrets/).

Una definición que referencia un secreto inexistente en el entorno de destino no
se puede promover allí.

## Condiciones

`logic.branch` y `logic.filter` toman una expresión que evalúa a un booleano. Se
admiten operadores de comparación, booleanos y aritméticos sobre los espacios de
nombres de arriba:

```yaml
expression: score < 50 && input.country == "ES"
```

Una bifurcación emite dos salidas etiquetadas, `true` y `false`, y ambas aristas
quedan registradas: por qué camino fue una ejecución es evidencia, no un detalle
de implementación.

## Cuando necesitas código de verdad

Todo lo que una expresión no puede expresar va en un nodo `code.custom`, que se
ejecuta aislado con límites duros de CPU, memoria y tiempo, sin red ni sistema
de ficheros. Úsalo a propósito: una expresión se ve en un diff, y un script es
algo que alguien tiene que leer.

## Valores ausentes

Una referencia que no resuelve hace fallar el nodo en lugar de sustituir en
silencio por una cadena vacía. Un flujo que envía «Estimado ,» a un cliente es
peor que uno que se para.
