---
title: Qué es Trazium
description: El problema que resuelve Trazium, el mecanismo que usa y lo que deliberadamente no hace.
---

Los flujos de IA en producción son cajas negras. Cuando uno falla —o cuando un
auditor pregunta por qué el sistema rechazó a un candidato— casi nunca hay una
respuesta reproducible: ni la versión exacta que se ejecutó, ni el prompt, ni la
decisión del agente, ni quién lo supervisó.

Trazium hace que esa respuesta exista por construcción.

## El mecanismo

**El log es la fuente de la verdad.** El estado de una ejecución es un fold
sobre un registro de eventos de solo anexado y encadenado por hash, no una fila
mutable:

```
event_hash = blake3( canon(event) || prev_hash )
```

El rol de aplicación no tiene `UPDATE` ni `DELETE` sobre la tabla de eventos.
Altera un solo bit y `verify` señala el `seq` exacto.

**Las definiciones se direccionan por contenido.** Un flujo o una política *es*
su hash. «Producción» es un puntero (un `ref`) a un hash; desplegar mueve el
puntero, y quién lo movió es a su vez un evento.

**La supervisión humana es evidencia.** La aprobación por paso, la intervención
en vivo y un interruptor de parada jerárquico —la taxonomía del artículo 14 del
Reglamento Europeo de IA— se registran como eventos, con el actor y el motivo.

**Todo como código.** Flujos, políticas, arnés, límites, registro de riesgos,
evaluaciones y reglas de alerta son YAML: se canonicalizan, se hashean, se suben
y se promocionan.

## Qué es el YAML, y qué no

El YAML es la fuente de la verdad versionable: el artefacto que revisas en una
pull request y guardas en git. Internamente siempre se transforma, a JSON/JSONB
en Postgres y a structs de Rust en el core, por seguridad de tipos. El editor
visual de la aplicación edita esa misma definición y te enseña el YAML que
produce.

## No-objetivos deliberados

- Sin reventa de inferencia. Las llamadas al modelo usan siempre tus propias claves de proveedor.
- Sin importadores de n8n, Flowise o Make. La migración se hace a mano, con un
  informe honesto de lo que queda fuera.
- Sin Redis y sin Kubernetes. Una imagen, un Postgres, un bucket.

## Licencias

El core es propietario. El verificador independiente se distribuye bajo
Apache-2.0, con menos de 500 líneas y sin dependencia del core: una evidencia
que solo puedes comprobar preguntándole al proveedor no es evidencia.
