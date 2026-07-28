---
title: Guía de la aplicación
description: Líneas temporales, evidencia, aprobaciones, secretos y el editor de definiciones.
---

La aplicación en [trazium.app](https://trazium.app/login) no es privilegiada: no
tiene ninguna ruta de escritura que la API no exponga. Existe porque una línea
temporal se lee mejor que un fichero JSONL, y porque un auditor no debería
necesitar un terminal.

## Resumen

La línea de resumen de arriba es la del propio registro: ejecuciones y fallos de
las últimas 24 horas, aprobaciones esperando, cadenas verificadas, discrepancias
encontradas y gasto. Todo lo que requiere atención —una ejecución cuya cadena ya
no verifica— aparece antes que nada.

## Ejecuciones y la ruta de la evidencia

Una ejecución tiene tres vistas:

- **Línea temporal**: la cadena dibujada como entradas colgando de un eje de
  cobre. Selecciona una entrada para leer su payload.
- **Eventos en bruto**: la tabla tal como se guarda: `seq`, `event_type`,
  `actor`, `prev_hash`, `event_hash`. Una fila con discrepancia muestra el hash
  recalculado debajo del almacenado.
- **Verificación**: las cinco comprobaciones y el código de salida.

Los payloads que superan el umbral en línea viven en almacenamiento de objetos y
se descargan bajo demanda con URLs firmadas.

## Aprobaciones

La bandeja de aprobaciones lista las ejecuciones detenidas, las más antiguas
primero, con suficiente payload para decidir sin abrir la ejecución. El motivo
es obligatorio: se escribe en la cadena con tu nombre, y los botones de aprobar
y denegar siguen deshabilitados hasta que lo escribes.

## Secretos

Solo escritura, tanto en la interfaz como en la API. La lista muestra nombre,
tipo, proveedor, qué definiciones lo referencian y cuándo se usó por última vez.
No hay ningún botón de «mostrar» que encontrar, porque no hay endpoint detrás.

## El editor de definiciones

:::note[Planificado]
El editor de definiciones llega después del lanzamiento. El lanzamiento va
primero con CLI y YAML; el editor edita esa misma definición y enseña el YAML
que produce.
:::

El editor edita una definición y te enseña el YAML que produce, con el hash
actualizándose en vivo mientras trabajas. Como las posiciones de los nodos
forman parte de la definición, arrastrar un nodo cambia el hash: el lienzo y el
artefacto no pueden separarse.

- **Añadir un nodo**: pulsa `⌘K` (o `Ctrl-K`), o arrastra desde el panel. La
  búsqueda casa etiquetas, tipos de nodo y capacidades, así que «vector»,
  «curl» y «aprobación» encuentran lo que esperas.
- **Inspector**: los campos de cada tipo de nodo, incluidas las referencias a
  secretos, que autocompletan contra los secretos que existen de verdad.
- **Validación**: una definición necesita exactamente un disparador, ningún nodo
  inalcanzable y ninguna referencia a un secreto inexistente. Subir sigue
  deshabilitado hasta que sea válida, que es la misma regla que impone la API.

## Idiomas

La aplicación está en inglés y español. El idioma va en la ruta (`/es/…`), así
que un enlace que pegas mantiene el idioma en el que estabas leyendo.
