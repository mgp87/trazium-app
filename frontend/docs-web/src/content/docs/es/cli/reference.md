---
title: Referencia de la CLI
description: Cada comando de trazium, sus flags y sus códigos de salida.
---

:::caution[Estado]
El core en Rust está en desarrollo de cara al lanzamiento del 4 de noviembre de
2026. Las páginas marcadas como **Planificado** describen una superficie
especificada pero todavía no disponible, para que puedas diseñar contra ella sin
llevarte sorpresas.
:::

La configuración vive en `~/.trazium/`. Todos los comandos aceptan `--json` para
salida legible por máquina y `--org <slug>` para elegir organización.

## `trazium login`

Abre el navegador para autenticarte y guarda un token con scopes.

```bash
trazium login
trazium login --token trz_live_…    # no interactivo, para CI
```

## `trazium push`

Canonicaliza y sube definiciones. Idempotente por hash.

```bash
trazium push                        # por defecto ./**/*.yaml
trazium push workflows/*.yaml
trazium push --dry-run              # imprime el hash sin subir nada
```

| Flag | Significado |
| --- | --- |
| `--dry-run` | Calcula e imprime hashes; no sube nada |
| `--json` | Emite `{name, hash, created}` por definición |

## `trazium promote`

Mueve el puntero de un entorno a un hash de definición.

```bash
trazium promote my-workflow --env prod
trazium promote my-workflow --env prod --hash b41f…9d2a
```

Se rechaza si la definición referencia un secreto que no existe en el entorno
de destino.

## `trazium runs`

Lista ejecuciones, o las sigue.

```bash
trazium runs
trazium runs --watch
trazium runs --workflow recruiting-screen --env prod --state failed
```

## `trazium verify`

Recorre la cadena de una ejecución y recalcula cada hash.

```bash
trazium verify <run_id>
trazium verify <run_id> --json
```

| Código | Significado |
| --- | --- |
| `0` | Todas las comprobaciones pasaron |
| `1` | Falló una; la primera discrepancia se nombra con su `seq` |
| `2` | La ejecución no se pudo leer (no existe, o sin permiso) |

## `trazium secrets`

Solo escritura. Una lectura devuelve metadatos, nunca un valor.

```bash
trazium secrets list
trazium secrets set slack_bot_token
trazium secrets rm legacy_crm_token
```

## `trazium export`

:::note[Planificado]
:::

```bash
trazium export <run_id> --out ./evidence/
```

Escribe `events.jsonl`, `payloads/` y `manifest.json`.
