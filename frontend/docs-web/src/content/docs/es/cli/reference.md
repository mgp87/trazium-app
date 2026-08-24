---
title: Referencia de la CLI
description: Cada comando de trazium, sus flags y sus códigos de salida.
---

La CLI es un único binario estático que habla con `/v1` usando un token. No hay
vía privilegiada: todos los comandos de abajo son peticiones que podrían hacer
tus propios scripts.

Lo marcado como **Planificado** está especificado pero todavía no disponible,
para que puedas diseñar contra ello sin llevarte sorpresas.

## Instalación

```bash
curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
  | tar xz -C /usr/local/bin
```

En macOS: `aarch64-apple-darwin` o `x86_64-apple-darwin`. Cada archivo lleva su
`.sha256` al lado.

## Configuración

`~/.trazium/config.json`, escrito con permisos `600` por `trazium login`.

`TRAZIUM_TOKEN` y `TRAZIUM_API` ganan al fichero cuando están definidos, así que
CI lee su credencial de su propio gestor de secretos y no escribe ninguna en
disco.

## Códigos de salida

| Código | Significado |
| --- | --- |
| `0` | Lo que se pidió ocurrió |
| `1` | No ocurrió — un fichero que no valida, una petición rechazada, una ejecución cuya cadena diverge |
| `2` | Los argumentos no eran utilizables (error de uso de clap) |

## `trazium login`

Guarda un token para esta máquina, después de comprobar que funciona.

```bash
trazium login --token trz_api_9f3a…
trazium login --token trz_api_9f3a… --api https://api.trazium.com
TRAZIUM_TOKEN=trz_api_9f3a… trazium login      # lee el token del entorno
```

Un pipeline no lo necesita: define `TRAZIUM_TOKEN` y el resto de comandos
funciona.

## `trazium whoami`

A qué organización pertenece este token y qué puede hacer.

```bash
trazium whoami
# Acme Talent (acme) — scopes: read, write, deploy
```

## `trazium validate`

El propio parser y las propias reglas del servidor, contra ficheros en disco.
**Sin red, sin token y sin cuenta** — que es lo que lo convierte en el hook de
pre-push natural.

```bash
trazium validate workflows/*.yaml
```

Una línea por fichero, con el hash con el que se guardaría:

```
ok    workflows/screening.yaml  9f3ac21b77de44107b1c…  screening
```

Sale con `1` si algún fichero falla, y dice cuál y por qué: un tipo de nodo
desconocido, una arista que apunta a un nodo inexistente, más de un trigger, un
nodo inalcanzable desde el trigger, o YAML que no parsea, con su línea.

## `trazium push`

Canonicaliza y sube definiciones. Idempotente por hash: subir un fichero sin
cambios no crea una versión nueva.

```bash
trazium push workflows/*.yaml
```

Todos los ficheros o ninguno — cada uno se valida en local antes de enviar nada,
así que un conjunto en el que el tercero está roto no deja dos subidos.

Imprime el hash almacenado, el nombre de la definición y el fichero del que
salió. Si el hash que guardó el servidor difiere alguna vez del que calcula esta
versión de la CLI para el mismo fichero, `push` se niega en voz alta en lugar de
dejarte con dos versiones de una misma definición.

Requiere `write`.

## `trazium promote`

Mueve el puntero de un entorno a una versión.

```bash
trazium promote screening --env prod --def workflows/screening.yaml   # por ruta
trazium promote screening --env prod --def 9f3ac21b77de44107b1c…      # por hash
```

`--def` acepta un hash o una ruta; con una ruta calcula el hash en local, así que
un pipeline que acaba de subir no tiene que rascar la salida del paso anterior.

Promover la versión que ya está viva no cambia nada y no registra nada. Un
rollback es este mismo comando apuntando al hash anterior, registrado igual que
el despliegue que deshace.

Requiere `deploy`.

## `trazium verify`

Recorre la cadena de una ejecución, recomputa cada hash y vuelve a hashear los
bytes a los que apunta el payload de cada evento.

```bash
trazium verify <run_id>
```

```
run 0f0e…  chain head 6e46dd10defc
  ok    chain.walk       1000 events recompute from the first forward
  ok    payload.rehash   1000 payloads match their hash
```

Salir con `1` nombra la primera divergencia con su `seq`. Las dos comprobaciones
están separadas porque cazan cosas distintas: una fila editada en la base de
datos rompe el recorrido, mientras que un payload reescrito en el almacenamiento
de objetos deja la cadena intacta y solo falla el rehash.

Requiere `read`.

## `trazium dash`

Qué está vivo, quién lo movió y si el registro sigue cuadrando.

```bash
trazium dash
```

| Tecla | Hace |
| --- | --- |
| `↑` `↓` / `k` `j` | Selecciona una versión; el pipeline resalta dónde está viva |
| `v` | Verifica el historial de promociones |
| `r` | Recarga |
| `q` | Sale |

Compuesto enteramente con `/v1/me`, `/v1/environments`, `/v1/refs`,
`/v1/definitions` y el endpoint de eventos — no existe ningún endpoint para esta
pantalla.

## `trazium runs`

:::note[Planificado]
Listar y seguir ejecuciones. Llega con el motor.
:::

```bash
trazium runs --watch
trazium runs --workflow screening --env prod --state failed
```

## `trazium secrets`

:::note[Planificado]
Solo escritura. Una lectura devuelve metadatos, nunca un valor.
:::

```bash
trazium secrets list
trazium secrets set slack_bot_token
```

## `trazium export`

:::note[Planificado]
Escribe `events.jsonl`, `payloads/` y `manifest.json` — el paquete de evidencia
que un auditor puede comprobar sin ejecutar Trazium.
:::

```bash
trazium export <run_id> --out ./evidence/
```

## Flags planificadas

`--json` en todos los comandos, `--org <slug>` para elegir organización,
`--dry-run` en `push`, tap de Homebrew y autocompletado de shell.
