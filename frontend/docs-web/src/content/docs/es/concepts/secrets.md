---
title: Secretos y credenciales
description: Cómo se guardan los valores, cuándo se resuelven y por qué no hay ningún endpoint que devuelva uno.
---

## La regla

El valor de un secreto nunca llega en claro a la base de datos, al registro de
eventos ni a los logs internos. Lo que el log registra es la referencia:

```yaml
token: "{{secrets.slack_bot_token}}"
```

## Resolución

Los valores se resuelven en memoria justo antes de que el nodo se ejecute, nunca
antes. Cada valor descifrado se registra en la lista de denegación del logger
durante toda la ejecución, de modo que la censura funciona **por valor** además
de por patrón: un secreto que se cuele en la respuesta de un modelo sigue
censurándose a la salida.

## Almacenamiento

Cifrado de sobre, en tres capas:

1. una clave maestra desde el entorno o un fichero,
2. una clave de datos por tenant, cifrada con la maestra,
3. el valor en sí, AES-256-GCM bajo la clave de datos.

Rotar la clave maestra vuelve a envolver las claves de datos sin tocar los
textos cifrados.

## Solo escritura, a propósito

| Operación | Resultado |
| --- | --- |
| `GET /v1/secrets` | Metadatos: nombre, tipo, proveedor, quién lo actualizó y último uso |
| `PUT /v1/secrets/:name` | Crear o rotar |
| `DELETE /v1/secrets/:name` | Eliminar |

No hay ningún endpoint que devuelva un valor y, por tanto, ningún botón de
«mostrar» en la aplicación. No es un descuido: un valor que se puede volver a
leer es un valor que puede exfiltrar cualquier cosa con un token `read`.

```bash
trazium secrets list
trazium secrets set slack_bot_token      # pregunta, nunca lo toma como argumento
trazium secrets rm legacy_crm_token
```

## La promoción se bloquea si falta un secreto

Una definición que referencia `{{secrets.x}}` no se puede promover a un entorno
donde `x` no existe. Un despliegue roto es un push rechazado, no una ejecución
que falla a las tres de la mañana.

## BYOK

Las credenciales de proveedor de modelos funcionan igual. Trazium nunca revende
inferencia: las llamadas van directas al proveedor que elegiste, con tu clave y
bajo los términos de ese proveedor. El evento registra la cadena del modelo que
el proveedor devolvió realmente, que no siempre es la que pediste.
