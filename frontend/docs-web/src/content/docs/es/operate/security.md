---
title: Seguridad
description: Qué protege el registro, los valores que contiene y el perímetro alrededor de una ejecución.
---

## El registro

- La tabla de eventos es de solo anexado **por grant**: el rol de aplicación no
  tiene `UPDATE` ni `DELETE`. Eso se comprueba en CI, no se supone.
- Cada evento se hashea sobre su forma canónica y la de su predecesor, así que
  un cambio en cualquier fila invalida todo lo posterior.
- `chain_heads` se escribe en la misma transacción que el evento al que apunta,
  y eso es lo que hace atómico un append.

## Multi-tenencia

Row-level security en todas las tablas de datos, con `SET LOCAL app.tenant_id`
emitido por el middleware en cada petición. El aislamiento vive por debajo de la
aplicación, así que un bug de aplicación no es una brecha de datos. Consulta
[Multi-tenencia](/es/concepts/tenancy/).

## Secretos

Cifrado de sobre: clave maestra, clave de datos por tenant, AES-256-GCM por
valor. Se resuelven en memoria justo antes de usarse, se registran en la lista
de denegación del logger durante toda la ejecución y ningún endpoint los
devuelve. Consulta [Secretos](/es/concepts/secrets/).

## Tokens

Hasheados con argon2. El valor se muestra una sola vez al crearlo y no se puede
recuperar. Los scopes son de mínimo privilegio por diseño: consulta
[Multi-tenencia](/es/concepts/tenancy/).

## Código no confiable

Las transformaciones del cliente se ejecutan en un sandbox de JavaScript
embebido con interrupción de CPU, techo de memoria, cota de tiempo, sin red y
sin sistema de ficheros. El manejador de interrupción del intérprete es lo que
da una cota de CPU limpia en lugar de un worker colgado.

## Webhooks

Cada disparador de webhook tiene una URL única por flujo **y** por entorno, con
verificación de firma HMAC opcional. Una entrega cuya firma no verifica se
rechaza antes de iniciar una ejecución. Consulta [Webhooks](/es/api/webhooks/).

## Transporte y cabeceras

TLS en todo. Cabeceras de seguridad, límites de tasa y protección frente a bots
delante de la API y de la aplicación. La aplicación no es indexable y envía
`noindex` en el meta, en la cabecera y en `robots.txt`.

## Antes del lanzamiento

Límites de tasa, cabeceras de seguridad, protección antiabuso en el registro,
`cargo audit` y `pnpm audit` en CI, y una checklist OWASP archivada con fecha:
ese archivo sirve además como nuestra propia evidencia para el CRA.

## Reportar algo

Escribe a **hello@trazium.ai**. Si has encontrado la manera de escribir
esquivando el registro, dilo sin rodeos y lo trataremos como la clase de bug más
grave que existe: es la única propiedad sobre la que descansa todo el producto.
