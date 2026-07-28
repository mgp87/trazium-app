---
title: Exportar registros a tu SIEM
description: Enviar el registro de eventos de Trazium a Splunk, Elastic, Datadog, Sentinel o cualquier colector OpenTelemetry sin romper la cadena de la que salió.
---

Todo lo que emite Trazium es un único registro de eventos de solo anexado y
encadenado por hash. La mayoría de organizaciones ya tienen un sitio donde
aterrizan los registros de todo lo demás, y un registro de gobernanza que solo
existe en la consola de un proveedor es un registro que nadie lee hasta que lo
pide un auditor.

Así que el registro se exporta, de forma continua, en las formas que aceptan
esas plataformas.

## Qué puede salir

| Flujo | Contenido |
| --- | --- |
| `run.events` | Todos los eventos de todas las cadenas: tipo, actor, nodo, marcas de tiempo, hash de carga, hash anterior, hash de evento |
| `audit` | Inicios de sesión, emisión y revocación de tokens, cambios de miembros y roles, escrituras de secretos, cambios de límites |
| `refs` | Promociones y reversiones: qué hash de definición entró en qué entorno, por quién y con qué motivo declarado |
| `oversight` | Aprobaciones solicitadas, concedidas y denegadas, con el texto del motivo y quién decidió |
| `verify` | Cada verificación, su veredicto y el número de secuencia de la primera divergencia cuando la hay |

Los **hashes** de carga siempre salen. Los **cuerpos** de carga son opcionales
por flujo y por entorno, porque una carga puede contener datos personales y la
retención de tu SIEM rara vez es la retención que prometiste a un interesado.
Consulta [Evidencia](/es/concepts/evidence/) para ver qué implica eso en el
borrado.

## Destinos

:::note[Planificado]
La exportación está especificada y todavía no disponible. Hoy la vía soportada
son los endpoints de eventos de la API: consulta [Eventos](/es/api/events/) para
ver el feed por cursor sobre el que se construyen estos destinos.
:::

| Destino | Transporte |
| --- | --- |
| Colector OpenTelemetry | OTLP/HTTP, señal de logs: la vía hacia todo lo que hable OTel |
| Splunk | HTTP Event Collector |
| Elastic / OpenSearch | API bulk, un documento por evento |
| Datadog | Ingesta de logs |
| Microsoft Sentinel | Ingesta de Log Analytics |
| Syslog | RFC 5424 sobre TLS |
| Almacenamiento de objetos | JSON por líneas a S3, GCS, Azure Blob o MinIO |

```yaml
# trazium.yaml
export:
  - id: soc
    stream: run.events
    destination: otlp
    endpoint: https://otel.corp.example/v1/logs
    auth: "{{secrets.otel_token}}"
    environments: [prod, preprod]
    payloads: hashes_only
  - id: cold-storage
    stream: audit
    destination: s3
    bucket: corp-audit-archive
    format: ndjson
    partition: daily
```

Un destino de exportación es configuración como cualquier otra: vive en el
fichero del flujo, se versiona, y cambiar uno es una promoción con un actor y un
motivo asociados.

## Forma de un evento exportado

```json
{
  "seq": 1051,
  "run_id": "6f3a91c4-…",
  "workflow": "recruiting-screen",
  "environment": "prod",
  "type": "http.request",
  "actor": "node:enrich_lead",
  "created_at": "2026-07-28T13:44:02.118Z",
  "payload_hash": "4a2c…91be",
  "prev_hash": "8c04…71fe",
  "event_hash": "b41f…9d2a",
  "definition_hash": "9d17…03ac"
}
```

Los nombres de campo son estables y en snake_case en todos los destinos, así que
un panel construido contra el archivo en S3 funciona igual contra el flujo OTLP.

## Entrega, y lo que no promete

- **Al menos una vez.** Un destino que agota el tiempo se reintenta con espera
  creciente. Deduplica por `event_hash`, que es único por evento por
  construcción.
- **Ordenado por ejecución.** Los eventos de una ejecución llegan en orden de
  secuencia. Entre ejecuciones, el orden es de llegada: un SIEM no es la cadena.
- **Recuperado tras una caída.** El exportador mantiene un cursor; cuando el
  destino se recupera, retoma desde el último evento confirmado y no desde
  ahora.
- **Nunca con pérdida en el origen.** Un fallo de exportación jamás bloquea una
  ejecución ni elimina un evento de la cadena. La cadena es el registro; la
  exportación es una copia.

## La copia no es la evidencia

Esto importa más de lo que parece.

Un SIEM ingiere, indexa, transforma y caduca. Para eso está, y por eso un
registro exportado no puede ser aquello contra lo que verificas: nada en el
índice de Splunk demuestra que lo que contiene es lo que escribió Trazium.

La cadena en Trazium es el registro. `trazium verify` la recorre, y lo que se
entrega a un auditor es un manifiesto de exportación firmado. Lo que aterriza en
tu SIEM es operativo —alertas, correlación con el resto de tu parque, el panel
de la pared— y para todo eso sirve de verdad.

Manda las dos cosas. Solo no confundas cuál responde a "demuéstralo".

## Sobre qué alertar

Los tres eventos que merecen un aviso:

| Evento | Por qué |
| --- | --- |
| `verify` con salida distinta de cero | Una cadena ha dejado de cuadrar. Nada en esta lista es más urgente |
| `ref.updated` hacia un entorno protegido | Algo ha llegado a producción; el motivo está en la carga |
| `approval.denied` | Una persona ha parado una ejecución, y alguien debería saber por qué |
