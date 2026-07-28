---
title: Glosario
description: Las palabras que usa este producto, y qué significan con precisión.
---

**Actor** — quién o qué causó un evento: una persona, un nodo, un proveedor, un
disparador o el runtime. Toda transición de estado lleva uno.

**Cabeza de cadena** — el último hash de evento de una ejecución, escrito en la
misma transacción que el evento al que apunta.

**Cadena** — la secuencia de solo anexado de eventos de una ejecución, donde
cada evento se hashea sobre su forma canónica y el hash de su predecesor.

**Direccionamiento por contenido** — identificar algo por el hash de su
contenido en lugar de por un nombre. Una definición *es* su hash.

**Definición** — una versión inmutable y direccionada por contenido de un flujo
o una política. Subir el mismo contenido dos veces no hace nada.

**Discrepancia** — el primer número de secuencia en el que un hash recalculado no
coincide con el almacenado. Lo que informa `verify` cuando algo se ha alterado.

**Entorno** — un puntero con nombre (`prod`, `staging`, `dev`) a un hash de
definición. Ni una copia ni una rama.

**Evento** — un registro inmutable dentro de la cadena de una ejecución.

**Fold** — derivar el estado reproduciendo eventos en orden. El estado de una
ejecución es un fold, no una columna guardada.

**Forma canónica** — la secuencia determinista de bytes sobre la que se hashea
una definición o un evento. Las claves se ordenan, los números se normalizan, las
cadenas pasan a NFC y el espacio en blanco insignificante no sobrevive. Dos
ficheros que solo difieren en formato tienen la misma forma canónica.

**Idempotente** — seguro de repetir. `push` es idempotente por hash; un tipo de
nodo es idempotente si volver a ejecutarlo tras una reanudación es seguro.

**Marco de control** — las restricciones alrededor de un agente: qué herramientas
puede llamar, esquemas de argumentos validados antes de ejecutar, guardas de
salida, condiciones de parada. Un marco distinto es un hash distinto.
*(Planificado.)*

**Payload** — el cuerpo de un evento. Por encima de cierto umbral vive en
almacenamiento de objetos direccionado por contenido y el evento lleva su hash.

**Promover** — mover el puntero de un entorno a un hash de definición. Se
registra como `ref.updated` con el actor.

**Ref** — ver *Entorno*.

**Replay** — relanzar una ejecución desde un paso concreto con el estado que
tenía en ese número de secuencia.

**Scope** — lo que puede hacer un token: `read`, `write`, `deploy`, `admin`.

**Seq** — la posición de un evento en la cadena de su ejecución. Lo que nombra
`verify` cuando encuentra una discrepancia.

**Tenant** — una organización. El aislamiento lo impone row-level security por
debajo de la aplicación, no el código de aplicación.

**Vectores de referencia** — documentos de entrada emparejados con sus bytes
canónicos y su hash esperados, ejecutados contra cada implementación del
canonicalizador en CI, para que dos implementaciones no puedan divergir en
silencio.

**verify** — recorrer la cadena de una ejecución, recalcular cada hash e
informar de `ok` o de la primera discrepancia. Códigos de salida aptos para CI.
