---
title: Entornos y promoción
description: Los refs como punteros, qué registra una promoción y cómo hacer rollback.
---

## Un entorno es un puntero

`prod`, `staging` y `dev` son **refs**: punteros con nombre a un hash de
definición. No son copias, y no son ramas.

```bash
$ trazium promote recruiting-screen --env prod
  ref prod  8c04…71fe → b41f…9d2a
  event ref.updated  actor user:you
```

Mover un puntero emite `ref.updated` con quién lo movió, cuándo y desde dónde.
Ese evento está en la misma cadena que todo lo demás.

## Hacer rollback

Muévelo otra vez:

```bash
trazium promote recruiting-screen --env prod --hash 8c04…71fe
```

No hay una ruta de rollback aparte ni un registro de rollback aparte. Un
rollback es una promoción cuyo destino resulta ser más antiguo, y se registra
igual, lo que significa que «quién nos hizo rollback, y cuándo» tiene respuesta.

## Inspeccionar

```bash
trazium refs                          # punteros actuales por entorno
trazium refs history --env prod       # cada movimiento, con actor y motivo
```

## Una promoción se puede rechazar

- La definición referencia un secreto que no existe en el destino.
- La definición no pasa la validación.
- El ref se movió por debajo desde que lo leíste, lo que devuelve `409`.


## Los que tengas, en el orden que quieras

Los entornos se configuran por organización, no los fijamos nosotros. Tres es
una costumbre; siete es habitual en sectores regulados, y al modelo le da igual:

```
draft → dev → qa → staging → uat → preprod → prod
```

Tú creas cada etapa, la nombras, le das credenciales y decides dónde va en el
orden. Reordenar la escalera cambia lo que hace el botón **Promover**, porque el
destino es siempre la siguiente etapa de tu orden que todavía no tiene ese hash;
nunca una etapa elegida por nosotros.

Dos etapas tienen que existir y no se pueden eliminar:

- **`draft`**, porque una definición tiene que empezar en algún sitio que no
  guarde ningún puntero. Todos los flujos empiezan aquí.
- **`prod`**, porque la promoción tiene que terminar en algún sitio.

Ninguna de las dos obliga a usarlas. Una definición puede quedarse en borrador
indefinidamente, y un equipo que promueve directo de borrador a producción tiene
una escalera de dos peldaños perfectamente válida. Lo que se rechaza es una
escalera sin principio o sin final.

| Tipo | Comportamiento |
| --- | --- |
| `draft` | La copia de trabajo del editor. Nunca es destino de una promoción |
| `standard` | Se promueve sin fricción |
| `protected` | La promoción pide confirmación y un motivo obligatorio |

Marca `preprod` y `prod` como protegidos y el motivo cae en la cadena junto al
actor, que es justo el registro que pide un auditor cuando quiere saber por qué
salió algo.

Todo esto se gestiona en **Entornos** dentro de la aplicación, o en
`trazium.yaml` si prefieres que se revise como todo lo demás.

## Ver todo el pipeline de un vistazo

La pestaña **Pipeline** del editor lista cada etapa en orden de promoción,
mostrando qué tiene cada una, cuántas promociones lleva por detrás y quién la
movió por última vez. La lista de flujos enseña lo mismo comprimido en una sola
franja, así que «¿hasta dónde ha llegado este?» se responde sin abrir nada.

Una etapa a la que nunca se ha promovido se muestra vacía en lugar de
ocultarse. Los huecos de un pipeline son información.

## Una forma recomendable

Tres entornos es una costumbre, no un requisito. Lo que importa es que el mismo
hash de definición viaje entre ellos: promocionas el artefacto que probaste, no
una reconstrucción suya.

```
dev       → aquello en lo que estás trabajando
staging   → el hash que estás a punto de desplegar
prod      → el hash que desplegaste
```

Como el hash es la identidad, «¿es staging lo mismo que prod?» es una
comparación de cadenas en lugar de un diff.

:::note[Planificado]
Comparar dos hashes de definición dentro de la aplicación, para ver qué cambió
realmente antes de mover un puntero.
:::
