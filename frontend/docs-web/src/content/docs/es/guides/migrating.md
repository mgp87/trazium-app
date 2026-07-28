---
title: Migrar desde otro motor
description: Convertir una exportación de n8n, Flowise o Make en una definición de Trazium, y leer el informe de huecos con honestidad.
---

:::note[Planificado]
El conversor está especificado y todavía no disponible. Hoy la migración se hace
a mano, con nosotros al lado.
:::

n8n, Flowise y Make exportan JSON. Trazium lee ese JSON y emite una definición
de flujo —el YAML que habrías escrito— más un informe de lo que no pudo
trasladar.

## La cifra que importa no es 100

El conversor apunta a **alrededor del 80% de un flujo típico**, y ese es el
techo honesto, no una advertencia de primera versión. El quinto restante no es
un hueco que pensemos cerrar, porque en su mayoría no debería cerrarse
automáticamente:

- **Las credenciales nunca se convierten.** Una exportación referencia una
  credencial por id; el valor vive en el almacén de la otra plataforma. Cada una
  se convierte en una referencia `{{secrets.nombre}}` que creas
  deliberadamente. Una migración que arrastrara credenciales en silencio sería
  la herramienta equivocada.
- **El código en línea cambia de runtime.** Los nodos Function de n8n asumen los
  helpers y globales de n8n. El cuerpo se traslada literalmente a un nodo
  `code.custom` y se marca, porque una transformación que parece convertida pero
  llama a un helper que ya no existe es peor que una claramente señalada.
- **Los tipos de nodo sin equivalente** se trasladan como marcador con su tipo y
  configuración originales, así que no se pierde nada, pero la ejecución se
  negará a arrancar hasta que lo sustituyas.
- **Los dialectos de expresión difieren.** Las referencias simples a campos se
  convierten; todo lo que use funciones auxiliares de la plataforma de origen se
  conserva como texto y se marca.

## Ejecutarlo

```bash
trazium migrate n8n ./export.json --out ./workflows/
```

```
Leyendo export.json — 1 flujo, 14 nodos

  ✓ 11 nodos convertidos
  ⚠  2 nodos requieren atención
  ✖  1 nodo sin equivalente

  → workflows/lead-routing.yaml
  → workflows/lead-routing.report.md
```

Salen dos ficheros, y el informe es el importante.

| Marca | Significado | Qué hacer |
| --- | --- | --- |
| `converted` | Mapeado limpiamente | Revísalo como cualquier diff |
| `needs_secret` | Una credencial se sustituyó por un nombre de secreto | Crea el secreto y promueve |
| `needs_review` | Trasladado, semántica no garantizada | Léelo; suele ser código en línea o una expresión |
| `unsupported` | Sin tipo de nodo equivalente | Sustitúyelo, o dinos qué era |

## Qué aspecto tiene el informe

```markdown
## lead-routing — 11/14 convertidos

### Necesita un secreto
- `http_1` → `{{secrets.crm_api_key}}` (era la credencial `crmApi#4`)

### Necesita revisión
- `fn_normalise` → `code.custom` (javascript)
  Cuerpo trasladado literalmente. Llama a `$items()`, que aquí no existe.

### Sin soporte
- `n8n-nodes-base.spreadsheetFile`
  Sin equivalente. Lo más cercano: `connection.sheets`, o leer el fichero con
  `connection.s3` y parsearlo en un nodo de código.
```

## Por qué este diseño es el honesto

Un conversor que informara del 100% estaría afirmando que entiende una semántica
que no puede ver: qué concede realmente una credencial, si un helper tiene
equivalente local, si una política de reintentos significaba lo mismo en el otro
motor.

Todo el argumento de Trazium es que un registro debe poder comprobarse en lugar
de creerse. Una herramienta de migración que escondiera su incertidumbre
socavaría eso el primer día de uso de un cliente.

Así que el conversor es deliberadamente ruidoso. Convierte lo que puede
demostrar, conserva lo que no, y te entrega una lista. La migración concierge
—nosotros haciéndola contigo— sigue disponible para aquellas en las que la lista
es larga.

## Después de convertir

1. Lee el YAML. Es el artefacto que vas a versionar, así que debería leerse como
   algo que escribiste tú.
2. Crea los secretos que nombra el informe.
3. `trazium push --dry-run` para ver el hash de la definición sin subir nada.
4. Sube, promueve a un entorno bajo y ejecútalo con entrada real antes de que se
   acerque a producción.

La primera ejecución produce una cadena que puedes verificar, que suele ser el
momento en el que la diferencia con el motor anterior se vuelve concreta.
