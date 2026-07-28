---
title: Evidencia y exportación
description: Qué comprueba verify, qué contiene una exportación y cómo la comprueba un tercero sin confiar en nosotros.
---

## verify

```bash
trazium verify <run_id>
```

Recorre la cadena, recalcula cada hash y devuelve `ok` o la primera discrepancia
con su número de secuencia.

```
  ✓ definition.resolve
  ✓ oversight.attest
  ✓ secrets.redact
  ✓ export.manifest
  ✖ chain.walk — discrepancia en seq 0144 (approval.granted)

  5 comprobaciones · 4 pasaron · 1 falló
```

| Salida | Significado |
| --- | --- |
| `0` | Todas las comprobaciones pasaron |
| `1` | Falló una, en un número de secuencia concreto |
| `2` | La ejecución no se pudo leer |

Como el hash del payload está dentro del evento hasheado, `verify` detecta tanto
un campo manipulado en la base de datos **como** un blob de payload manipulado
en el almacenamiento de objetos.

Un registro que solo sabe informar de éxitos no es un registro. El caso que
falla es el que importa, y por eso sale con código distinto de cero y nombra la
fila.

## Exportación

:::note[Planificado]
:::

```bash
trazium export <run_id> --out ./evidence/
```

```
evidence/01J8F4QW7XKD3NPZ/
├── events.jsonl          un evento por línea, en orden de secuencia
├── payloads/             direccionados por contenido, con el hash como nombre
└── manifest.json         cabeza de cadena, algoritmos, digests
```

`events.jsonl` entra directo en `jq` o en Splunk. El manifiesto lleva BLAKE3
para la cadena y SHA-256 a su lado, porque las herramientas de los auditores
esperan SHA-256 y discutirlo no es un buen uso de la tarde de nadie.

## El verificador independiente

:::note[Planificado]
:::

Un repositorio público aparte, Apache-2.0, de menos de 500 líneas y sin
dependencia del core de Trazium. Toma una exportación y la vuelve a comprobar.

Es deliberado, y es todo el argumento de confianza: una evidencia que solo
puedes comprobar preguntándole al proveedor no es evidencia. Si Trazium
desapareciera mañana, una exportación del año pasado seguiría verificando.

## Retención

La evidencia se conserva durante la ventana de tu plan. Los eventos se
particionan por mes, así que el vencimiento es un drop de partición en lugar de
una tormenta de borrados. Cuando la ventana pasa, esos eventos desaparecen:
exporta lo que necesites conservar más allá.
