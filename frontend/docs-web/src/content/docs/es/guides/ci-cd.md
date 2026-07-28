---
title: Flujos en CI
description: Subir y promover al fusionar, y tumbar un build si la evidencia se manipuló.
---

La CLI es la vía de integración. Todo lo de abajo es `trazium` más el runner que
ya uses.

## Subir y promover al fusionar

```yaml
name: Desplegar flujos

on:
  push:
    branches: [main]

jobs:
  deploy:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Instalar Trazium
        run: curl -fsSL https://trazium.dev/install.sh | sh

      - name: Autenticarse
        run: trazium login --token "$TRAZIUM_TOKEN"
        env:
          TRAZIUM_TOKEN: ${{ secrets.TRAZIUM_TOKEN }}

      - name: Subir definiciones
        run: trazium push 'workflows/*.yaml' --json

      - name: Promover a producción
        run: trazium promote recruiting-screen --env prod
```

El token necesita `write` y `deploy`, y nada más.

## Enseñar el hash en una pull request

Como una definición es el hash de su forma canónica, puedes decirle a quien
revisa si un cambio es real antes de fusionar:

```yaml
      - name: ¿Qué subiría esto?
        run: trazium push 'workflows/*.yaml' --dry-run --json
```

Un cambio solo de formato imprime el hash al que el entorno ya apunta, que es la
respuesta honesta a «¿esto necesita un despliegue?».

## Verificar evidencia en un pipeline

`verify` sale con código distinto de cero cuando hay discrepancia, así que entra
en un build sin cambios:

```yaml
      - name: Verificar la evidencia de la ejecución
        run: trazium verify "$RUN_ID"
        env:
          RUN_ID: ${{ inputs.run_id }}
```

Salir con `1` significa que un hash almacenado ya no coincide con su valor
recalculado, en un número de secuencia concreto. Eso es un incidente de
seguridad, no un test inestable: tumba el build e investiga.

## Una comprobación nocturna de evidencia

```yaml
on:
  schedule:
    - cron: '0 6 * * *'

jobs:
  audit:
    runs-on: ubuntu-latest
    steps:
      - run: |
          trazium runs --env prod --since 24h --json \\
            | jq -r '.[].id' \\
            | xargs -I{} trazium verify {}
```

Cualquier discrepancia tumba el job. Sale barato de ejecutar, y significa que la
manipulación se encuentra en horas en lugar de en la auditoría.

:::note[Planificado]
Una GitHub Action oficial empaquetada, para que los pasos de instalación y
autenticación se reduzcan a una línea `uses:`.
:::
