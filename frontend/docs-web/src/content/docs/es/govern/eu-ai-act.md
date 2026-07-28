---
title: Mapa del Reglamento Europeo de IA
description: Qué obligación cubre cada capacidad, y cuáles siguen por delante.
---

:::caution[Estado]
El core en Rust está en desarrollo. Las páginas y secciones marcadas como
**Planificado** están especificadas pero todavía no disponibles.
:::

Trazium no te vuelve conforme. Produce el registro sobre el que se construye un
expediente de cumplimiento. Decidir qué obligaciones aplican a tu sistema, y si
tu evidencia las satisface, sigue siendo tuyo.

## Artículo por artículo

| Artículo | Obligación, en corto | En Trazium | Estado |
| --- | --- | --- | --- |
| **9** | Gestión de riesgos como proceso continuo y registrado | Registro de riesgos por flujo, escrito en la cadena | Planificado |
| **12** | Registro automático de eventos durante toda la vida del sistema | La cadena de hash de solo anexado: el mecanismo central | Disponible |
| **14** | Supervisión humana: en el bucle, sobre el bucle, al mando | Nodos de aprobación, intervención en vivo, autoridad con nombre, interruptor de parada | Parcial |
| **15** | Precisión, robustez y ciberseguridad, demostrables | Evaluaciones continuas con alertas de deriva; aislamiento y límites por ejecución | Parcial |
| **26** | Obligaciones del responsable del despliegue, incluida la conservación de logs | Ventanas de retención y exportación de evidencia | Parcial |
| **27** | Evaluación de impacto en derechos fundamentales | Generador de EIDF, pre-rellenado con el sistema real | Planificado |
| **50** | Transparencia: decir a las personas que tratan con una IA | Nodo de divulgación que registra el aviso y el acuse | Planificado |
| **72** | Vigilancia poscomercialización | Evaluaciones programadas, alertas y métricas operativas | Planificado |
| **73** | Notificación de incidentes graves | Registro de incidente con ejecuciones vinculadas, plazos y borrador de notificación | Planificado |
| **86** | Derecho a explicación de una decisión individual | Informe de explicabilidad por ejecución | Planificado |
| **Anexo IV** | Documentación técnica | Generada desde definiciones, versiones, evaluaciones y estadísticas | Planificado |

## Qué pide realmente el artículo 12 a un sistema en marcha

Exige que los sistemas de alto riesgo permitan técnicamente el registro
automático de eventos durante su vida útil, suficiente para identificar riesgos
y modificaciones sustanciales, y que los registros sean fiables y
demostrablemente completos.

De ahí salen tres propiedades, y son de ingeniería, no de política:

1. **El registro no puede ser opcional en tiempo de ejecución.** Si alguna ruta
   de código puede saltarse el log, el log es una muestra.
2. **Los registros no pueden ser editables después.** El rol de aplicación no
   tiene `UPDATE` ni `DELETE`, y ese grant se comprueba en vez de suponerse.
3. **La completitud tiene que ser demostrable.** Una cadena de hash hace que un
   hueco sea detectable en lugar de discutible: `verify` nombra el número de
   secuencia.

## La taxonomía de supervisión

El artículo 14 no es un control, son tres, y Trazium los registra como eventos
distintos:

| Modo | El sistema… | Nodo |
| --- | --- | --- |
| En el bucle | se detiene y espera una decisión | `approval` |
| Sobre el bucle | avanza mientras alguien puede intervenir | `oversight.hotl` |
| Al mando | nombra a quien puede anularlo o pararlo | `oversight.hic` |

La supervisión humana solo es evidencia si alterarla es detectable. Para eso está
la cadena.

## Calendario

Las obligaciones de transparencia y las competencias de supervisión sobre GPAI
aplican desde agosto de 2026; las de alto riesgo, después. La lectura útil no es
«hay tiempo», sino «cada ejecución realizada sin evidencia desde ahora hasta
entonces queda indocumentada para siempre»: la capacidad de evidencia no se
fabrica el trimestre anterior a una auditoría.

Para la checklist completa de ingeniería, consulta la
[checklist de evidencia del Reglamento Europeo de IA](https://trazium.ai/es/eu-ai-act-checklist).
