---
title: Referencia de nodos
description: Cada tipo de nodo, sus claves de configuración y si está disponible hoy.
---

:::caution[Estado]
El core en Rust está en desarrollo. Los nodos marcados como **Planificado**
están diseñados y presentes en el editor, pero todavía no son ejecutables:
`docs/architecture.md` es la autoridad sobre lo que el runtime implementa hoy.
:::

Un flujo es un conjunto de nodos y las aristas entre ellos. Cada nodo tiene un
`id` único dentro de la definición, un `type` de las tablas de abajo y un bloque
`config` cuyas claves se listan aquí.

Todo nodo emite al menos un evento de inicio y otro de finalización. Cuando un
nodo llama a algo fuera de Trazium, la petición y la respuesta se registran como
referencias de payload hasheadas, nunca como valores en línea.


## Disparadores

Cada definición necesita exactamente uno. Un disparador no tiene entrada.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `trigger.webhook` | Webhook | Lanza una ejecución cuando un sistema externo hace POST a una URL única. Comprobación HMAC opcional. | `path`, `hmac`, `secret` | Disponible |
| `trigger.cron` | Programación | Lanza una ejecución según una programación, versionada dentro de la propia definición. | `schedule`, `timezone` | Disponible |
| `trigger.manual` | Manual | Lanza una ejecución cuando una persona pulsa ejecutar, desde la app o la CLI. | — | Disponible |
| `trigger.form` | Respuesta de formulario | Lanza una ejecución cuando alguien envía un formulario. Typeform, Google Forms, Tally o Jotform. | `provider`, `credentials`, `form_id` | Planificado |
| `trigger.inbox` | Correo entrante | Lanza una ejecución cuando llega un mensaje a un buzón vigilado. Gmail, Outlook o IMAP a secas. | `provider`, `credentials`, `folder`, `query` | Planificado |

## Lógica

Control de flujo dentro de una ejecución.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `logic.branch` | Bifurcación | Divide la ejecución en un camino verdadero y otro falso. Ambas aristas quedan registradas. | `expression` | Disponible |
| `logic.filter` | Filtro | Descarta los elementos que no encajan. Qué se descartó, y por qué, es un evento. | `expression` | Planificado |
| `logic.loop` | Bucle | Ejecuta el camino posterior una vez por elemento, con un tope duro de iteraciones. | `over`, `max_iterations`, `concurrency` | Disponible |
| `logic.merge` | Unión | Espera a varias ramas y combina su salida en un único payload. | `mode` | Planificado |
| `logic.wait` | Espera | Pausa la ejecución un tiempo fijo sin ocupar cupo de concurrencia. | `duration` | Planificado |

## Código

Tu propia transformación, aislada.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `code.custom` | Código propio | Tu propia transformación. Se ejecuta aislada con límites duros de CPU, memoria y tiempo, sin red ni sistema de ficheros. | `language`, `source`, `timeout_ms`, `memory_mb` | Disponible |

## Modelos

Siempre con tus propias claves de proveedor. Trazium nunca revende inferencia.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `model.llm` | Llamada al modelo | Una respuesta con tu propia clave de proveedor. Registra el modelo que el proveedor devolvió realmente, los hashes de prompt y respuesta, los tokens y la latencia. | `provider`, `model`, `base_url`, `credentials`, `system`, `prompt`, `max_tokens`, `temperature` | Disponible |
| `model.embed` | Vectorizar | Convierte texto en un vector para indexarlo o recuperarlo. | `provider`, `model`, `base_url`, `credentials`, `input` | Planificado |
| `model.agent` | Agente | Un bucle de uso de herramientas sobre los nodos conectados, acotado por iteraciones y por presupuesto. Cada decisión es un evento. | `provider`, `model`, `base_url`, `credentials`, `system`, `tools`, `max_iterations`, `budget_usd` | Disponible |

## Conexiones

