---
title: Flujos en CI
description: Validar en cada pull request, subir y promover al fusionar, y tumbar un build si la evidencia se manipuló.
---

Tus flujos son ficheros de tu repositorio. Esta página convierte eso en un
despliegue: revisado en el pull request, subido al fusionar, promovido moviendo
un puntero, y verificable después por quien lo pida.

Todo lo de abajo es el binario `trazium` y el runner que ya uses. Todavía no hay
Action empaquetada y no te hace falta: la CLI es un único binario estático y la
API que llama es la misma que pueden llamar tus propios scripts.

Versión copiable de esta página: [`examples/gitops`](https://github.com/Trazium/trazium-app/tree/main/examples/gitops).

## Antes de empezar

Necesitas un token de API con los scopes que el pipeline usa de verdad:

| Paso | Scope |
| --- | --- |
| `validate` | ninguno — nunca sale de la máquina |
| `push` | `write` |
| `promote` | `deploy` |
| `verify` | `read` |

Pide un token con `write`, `deploy` y `read`. No uses un token `admin` en CI:
puede acuñar otros tokens, y un pipeline no tiene ninguna razón para eso.

Guárdalo como secreto del repositorio con el nombre `TRAZIUM_TOKEN`. La CLI lee
`TRAZIUM_TOKEN` y `TRAZIUM_API` del entorno antes que cualquier fichero de
configuración, así que el runner nunca escribe una credencial en disco.

## Instalar la CLI

```bash
curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
  | tar xz -C /usr/local/bin
trazium --version
```

En macOS cambia el target por `aarch64-apple-darwin` o `x86_64-apple-darwin`.
Cada archivo lleva su `.sha256` al lado.

## Validar en cada pull request

Este es el paso que se paga solo. `validate` ejecuta el propio parser y las
propias reglas del servidor contra los ficheros en disco — **sin red, sin token
y sin cuenta** — así que una definición que la API rechazaría falla en el pull
request y no en el despliegue.

```yaml
name: Flujos

on: [pull_request]

jobs:
  validate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Instalar Trazium
        run: |
          curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
            | tar xz -C /usr/local/bin
      - name: Validar definiciones
        run: trazium validate workflows/*.yaml
```

La salida es una línea por fichero con su hash, que es además cómo un revisor
distingue un cambio real de un reformateo:

```
ok    workflows/screening.yaml  9f3ac21b77de44107b1c…  screening
```

Si ese hash es el que producción ya apunta, el cambio es cosmético y no necesita
despliegue.

Ejecuta el mismo comando como hook de pre-push y el pull request casi nunca
llegará a fallar:

```bash
echo 'trazium validate workflows/*.yaml' > .git/hooks/pre-push
chmod +x .git/hooks/pre-push
```

## Subir y promover al fusionar

```yaml
name: Desplegar flujos

on:
  push:
    branches: [main]

jobs:
  deploy:
    runs-on: ubuntu-latest
    env:
      TRAZIUM_TOKEN: ${{ secrets.TRAZIUM_TOKEN }}
      TRAZIUM_API: https://api.trazium.com
    steps:
      - uses: actions/checkout@v4

      - name: Instalar Trazium
        run: |
          curl -fsSL https://github.com/Trazium/trazium-app/releases/latest/download/trazium-x86_64-unknown-linux-gnu.tar.gz \
            | tar xz -C /usr/local/bin

      - name: Subir definiciones
        run: trazium push workflows/*.yaml

      - name: Promover a producción
        run: trazium promote screening --env prod --def workflows/screening.yaml
```

Dos cosas que conviene saber de esa última línea:

`--def` acepta un hash **o una ruta**. Con una ruta calcula el hash del fichero
en local y promueve esa versión, así que el job no tiene que rascar el hash de
la salida del paso anterior.

Promover una versión que ya está viva no cambia nada y no registra nada. Un
pipeline que corre en cada merge no te llena el historial de promociones de
ruido, así que puedes promover sin condiciones.

## Volver atrás

Un rollback es una promoción apuntada hacia atrás. No hay nada que reconstruir,
porque la definición anterior nunca se borró:

```bash
trazium promote screening --env prod --def 9f3ac21b77de44107b1c…
```

Queda registrado exactamente igual que el despliegue que deshace: mismo evento,
misma cadena, mismo actor y misma marca de tiempo.

## Verificar evidencia en un pipeline

`verify` sale con código distinto de cero si hay divergencia, así que entra en
un build sin adaptaciones:

```yaml
      - name: Verificar la ejecución
        run: trazium verify "$RUN_ID"
        env:
          RUN_ID: ${{ inputs.run_id }}
```

Salir con `1` significa que un hash almacenado ya no coincide con su valor
recomputado, en un `seq` concreto, o que los bytes a los que apunta el payload
de un paso no son los que ese paso nombra. Cualquiera de las dos cosas es un
incidente de seguridad, no un test inestable: tumba el build e investiga.

El mismo comando verifica tu historial de promociones: cada `ref.updated` vive
en una cadena propia, así que "quién movió producción y cuándo" es evidencia y
no una tabla que alguien podría editar.

## Ver qué está vivo

```bash
trazium dash
```

Qué versión está en qué entorno, quién la movió y cuándo y — pulsando `v` — si
el registro sigue recomputando. Lee los mismos endpoints `/v1` de arriba y nada
más.

:::note[Planificado]
`--json` en todos los comandos, `trazium runs` para listar y seguir ejecuciones,
un barrido nocturno de evidencia construido sobre él, tap de Homebrew,
autocompletado de shell, y una Action de GitHub empaquetada que colapse
instalación y autenticación en una línea `uses:`.
:::
