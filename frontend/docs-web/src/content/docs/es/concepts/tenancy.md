---
title: Multi-tenencia y acceso
description: Aislamiento por debajo de la aplicación, scopes de token y qué puede y qué no puede hacer un auditor.
---

## El aislamiento lo impone la base de datos

Todas las tablas de datos llevan `tenant_id` con una política de row-level
security:

```sql
tenant_id = current_setting('app.tenant_id')
```

El middleware de la API emite `SET LOCAL app.tenant_id` en cada petición. La
CLI, la aplicación y los webhooks pasan por ese mismo middleware.

La consecuencia merece decirse con claridad: un bug de aplicación no es una
brecha de datos. El aislamiento no depende de que cada consulta se acuerde de
poner un `WHERE`.

## Scopes

| Scope | Permite |
| --- | --- |
| `read` | Listar y leer ejecuciones, eventos, definiciones, refs y metadatos de secretos |
| `write` | Subir definiciones, crear secretos, actuar sobre aprobaciones |
| `deploy` | Mover refs entre entornos |
| `admin` | Gestionar miembros y tokens |

Los scopes se combinan: un token de CI que sube y promociona necesita `write` y
`deploy`, y nada más.

## Roles

| Rol | Scopes |
| --- | --- |
| Propietario | Todos, más facturación |
| Administrador | `read`, `write`, `deploy`, `admin` |
| Desarrollador | `read`, `write`, `deploy` |
| Auditor | `read` |

Un auditor puede leer todos los registros y no modificar ninguno. Ese rol es la
razón por la que los planes no se cobran por puesto: añadir a la persona que
comprueba tu evidencia no debería ser nunca una decisión de coste.

## Tokens

El valor de un token se muestra una sola vez, al crearlo; solo se guarda un hash
argon2. No hay forma de recuperarlo: emite uno nuevo y revoca el viejo.

:::note[Planificado]
RBAC completo con roles a medida, inicio de sesión único por OIDC contra Entra,
Google u Okta, y una auditoría de las acciones del plano de control (quién
invitó a quién, quién emitió qué token, quién cambió un límite) son trabajo de
fase tres.
:::
