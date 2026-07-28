---
title: La cadena
description: Cómo se hashean los eventos, qué comprueba verify y por qué el estado se deriva en vez de guardarse.
---

## El estado es un fold

Casi todos los motores de flujos guardan una columna `status`. Trazium no. El
estado se deriva reproduciendo los eventos en orden de secuencia:

```
pending → running → waiting_approval → completed | failed | cancelled
```

No hay nada que mantener sincronizado, porque solo hay una cosa. La
recuperación, el replay y la evidencia salen de esa única decisión.

## Cómo se hashea un evento

```
event_hash = blake3( canon(event) || prev_hash )
```

`canon` produce la secuencia canónica de bytes sobre la que se hashea una
definición o un evento:

- las claves se ordenan lexicográficamente por punto de código, a cualquier
  profundidad;
- los números se normalizan, de modo que `1`, `1.0` y `1.00` son el mismo número;
- las cadenas se normalizan a NFC;
- el espacio en blanco insignificante no sobrevive.

SHA-256 se calcula junto a BLAKE3 para los manifiestos de exportación, porque
las herramientas de los auditores esperan SHA-256.

## Qué hace verify

`verify` recorre la cadena, recalcula cada hash y devuelve `ok` o la primera
discrepancia con su `seq`. Detecta tanto un campo manipulado en la base de datos
como un blob de payload manipulado en el almacenamiento de objetos, porque el
hash del payload está dentro del evento hasheado.

```
$ trazium verify 01J8F4QW7XKD3NPZ

  ✓ definition.resolve
  ✓ oversight.attest
  ✓ secrets.redact
  ✓ export.manifest
  ✖ chain.walk — discrepancia en seq 0144 (approval.granted)

  5 comprobaciones · 4 pasaron · 1 falló
$ echo $?
1
```

Un registro que solo sabe informar de éxitos no es un registro.

## Forma del almacenamiento

| Tabla | Propósito |
| --- | --- |
| `events` | La cadena. Particionada por mes. Rol de app: solo INSERT/SELECT |
| `chain_heads` | Último hash por ejecución, escrito en la misma transacción |
| `definitions` | Versiones inmutables de flujos y políticas, por hash |
| `refs` | Punteros de entorno; cada cambio emite `ref.updated` |

Los payloads que superan un umbral viven en almacenamiento de objetos
direccionado por contenido, no en la fila, y se descargan bajo demanda con URLs
firmadas.

## Exportación

Una exportación es `events.jsonl`, los payloads que referencia y
`manifest.json` con la cabeza de cadena y ambos digests. El JSONL entra directo
en `jq` o en Splunk, y el verificador Apache-2.0 independiente comprueba el
paquete sin ejecutar ni confiar en Trazium.