Acceso a nivel de protocolo a sistemas que ya tienes.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `connection.http` | Petición HTTP | Llama a cualquier API REST. Petición y respuesta se registran como referencias de payload hasheadas. | `method`, `url`, `headers`, `body`, `timeout_ms`, `retries` | Disponible |
| `connection.sql` | Consulta SQL | Ejecuta una consulta parametrizada contra una base de datos. La cadena de conexión es una referencia a un secreto. | `connection`, `query`, `timeout_ms` | Planificado |
| `connection.rag` | Búsqueda vectorial | Recupera contexto de un índice vectorial. La consulta, los ids de los fragmentos recuperados y sus puntuaciones quedan registrados. | `provider`, `connection`, `index`, `query`, `embedding_model`, `top_k`, `min_score`, `filter` | Planificado |
| `connection.slack` | Slack | Publica un mensaje en un canal usando el token del bot del espacio de trabajo. | `token`, `channel`, `text` | Disponible |
| `connection.email` | Correo | Envía un correo transaccional a través de Resend. | `to`, `subject`, `template` | Disponible |
| `connection.sheets` | Google Sheets | Lee o añade filas usando la cuenta de servicio del propio cliente. | `credentials`, `spreadsheet_id`, `range`, `mode` | Disponible |
| `connection.sftp` | Transferir ficheros | Mueve ficheros por SFTP, FTPS o FTP. Las credenciales siguen siendo una referencia a un secreto. | `protocol`, `host`, `port`, `username`, `credentials`, `path`, `mode` | Planificado |
| `connection.s3` | Almacenamiento de objetos | Lee y escribe objetos en S3, R2, MinIO, Google Cloud Storage o Azure Blob. | `provider`, `endpoint`, `region`, `bucket`, `key`, `credentials`, `mode` | Planificado |

## Integraciones

Conectores de producto. Cada llamada de ida y vuelta es un evento con referencias de petición y respuesta.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `integration.salesforce` | Salesforce | Consulta y escribe registros del CRM con SOQL. | `credentials`, `object`, `action`, `soql` | Planificado |
| `integration.hubspot` | HubSpot | Lee y actualiza contactos, empresas, negocios y tickets. | `credentials`, `object`, `action` | Planificado |
| `integration.stripe` | Stripe | Lee clientes, facturas, suscripciones y cargos. | `credentials`, `resource`, `action` | Planificado |
| `integration.github` | GitHub | Trabaja con issues, pull requests, commits, releases y ejecuciones de workflows. | `credentials`, `repo`, `resource`, `action` | Planificado |
| `integration.gitlab` | GitLab | Trabaja con issues, merge requests y pipelines. | `credentials`, `project`, `resource`, `action` | Planificado |
| `integration.bitbucket` | Bitbucket | Trabaja con issues, pull requests y pipelines. | `credentials`, `workspace`, `repo`, `resource`, `action` | Planificado |
| `integration.jira` | Jira | Busca con JQL, crea incidencias, cambia su estado y comenta. | `credentials`, `site`, `project`, `action`, `jql` | Planificado |
| `integration.linear` | Linear | Busca, crea y actualiza incidencias de un equipo. | `credentials`, `team`, `action` | Planificado |
| `integration.trello` | Trello | Crea y mueve tarjetas entre listas de un tablero. | `credentials`, `board`, `list`, `action` | Planificado |
| `integration.notion` | Notion | Consulta una base de datos y crea o actualiza páginas. | `credentials`, `database_id`, `action` | Planificado |
| `integration.zendesk` | Zendesk | Busca, crea y actualiza tickets de soporte. | `credentials`, `subdomain`, `action` | Planificado |
| `integration.gmail` | Gmail | Envía, responde, redacta borradores y etiqueta con una cuenta de Google. | `credentials`, `action`, `to`, `subject`, `body` | Planificado |
| `integration.outlook` | Outlook | Envía, responde y busca a través de Microsoft Graph. | `credentials`, `action`, `to`, `subject`, `body` | Planificado |
| `integration.teams` | Microsoft Teams | Publica un mensaje en un canal de equipo. | `credentials`, `team`, `channel`, `text` | Planificado |
| `integration.telegram` | Telegram | Envía un mensaje mediante un bot a un chat o canal. | `credentials`, `chat_id`, `text`, `parse_mode` | Planificado |
| `integration.whatsapp` | WhatsApp | Envía una plantilla o un mensaje de sesión por la API de WhatsApp Business. | `credentials`, `phone_number_id`, `to`, `template`, `text` | Planificado |
| `integration.typeform` | Typeform | Lee respuestas de formulario bajo demanda, en lugar de esperar a un envío. | `credentials`, `form_id`, `action` | Planificado |
| `integration.resend` | Resend | Envía un correo transaccional. El resultado de la entrega se registra como evento. | `credentials`, `from`, `to`, `subject`, `html` | Planificado |
| `integration.brevo` | Brevo | Envía correo o SMS y mantiene contactos y listas. | `credentials`, `action`, `to`, `template_id` | Planificado |
| `integration.marketing_cloud` | Marketing Cloud | Dispara un journey de Salesforce o actualiza una data extension. | `credentials`, `subdomain`, `action`, `key` | Planificado |
| `integration.mailchimp` | Mailchimp | Mantiene miembros de audiencia, etiquetas y campañas. | `credentials`, `list_id`, `action` | Planificado |
| `integration.klaviyo` | Klaviyo | Registra eventos y perfiles que alimentan los flujos de ecommerce. | `credentials`, `action`, `metric` | Planificado |
| `integration.braze` | Braze | Registra usuarios y dispara campañas o canvases. | `credentials`, `endpoint`, `action` | Planificado |

