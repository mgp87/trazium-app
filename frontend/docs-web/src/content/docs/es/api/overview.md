---
title: Visión general de la API
description: Autenticación, scopes, multi-tenencia y errores de la API /v1.
---

:::caution[Estado]
El core en Rust está en desarrollo de cara al lanzamiento del 4 de noviembre de
2026. Las páginas marcadas como **Planificado** describen una superficie
especificada pero todavía no disponible, para que puedas diseñar contra ella sin
llevarte sorpresas.
:::

Todo lo que hace la CLI lo hace `/v1`; todo lo que hace la aplicación pasa por
esos mismos endpoints. No existe ninguna ruta interna privilegiada, y esa es la
única razón por la que no se puede escribir esquivando el registro.

URL base: `https://trazium.app/v1`

## Autenticación

Tokens Bearer, emitidos por organización:

```bash
curl https://trazium.app/v1/runs \
  -H "Authorization: Bearer trz_live_…"
```

El valor del token se muestra una sola vez, al crearlo; solo se guarda un hash
argon2.

## Scopes

| Scope | Permite |
| --- | --- |
| `read` | Listar y leer ejecuciones, eventos, definiciones, refs y metadatos de secretos |
| `write` | Subir definiciones, crear secretos, actuar sobre aprobaciones |
| `deploy` | Mover refs entre entornos |
| `admin` | Gestionar miembros y tokens |

El rol de auditor se corresponde con `read` a secas: puede leer todos los
registros y no modificar ninguno.

## Multi-tenencia

El aislamiento lo impone el row-level security de Postgres, por debajo de la
aplicación. El middleware emite `SET LOCAL app.tenant_id` en cada petición; la
CLI, la app y los webhooks pasan por el mismo middleware. Un bug de aplicación
no es una brecha de datos.

## Errores

Los errores son JSON con un código `error` estable:

```json
{ "error": "secret_missing", "message": "La definición referencia {{secrets.slack_bot_token}}, que no existe en prod." }
```

| Estado | Cuándo |
| --- | --- |
| `401` | Token ausente o inválido |
| `403` | El token no tiene el scope necesario |
| `404` | No existe, o no es visible para este tenant |
| `409` | Conflicto, como promocionar a un ref que se movió por debajo |
| `422` | La petición se entendió pero se rechazó; mira `error` |
| `429` | Límite de tasa |

## Límites

Las cotas por ejecución están escalonadas y se imponen: 30 minutos de reloj,
10 MB de payload por paso, 500 pasos. Rebasarlas termina la ejecución con
`run.failed {limit_exceeded}` nombrando el límite y el valor, en lugar de con un
crash genérico.
