---
title: Definiciones y refs
description: Direccionamiento por contenido, entornos como punteros y por qué se puede rechazar una promoción.
---

## Un flujo es un hash

Una definición se identifica por el hash de su forma canónica. Dos ficheros
YAML que solo difieren en el formato producen la misma definición. La inserción
es idempotente por hash, así que `push` se puede repetir sin miedo.

## Un entorno es un puntero

`prod`, `staging` y `dev` son `refs`: punteros con nombre a un hash.

```
$ trazium promote recruiting-screen --env prod
  ref prod  8c04…71fe → b41f…9d2a
  event ref.updated  actor user:you
```

Mover un puntero es un evento que lleva quién lo movió, cuándo y desde dónde.
Hacer rollback es volver a moverlo: no hay una ruta de rollback aparte ni un
registro de rollback aparte.

## Una promoción se puede rechazar

La promoción se bloquea cuando una definición referencia un secreto que no
existe en el entorno de destino. Un despliegue roto es un push rechazado, no una
ejecución fallida que descubres a las tres de la mañana.

## Las posiciones forman parte de la definición

El editor visual guarda las coordenadas de los nodos dentro de la definición.
Mover un nodo en el lienzo cambia por tanto el hash. Es deliberado: la
definición es lo que el sistema ejecutó *y* lo que un revisor miró, y esas dos
cosas no deberían poder discrepar.

## Políticas y arnés

:::note[Planificado]
Las políticas y el marco de control de agentes son superficies de fase 2.
:::

Las políticas son a su vez definiciones direccionadas por contenido —
presupuesto, herramientas permitidas, disparadores de aprobación, patrones
denegados—, evaluadas por un evaluador auditable en Rust, vinculadas por ref y
combinadas org → entorno → flujo con «gana la más restrictiva».

El marco de control del agente es un bloque dentro de un nodo de agente: lista de
herramientas permitidas con esquemas de argumentos validados *antes* de
ejecutar la herramienta, guardas de salida, política de reintentos y condiciones
de parada. Un marco de control distinto es un hash de definición distinto, así que la ejecución fija exactamente cuál la gobernó.
