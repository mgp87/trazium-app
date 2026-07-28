---
title: Inicio rápido
description: Inicia sesión, sube una definición, promociónala, observa una ejecución y verifícala.
---

:::caution[Estado]
El core en Rust está en desarrollo de cara al lanzamiento del 4 de noviembre de
2026. Las páginas marcadas como **Planificado** describen una superficie
especificada pero todavía no disponible, para que puedas diseñar contra ella sin
llevarte sorpresas.
:::

## Instalación

```bash
# Los binarios de macOS y Linux se publican en GitHub Releases
curl -fsSL https://trazium.dev/install.sh | sh
trazium --version
```

La configuración vive en `~/.trazium/`.

## El bucle de trabajo

```bash
trazium login
trazium push                      # glob de YAMLs → definiciones (hash inmutable)
trazium promote my-workflow --env prod
trazium runs --watch
trazium verify <run_id>           # códigos de salida aptos para CI
```

## Tu primera definición

```yaml
version: 1
name: recruiting-screen
nodes:
  - id: inbound
    type: trigger.webhook
    config:
      path: /hooks/applications
      hmac: true
  - id: screen
    type: model.agent
    config:
      provider: anthropic
      model: claude-sonnet-5
      max_iterations: 6
      budget_usd: 0.5
  - id: approve
    type: approval
    config:
      assignee: recruiting@example.com
      question: ¿Rechazar a este candidato?
edges:
  - { from: inbound, to: screen }
  - { from: screen, to: approve }
```

Súbela:

```bash
$ trazium push recruiting-screen.yaml
  definition b41f…9d2a  created
```

El hash es sobre la *forma canónica*, así que reindentar el fichero no crea una
definición nueva. Subir el mismo contenido dos veces no hace nada.

Apunta producción a ella:

```bash
$ trazium promote recruiting-screen --env prod
  ref prod  8c04…71fe → b41f…9d2a
  event ref.updated  actor user:you
```

## Verificar en CI

`verify` sale con código distinto de cero cuando hay discrepancia, así que entra
en un pipeline sin cambios:

```yaml
- name: Verificar la evidencia de la ejecución
  run: trazium verify ${{ env.RUN_ID }}
```
