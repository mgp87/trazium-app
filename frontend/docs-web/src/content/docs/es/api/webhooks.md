---
title: Webhooks
description: Recibir eventos en un flujo, y verificar que vienen de quien dicen.
---

Un nodo `trigger.webhook` da a un flujo una URL única, por flujo **y** por
entorno. Staging no puede recibir tráfico de producción por accidente.

## La URL

```
https://trazium.app/hooks/<flujo>/<entorno>/<ruta>
```

La ruta viene del `config.path` del nodo. La URL completa se muestra en la
aplicación, en la página del flujo, y la imprime:

```bash
trazium refs --env prod --json
```

## Verificación de firma

Con `hmac: true`, una entrega debe llevar una firma calculada sobre el cuerpo en
bruto usando el secreto nombrado en `config.secret`:

```
X-Trazium-Signature: sha256=<hex>
X-Trazium-Timestamp: <segundos unix>
```

La cadena firmada es `"<timestamp>.<cuerpo en bruto>"`. La verificación es de
tiempo constante, y una marca de tiempo fuera de una ventana pequeña se rechaza,
así que una entrega capturada no se puede reproducir más tarde.

Una entrega que no verifica se rechaza **antes** de iniciar una ejecución. Nada
entra en la cadena, porque no pasó nada.

```js
const signed = `${timestamp}.${rawBody}`
const expected = crypto.createHmac('sha256', secret).update(signed).digest('hex')
```

## Respuestas

| Estado | Significado |
| --- | --- |
| `202` | Aceptada; el id de la ejecución va en el cuerpo |
| `401` | Firma ausente o inválida |
| `404` | No hay ningún flujo en esa ruta y ese entorno |
| `409` | El entorno no tiene ninguna definición promovida |
| `429` | Límite de tasa, o cuota mensual de ejecuciones agotada |

Aceptar no es completar. La respuesta vuelve en cuanto la ejecución se admite;
obsérvala con `trazium runs --watch` o recupérala por id.

## Payload

El cuerpo pasa a ser el espacio de nombres `trigger`, accesible desde cualquier
nodo como `{{trigger.…}}`: consulta [Expresiones](/es/build/expressions/). Se
guarda como referencia de payload igual que cualquier otro, así que un cuerpo
grande no infla la fila.

## Reintentos

Envía los reintentos con la misma clave de idempotencia y Trazium no iniciará
una segunda ejecución:

```
X-Trazium-Idempotency-Key: <tu clave>
```

Sin ella, dos entregas son dos ejecuciones, que es el valor por defecto correcto
para un sistema cuyo trabajo es registrar lo que ocurrió de verdad.
