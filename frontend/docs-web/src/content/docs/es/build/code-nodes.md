---
title: Nodos de código
description: Cómo se escribe, analiza, aísla y ejecuta un nodo de JavaScript o Python, y qué registra la cadena en cada etapa.
---

Un nodo de código contiene una transformación que escribiste tú. Es el nodo más
potente del catálogo y el único que ejecuta código que nunca hemos visto, así
que su ciclo de vida es el que conviene entender entero.

Cuatro etapas, en orden. Ninguna se salta.

## 1. Lo escribes contra marcadores

El código que escribes nunca contiene una credencial. La referencia por nombre:

```javascript
// code.custom — language: javascript
const res = await http.post('https://api.salesforce.com/services/data/v60.0/sobjects/Lead', {
  headers: { authorization: `Bearer ${secrets.salesforce_token}` },
  body: { Email: input.email, Company: input.company },
})

return { leadId: res.body.id }
```

`secrets.salesforce_token` es una **credencial con nombre**: un nombre, un valor
distinto en cada entorno. El nombre forma parte de la definición y viaja con
ella; el valor no, y no aparece en el YAML, ni en el hash, ni en el diff, ni en
la carga de ningún evento.

Por eso el mismo hash de definición puede ejecutarse en staging y en producción
sin editar nada: lo que cambia es a qué valores resuelve el nombre.

:::note
Una definición que referencia un nombre sin valor en el entorno de destino no se
puede promover a él. La negativa ocurre en la promoción, no a las tres de la
madrugada en la primera ejecución.
:::

## 2. Se guarda y se analiza antes de poder ejecutarse

`trazium push` envía la definición a la API, que la almacena y ejecuta un
análisis estático sobre cada nodo de código antes de aceptarla.

El analizador parsea el código —no lo ejecuta— y rechaza:

| Hallazgo | Por qué se rechaza |
| --- | --- |
| Evaluación dinámica (`eval`, `new Function`, `exec`, `compile`) | El código que construye código no se puede analizar, así que nada de lo que venga después es fiable |
| Acceso al sistema de ficheros o a procesos | El sandbox ya lo deniega; pedirlo significa que el código fallará en ejecución, y fallar en el push sale más barato |
| Llamadas de red fuera del cliente `http` proporcionado | La salida tiene que pasar por la lista de permitidos y por la auditoría, y eso solo lo hace el cliente proporcionado |
| Un literal de secreto: un token, clave o contraseña con forma reconocible de credencial | La única clase de error que no se puede deshacer una vez está dentro de un registro encadenado por hash |
| Bucles sin condición de salida alcanzable desde el código | El límite de reloj lo mataría, pero a costa de una ejecución |

El resultado se registra, pase o no:

```
$ trazium push
  analizando 2 nodos de código
  ✓ normalise_lead        javascript   sin hallazgos
  ✖ enrich_account        python       literal de secreto en la línea 14

  rechazado — 1 hallazgo
```

Un push rechazado no escribe nada. Uno aceptado escribe la definición junto con
su resultado de análisis, así que "qué dijo el analizador sobre el código que se
ejecutó aquí" se puede responder meses después sin volver a ejecutar nada.

:::caution[El análisis estático es una puerta, no una demostración]
Detecta las clases de arriba. No demuestra que tu transformación sea correcta, y
no sustituye al sandbox, que es justo por lo que el sandbox está debajo. Dos
mecanismos, porque cualquiera de ellos a solas sería un único punto de fallo.
:::

## 3. Se instancia un sandbox

Cuando una ejecución llega a un nodo de código, el runtime crea un sandbox nuevo
para ese paso y lo destruye al terminar. Nada se reutiliza entre pasos ni entre
ejecuciones, así que ningún estado puede filtrarse de una ejecución a otra.

Los dos lenguajes viven tras el mismo contrato:

| | JavaScript | Python |
| --- | --- | --- |
| Motor | Intérprete embebido | CPython compilado a WASI, sobre wasmtime |
| Límite de CPU | Manejador de interrupción | Medición de fuel e interrupción por época |
| Memoria | Tope duro, impuesto por el anfitrión | Tope duro, impuesto por el anfitrión |
| Reloj | `timeout_ms`, 30 s por defecto | `timeout_ms`, 30 s por defecto |
| Sistema de ficheros | Ninguno | Ninguno: denegado por capacidad WASI, no por política |
| Red | Solo el cliente `http` inyectado | Solo el cliente `http` inyectado |

Lo que se inyecta en el sandbox, y nada más:

- `input` — la salida del nodo anterior
- `secrets` — solo los nombres que este nodo referencia, resueltos para este
  entorno, y censurados en la carga de todos los eventos que escriba el paso
- `http` — el cliente auditado; cada petición emite `http.request` y
  `http.response` en la cadena
- `log` — escribe en los eventos de la ejecución, no en una consola que se
  evapora

No hay `process`, ni `os`, ni `fs`, ni `require` de nada fuera de la biblioteca
estándar, ni pila de red ambiental.

## 4. Se ejecuta, a demanda o programado

El sandbox se crea cuando se alcanza el paso: por una ejecución manual, un
webhook o el planificador disparando un nodo `trigger.cron`. El camino es
idéntico en los tres casos, y el registro también.

Cada ejecución escribe los mismos eventos que cualquier otro nodo:

```
seq  1049  node.started     node enrich_lead
seq  1050  secret.resolved  name salesforce_token  env prod
seq  1051  http.request     POST api.salesforce.com  hash 4a2c…91be
seq  1052  http.response    201  hash 9d17…03ac
seq  1053  node.completed   node enrich_lead  duración 412 ms
```

Todos llevan un hash de carga y enlazan con el hash del evento anterior, así que
la ejecución de un nodo de código se verifica exactamente igual que todo lo
demás. `trazium verify` no tiene un caso especial para él.

## Lo que este diseño se niega a hacer

- **Ejecutar el código en el push para comprobarlo.** Ejecutar código sin
  revisar para decidir si es seguro ejecutarlo es circular.
- **Dar una puntuación de seguridad.** El analizador da hallazgos, que son
  concretos y comprobables. Una puntuación sería el resumen de un análisis
  incompleto presentado como un juicio.
- **Dejar que un nodo de código llegue libremente a la red.** Una
  transformación que puede llamar a cualquier sitio no es una transformación,
  es una integración sin auditar.
- **Meter credenciales en la definición.** Todo el modelo de promoción depende
  de que una definición sea el mismo artefacto allá donde se ejecute.
