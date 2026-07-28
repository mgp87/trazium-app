---
title: Instalación
description: Instala la CLI, autentícate y sabe dónde vive la configuración.
---

:::caution[Estado]
El core en Rust está en desarrollo. Las páginas y secciones marcadas como
**Planificado** están especificadas pero todavía no disponibles.
:::

## La CLI

Los binarios de macOS y Linux se publican en GitHub Releases.

```bash
curl -fsSL https://trazium.dev/install.sh | sh
trazium --version
```

Después llegará un tap de Homebrew. Windows no es un objetivo para el
lanzamiento; usa WSL.

## Autenticarse

```bash
trazium login
```

Abre el navegador y, si todo va bien, escribe un token con scopes en
`~/.trazium/`. En CI, sáltate el navegador y pasa el token directamente:

```bash
trazium login --token "$TRAZIUM_TOKEN"
```

Emite ese token desde la aplicación, en **Tokens de API**, con el scope más
estrecho que sirva: `read` para un paso de verificación, `deploy` solo donde un
pipeline mueva de verdad un puntero. Consulta
[Multi-tenencia y acceso](/es/concepts/tenancy/).

## Dónde vive cada cosa

| Ruta | Qué |
| --- | --- |
| `~/.trazium/config.toml` | Organización seleccionada, entorno por defecto, host de la API |
| `~/.trazium/credentials` | Almacén de tokens, `0600` |

Ambos son por usuario. Nada de un flujo vive aquí: las definiciones viven en tu
repositorio, que es justo el sentido.

## Comprobar la instalación

```bash
trazium runs --limit 1
```

Una lista vacía es un éxito: significa que te autenticaste y que la organización
resolvió. Un problema de autenticación sale con código `2`, no `1`: consulta la
[referencia de la CLI](/es/cli/reference/).