## Validación

Comprueba una entrada o una salida antes de que la ejecución actúe sobre ella.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `validate.schema` | Validar esquema | Valida una entrada o una salida contra un JSON Schema antes de que siga adelante. | `target`, `schema`, `on_invalid` | Planificado |
| `validate.regex` | Validar patrón | Comprueba un campo concreto contra una expresión regular. | `field`, `pattern`, `on_invalid` | Planificado |
| `validate.pii` | Control de PII | Detecta datos personales y los censura, hashea, bloquea o marca antes de guardar el payload. | `entities`, `action`, `locales` | Planificado |
| `validate.guard` | Control de salida | Revisa la salida del modelo —fundamentación, contenido denegado y confianza— antes de actuar sobre ella. | `checks`, `deny_patterns`, `min_confidence`, `on_fail` | Planificado |
| `validate.assert` | Aserción | Afirma un invariante. Una aserción fallida termina la ejecución con un motivo con nombre. | `expression`, `message` | Planificado |

## Supervisión

La taxonomía del artículo 14 del Reglamento Europeo de IA, y los registros que la acompañan.

| Tipo | Nombre | Qué hace | Claves de configuración | Estado |
|---|---|---|---|---|
| `oversight.hotl` | Humano supervisando el bucle | La ejecución avanza mientras una persona observa y puede intervenir. Artículo 14 del Reglamento Europeo de IA. | `notify`, `intervene_window`, `auto_proceed` | Planificado |
| `oversight.hic` | Humano al mando | Nombra a quien tiene autoridad para anular o detener el sistema, y deja constancia de que la tenía. | `authority`, `scope`, `requires_justification` | Planificado |
| `oversight.killswitch` | Interruptor de parada | Detiene un flujo, un entorno o la organización entera, vaciando el trabajo en curso. | `scope`, `trigger`, `drain`, `rearm` | Planificado |
| `oversight.constraint` | Restricción de agente | El marco de control alrededor de un agente: qué herramientas puede llamar, cuánto puede iterar y cuánto puede gastar. | `applies_to`, `allowed_tools`, `denied_tools`, `max_iterations`, `budget_usd`, `stop_conditions` | Planificado |
| `oversight.transparency` | Divulgación de IA | Informa a la persona de que interactúa con un sistema de IA, y registra que se le informó. Artículo 50 del Reglamento Europeo de IA. | `channel`, `notice`, `record_ack` | Planificado |
| `oversight.risk_log` | Registro de riesgo | Escribe un riesgo, una mitigación, un incidente o una modificación sustancial en el registro. Artículos 9 y 12 del Reglamento Europeo de IA. | `category`, `severity`, `note`, `reference` | Planificado |
| `approval` | Aprobación | Detiene la ejecución hasta que una persona decida. El actor y su motivo se escriben en la cadena. | `assignee`, `question`, `timeout_hours` | Disponible |


## Cómo leer una clave de configuración

Las claves marcadas como referencia a secreto toman `{{secrets.nombre}}` en
lugar de un valor. El nombre debe existir en el entorno de destino o la
definición no se puede promover. Consulta [Secretos](/es/concepts/secrets/) y
[Expresiones](/es/build/expressions/).

Los límites numéricos los acota tu plan. Una ejecución que rebase uno termina
con `run.failed { limit_exceeded }` nombrando el límite y el valor: consulta
[Límites](/es/operate/limits/).
