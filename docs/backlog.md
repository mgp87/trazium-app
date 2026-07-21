# Trazium — Backlog de producto v6 (cortes verticales · plan 4-nov · cobertura AI Act completa · secrets)
*Working doc · julio 2026 · solo founder, desarrollo asistido por IA*

> **Cambios v6:** nueva F-034 (Secrets del workspace, sprint-2, +1d absorbido en M3) — secretos genéricos encriptados para nodos de acción y datos confidenciales del cliente; pilar del mensaje "secure by default". Se consolida M12b (Migradores, de v5) en este documento. **Verificar la sección M12b contra tu v5 local antes de dar por buena.**

---

## Cómo usar este documento

- **Principio v2 — corte vertical**: una feature está DONE cuando el cliente puede usarla de punta a punta. Cada feature define, además de lo funcional/técnico: **Frontal** (su superficie en la app TanStack) y **API/CLI** (su superficie programática y de versionado). Si una feature no tiene frontal o API es porque legítimamente no la necesita, y se dice explícitamente.
- **Consecuencia estructural**: la API pública `/v1` nace en M0 (F-004) y la CLI mínima nace con el spine (F-015). El versionado (push/promote/verify) es usable por el cliente desde la semana 2, no en el mes 4.
- **Unidad**: cada feature tiene valor por sí misma, es demostrable, y cabe en 1-5 días ideales (d). Con 25-30h/semana reales, 1 semana ≈ 3-4d ideales.
- **Regla WIP = 1**: una sola feature in progress. Se termina (DoD ✔) o se mata explícitamente. Nunca se aparca a medias.
- **Regla de scope**: nada entra en M0-M7 sin sacar algo equivalente. M8+ intocable hasta pasar el lanzamiento.
- **Etiquetas**: `CORE` = irretrofiteable, máxima calidad; `SHELL` = reemplazable, pragmático; `CONCIERGE` = a mano primero.

**Plan hacia el 🚀 4 de noviembre de 2026 (impepinable, público):**

Capacidad real: Sprint 1 ≈ 31d ideales (14-jul → boda ~12-sept) · Luna de miel = cero código (innegociable) · Sprint 2 ≈ 17d ideales (vuelta ~6-oct → 4-nov). Total ≈ 48d contra un backlog completo de fase 1 de ~75d → **el lanzamiento es CLI+YAML-first y el resto es fast-follow declarado**. Cada feature lleva label de sprint:

- 🟦 **`sprint-1`** (esqueleto andante, se firma con design partners en alpha antes de la boda): F-001…F-004 · F-010…F-016 · F-020 (incluye cancelación de runs) · F-021 · F-022 · F-025 — spine completo, versionado usable (push/promote/verify), motor+cola, webhook, vista raw.
- 🟨 **`sprint-2`** (de alpha a lanzable): F-024 · F-030 · F-031 · F-032 · F-034 · F-040 · F-050 · F-072 · F-073 — acciones, BYOK, secrets, LLM+agente, timeline, auth/orgs, seguridad y docs. **Billing del EA = Stripe Payment Links manuales** (20 clientes se cobran a mano con dignidad; F-051 automatiza después).
- 🟧 **`fast-follow`** (nov-dic, semanas 1-6 post-launch, en este orden): F-033 (HITL) · F-041 (replay-from-step) · F-023 (sandbox JS) · F-051 (billing self-serve) · F-052 (cuotas) · F-053 (editor visual) · F-054 (wizard) · M6 packages en concierge con los primeros clientes · M8 y M9 (harness & oversight).
- El resto de fase 2/3: por señal de demanda, como estaba.

**El corte es defendible porque tu cuña no es el canvas**: el ICP de lanzamiento (agencias técnicas, equipos de plataforma en regulados) opera CLI+Git con gusto; el mensaje es "GitOps para workflows de IA gobernados — el editor visual llega este trimestre". La fecha 4-nov va publicada en la landing y en el email a la waitlist: compromiso público como antídoto del ciclo N+1.

---

# FASE 1 · HASTA LANZAMIENTO (M0-M7)

## M0 · Fundaciones (6.5d)

### F-001 · Monorepo + CI interno (2d) `SHELL`
**Funcional:** cada push valida que todo compila y pasa tests; base de todo.
**Técnico:** cargo workspace (`crates/`: core, runtime, api, cli) + `app/` (TanStack Start) + `packages/` (defs). GitHub Actions: cargo build/test/clippy/fmt + pnpm build/typecheck. Dockerfile multi-stage.
**Frontal:** n/a (interno).
**API/CLI:** n/a (interno).
**DoD:** push a main → CI verde <10 min; `docker build` produce imagen ejecutable.

### F-002 · Esquema multitenant + RLS (2d) `CORE`
**Funcional:** aislamiento de datos por organización a nivel de BD; imposible fuga cruzada aunque haya bug de app.
**Técnico:** Postgres vanilla (Neon). `orgs`, `users`, `org_members`, `api_tokens`. RLS en TODAS las tablas de datos (`tenant_id = current_setting('app.tenant_id')`). Middleware `SET LOCAL` por request. Migrations sqlx.
**Frontal:** n/a directo (lo consume todo lo demás).
**API/CLI:** n/a directo.
**DoD:** test que intenta leer otro tenant con sesión válida → 0 filas; migrations idempotentes desde cero.

### F-003 · Payload store (R2/S3/fs) (1d) `CORE`
**Funcional:** contenidos grandes fuera de la BD, direccionados por hash, mismo código en cloud y self-hosted.
**Técnico:** trait `PayloadStore { put(bytes)->Hash; get(Hash)->bytes }`, impls S3-compatible (R2) y fs local. Dedup por content-addressing.
**Frontal:** n/a directo (F-040 lo renderiza).
**API/CLI:** descarga de payloads vía URLs firmadas `/v1/payloads/{hash}` (se expone en F-004).
**DoD:** round-trip en R2 y fs con el mismo test; payload >5MB ok.

### F-004 · API pública /v1 + tokens (1.5d) `CORE` — *nuevo en v2*
**Funcional:** desde el día uno existe una API versionada con autenticación por token con scopes: cada feature posterior expone aquí su superficie, y el cliente puede automatizar desde el principio.
**Técnico:** axum, prefijo `/v1`, auth `Bearer` contra `api_tokens` (hash argon2, scopes: `read`, `write`, `deploy`, `admin`), rate limit por token, errores JSON uniformes (`{code, message}`), versionado por prefijo.
**Frontal:** settings → API tokens: crear (se muestra una vez), listar, revocar, scopes.
**API/CLI:** `GET /v1/me` como smoke; el resto lo aportan las features.
**DoD:** token con scope `read` no puede escribir (test por scope); token revocado → 401 inmediato; crear/revocar desde la UI.

## M1 · El Spine — event log + versionado usable (13d)

### F-010 · JSON canónico + hashing (2d) `CORE`
**Funcional:** dos representaciones del mismo contenido → mismo hash, siempre. La base de la promesa de evidencia.
**Técnico:** crate `trazium-canon`: JSON canónico (claves ordenadas, números normalizados, NFC), BLAKE3 (+SHA-256 para manifests de cara a auditores). Golden test vectors en el repo.
**Frontal:** n/a.
**API/CLI:** n/a directo (lo usa todo).
**DoD:** mismo objeto desde Rust y fixture JS → hash idéntico; property test serialize∘parse∘serialize = id.

### F-011 · Event log append-only + vista raw (3d) `CORE`
**Funcional:** todo lo que ocurre queda como evento inmutable encadenado; y ya se puede VER: una vista cruda de eventos por run en la app.
**Técnico:** tabla `events` particionada por mes (pg_partman): `(tenant_id, run_id, seq, event_type, payload_hash, event_hash, prev_hash, created_at)`. Tx atómica evento+`chain_heads`. `event_hash = blake3(canon(ev) || prev_hash)`. Rol de app sin UPDATE/DELETE sobre events.
**Frontal:** vista debug "Events" (tabla mono estilo ledger: seq, tipo, hash truncado, timestamp; click → payload JSON). Será superada por F-040; se mantiene como vista raw para power users.
**API/CLI:** `GET /v1/runs/{id}/events` (paginado, orden seq).
**DoD:** 1.000 eventos concurrentes mismo run → cadena íntegra; rol de app no puede UPDATE (test); la vista y el endpoint muestran lo mismo.

### F-012 · Verificación de cadena (1.5d) `CORE`
**Funcional:** cualquier run se verifica criptográficamente desde la UI, la API o la terminal; si alguien tocó un bit, se ve dónde.
**Técnico:** `verify(run_id) -> VerifyReport` (recorre, recomputa, compara). Reporte: ok | primera discrepancia (seq, esperado/encontrado).
**Frontal:** botón "Verify chain" en el run → badge ✓ verificada / ✗ con seq, usando el sello del design system.
**API/CLI:** `POST /v1/runs/{id}/verify`; `trazium verify <run>` (llega con F-015).
**DoD:** run intacto → verified en UI+API+CLI; corromper un payload en R2 y un campo en BD → ambos detectados con seq exacto.

### F-013 · Definiciones content-addressed + upload (2d) `CORE`
**Funcional:** cada versión de workflow/policy es inmutable e identificada por hash; el cliente puede subir sus YAML y ver su historial de versiones.
**Técnico:** `definitions (tenant_id, def_hash, kind, content jsonb, created_by, created_at)`. YAML = autoría; parse→canon→hash al guardar; idempotente.
**Frontal:** página del workflow → pestaña "Versions": lista (hash corto, autor, fecha, ref activa) + subir YAML (drag/paste) + ver contenido de una versión.
**API/CLI:** `POST /v1/definitions` (YAML o JSON), `GET /v1/definitions/{hash}`.
**DoD:** mismo contenido con distinto formato YAML → mismo hash; subir desde UI y desde curl produce la misma versión.

### F-014 · Refs, entornos y promote (1.5d) `CORE`
**Funcional:** "producción" es un puntero a una versión; desplegar es mover el puntero desde la UI o la API, y queda auditado quién y cuándo.
**Técnico:** `refs (tenant_id, name, def_hash, updated_by)`; cambio → evento `ref.updated {from, to, actor}`. Entornos v1: dev, prod.
**Frontal:** en "Versions": badge del entorno sobre la versión activa + botón "Promote to prod" (confirm con diff de hash) + historial de promociones (derivado del log).
**API/CLI:** `PUT /v1/refs/{name}` body `{def_hash}` (scope `deploy`); `GET /v1/refs`.
**DoD:** promote desde UI y desde API → el siguiente run usa la nueva; el evento lleva actor real; rollback = re-apuntar, registrado.

### F-015 · CLI mínima `trazium` (2d) `CORE` — *adelantada de M8 en v2*
**Funcional:** el ciclo de versionado completo desde terminal desde la semana 2: `login`, `push` (subir defs), `promote` (mover ref), `verify` (comprobar cadena). Con esto, cualquier design partner técnico ya hace GitOps rudimentario con dos comandos en su pipeline.
**Técnico:** binario Rust (clap) contra `/v1` con token (config en `~/.trazium/`). `push` = glob de YAMLs → POST definitions; `promote <wf> --env prod`; `verify <run_id>`. Distribución: GitHub Releases (binarios linux/mac).
**Frontal:** n/a (la CLI ES el frontal de terminal).
**API/CLI:** consume F-004/F-013/F-014/F-012.
**DoD:** ciclo editar YAML → `trazium push` → `trazium promote` → run → `trazium verify` sin tocar la UI; exit codes correctos para CI.

### F-016 · Quickstart CI/CD del cliente (1d) `SHELL` — *nuevo en v2*
**Funcional:** receta copiable para que el cliente meta Trazium en su pipeline hoy: ejemplo de GitHub Actions con curl/CLI que hace push+promote en cada merge a main.
**Técnico:** doc en trazium.dev + repo ejemplo público (`trazium/example-gitops`) con workflow YAML de GH Actions usando la CLI. (La Action oficial empaquetada sigue en M8 — esto es la versión "cero magia" inmediata.)
**Frontal:** enlace "Set up CI/CD" desde la pestaña Versions.
**DoD:** un design partner configura despliegue automático desde su repo en <30 min siguiendo la receta.

## M2 · Runtime de ejecución (16d)

### F-020 · Motor de runs + lista de runs (5d) `CORE`
**Funcional:** los workflows se ejecutan de forma fiable paso a paso; un crash no pierde runs; y el cliente ya ve sus ejecuciones en la app.
**Técnico:** FSM por run derivada del log (event sourcing real: `pending→running→waiting_approval→completed|failed|cancelled`). Ejecutor tokio sobre el grafo del def; `step.started/completed/failed` con refs I/O. Recovery al arrancar: runs huérfanos → relanzar desde último paso completo (idempotencia documentada por tipo de nodo). Cancelación cooperativa: `POST /v1/runs/{id}/cancel` y botón en UI → estado `cancelled` con actor (base de F-152).
**Frontal:** página "Runs": tabla estilo ledger (nº, workflow+versión hash, estado con punto de color, duración, inicio) con filtros estado/workflow/fecha + auto-refresh.
**API/CLI:** `POST /v1/runs {workflow_ref, input}`, `GET /v1/runs` (filtros), `GET /v1/runs/{id}`; `trazium runs [--watch]`.
**DoD:** workflow de 5 nodos con branch corre; kill -9 a mitad → al reiniciar termina sin duplicar efectos; el run aparece en UI/API/CLI con la versión (hash) que corrió.

### F-021 · Scheduler, cola y concurrencia por tenant (3d) `CORE`
**Funcional:** runs encolados respetando la concurrencia del plan — la base técnica de "ejecuciones ilimitadas" — con visibilidad de la cola.
**Técnico:** cola en Postgres (`FOR UPDATE SKIP LOCKED`, sin Redis). Workers tokio con semáforo por tenant (`tenant_limits.concurrency`).
**Frontal:** en "Runs": contador `en cola / ejecutando (n/limit)` en la cabecera.
**API/CLI:** estado `queued` visible en `GET /v1/runs`; `GET /v1/usage` (slots en uso/límite).
**DoD:** límite 3 + 10 runs → nunca >3 simultáneos, terminan los 10; dos tenants no se roban slots (test).

### F-022 · Nodos: triggers (2d) `SHELL`
**Funcional:** workflows que arrancan por webhook, cron o a mano — configurables desde la app.
**Técnico:** webhook (URL única por workflow+entorno, HMAC opcional), schedule (cron por tenant), manual.
**Frontal:** panel del workflow: URL de webhook con copy-button + secret; editor de cron con preview de próximas 3 ejecuciones; botón "Run now" con input JSON.
**API/CLI:** el webhook ES api; `POST /v1/runs` cubre manual; cron en el def (versionado con el workflow, como debe ser).
**DoD:** curl al webhook crea run con payload como input; cron ±5s; los tres orígenes distinguibles en el log.

### F-023 · Nodos: lógica + sandbox JS (3d) `CORE` (el sandbox)
**Funcional:** branch, loop y transformaciones JS sin que un script pueda tumbar el sistema.
**Técnico:** rquickjs embebido: CPU ~2s (interrupt), 128MB, sin red/fs, wall-clock 30s. Branch por expresiones; loop con tope de iteraciones.
**Frontal:** config de cada nodo en el panel del editor (F-053) — para beta, edición vía YAML es aceptable `[post-beta ok]` la UI de estos nodos.
**API/CLI:** viven en el def (YAML) → ya versionados vía push.
**DoD:** `while(true){}` → run falla limpio por timeout sin afectar a otros (test); loop 1.000 items ok; valor evaluado del branch en el log.

### F-024 · Nodos: acciones (2d) `SHELL`
**Funcional:** HTTP, email (Resend), Slack, Google Sheets — el workflow toca el mundo.
**Técnico:** HTTP (retries/timeout config), Slack webhook, Sheets append (service account del cliente). Toda llamada externa = evento con request/response refs.
**Frontal:** config por nodo (o YAML en beta); test-button "probar este nodo" con el último input `[post-beta ok]`.
**API/CLI:** en el def, versionado.
**DoD:** demo webhook→transform→HTTP→Slack end-to-end con I/O completos en el log.

### F-025 · Límites por-run (1d) `CORE`
**Funcional:** ningún run individual consume recursos patológicos.
**Técnico:** timeout total 30min, payload/paso 10MB, 500 pasos máx; por tier en `tenant_limits`. Violación → `run.failed {limit_exceeded}`.
**Frontal:** el fallo por límite se muestra con explicación y link a docs de límites.
**API/CLI:** límites visibles en `GET /v1/usage`.
**DoD:** cada límite tiene test que lo dispara → fallo limpio con evento explicativo.

## M3 · BYOK + agentes + secrets (11d)

### F-030 · Credenciales BYOK (2.5d) `CORE`
**Funcional:** el cliente conecta sus keys (Anthropic/OpenAI/Azure) de forma que ni un dump de BD las expone, gestionándolas desde settings.
**Técnico:** envelope encryption (master key env/file, data key por tenant, AES-256-GCM). Redacción automática en logger. Validación al guardar (ping barato).
**Frontal:** settings → "Model providers": añadir key (validación en vivo con ✓/✗), listar (últimos 4 chars), rotar, eliminar; selector de provider por defecto.
**API/CLI:** `POST/DELETE /v1/credentials` (scope `admin`) — para que enterprise las rote por pipeline.
**DoD:** dump de BD sin material utilizable (test busca patrones); key inválida falla al guardar, no al ejecutar; rotación no rompe runs en curso.

### F-031 · Nodo LLM call (2d) `CORE`
**Funcional:** paso que llama al modelo del cliente, con extracción estructurada opcional, registro completo y reproducible.
**Técnico:** trait `LlmProvider` (Anthropic/OpenAI/Azure). Config: provider+model, system, template, JSON schema opcional. Evento `llm.called {provider, model exacto devuelto, prompt_hash, response_hash, tokens, latency}`.
**Frontal:** en el detalle del paso: prompt renderizado, respuesta, tokens y latencia (no solo hashes).
**API/CLI:** en el def, versionado.
**DoD:** mismo workflow, 3 providers cambiando config; schema → JSON validado o fallo explícito; prompt/respuesta íntegros desde el log.

### F-032 · Agent loop (3d) `CORE`
**Funcional:** nodo agente con herramientas, presupuesto y tope de iteraciones — cada decisión registrada y visible.
**Técnico:** loop tool-use sobre F-031; tools = nodos conectados. `max_iterations` (10), `budget` (tokens/€ por tabla local de precios). Evento por iteración `agent.decision {tool, args_hash, rationale}`.
**Frontal:** el paso agente muestra contador de iteraciones y budget consumido en vivo.
**API/CLI:** en el def; `budget` override por run en `POST /v1/runs`.
**DoD:** agente demo resuelve tarea de 3 saltos; budget agotado → parada limpia con evento; iteraciones legibles en UI.

### F-033 · Human-in-the-loop (2.5d) `CORE`
**Funcional:** pasos que exigen aprobación humana: el run se pausa, alguien decide desde el email o la app, y la decisión es evidencia.
**Técnico:** nodo `approval` → `waiting_approval` (sin consumir slot), email Resend con resumen+link, timeout configurable → fallo o rama alternativa. Evento `approval.granted|rejected {actor, comment, context_hash}`.
**Frontal:** bandeja "Approvals" (pendientes de mi org) + pantalla de decisión (contexto del paso, aprobar/rechazar+comentario) + badge contador en sidebar.
**API/CLI:** `GET /v1/approvals`, `POST /v1/approvals/{id}` — para integrar con su Slack/ITSM.
**DoD:** aprobar desde email-link y desde API reanuda en <5s; actor real en el evento; timeout dispara rama configurada.

### F-034 · Secrets del workspace (1d) `CORE` — *nuevo en v6* 🟨 `sprint-2`
**Funcional:** almacén de secretos genérico por organización, más allá de las API keys de modelos: credenciales de nodos de acción (HTTP auth, tokens Slack, service accounts), y cualquier valor que el cliente marque como confidencial. Los defs referencian secretos por nombre (`{{secrets.mi_token}}`); el valor solo existe en claro en memoria durante la ejecución del nodo que lo usa. Ni la BD, ni el event log, ni los logs internos contienen jamás el valor — "secure by default" como hecho verificable, no como eslogan.
**Técnico:** reutiliza la infra de envelope encryption de F-030 (master key env/file → data key por tenant → AES-256-GCM por secreto; misma rotación). Tabla `secrets (tenant_id, name, ciphertext, nonce, created_by, created_at, rotated_at)` bajo RLS. Resolución en runtime al materializar la config del nodo, inmediatamente antes de ejecutar; el event log registra la referencia (`{{secrets.x}}`), nunca el valor resuelto. Redacción doble en el logger: por patrón y por valor conocido (los valores desencriptados en el request se registran en la denylist del redactor durante la vida del run). Escritura write-only: la API nunca devuelve el valor de un secreto, solo metadatos.
**Frontal:** settings → "Secrets": crear (el valor se introduce una vez y no puede volver a leerse), listar (nombre, fecha, rotación), rotar, eliminar con aviso de defs que lo referencian. En la pestaña Versions/YAML: validación de que toda referencia `{{secrets.*}}` existe antes de permitir promote.
**API/CLI:** `PUT /v1/secrets/{name}`, `DELETE /v1/secrets/{name}`, `GET /v1/secrets` (solo metadatos) — scope `admin`; `trazium secrets set <name>` (lee de stdin, apto para CI).
**DoD:** dump completo de BD sin material utilizable (test de patrones, mismo harness que F-030); run que usa un secreto → su event log y payloads no contienen el valor (test automático de fuga); rotar un secreto → el siguiente run usa el valor nuevo sin tocar el def; promote con referencia a secreto inexistente → bloqueado con error claro.

## M4 · ReplayKit v0 (6d)

### F-040 · Timeline de ejecución (3d) `CORE` (la demo ES el producto)
**Funcional:** vista detalle del run: timeline paso a paso con I/O, duración, estado, decisiones — el "mira exactamente qué pasó".
**Técnico:** timeline derivada del log (payloads lazy vía URLs firmadas); JSON viewer; supersede la vista raw de F-011 (que queda como pestaña "Raw").
**Frontal:** ES frontal. Estilo ledger del design system, paso seleccionado → panel I/O.
**API/CLI:** ya cubierta (`GET /v1/runs/{id}/events`); `trazium logs <run>` imprime la timeline en terminal.
**DoD:** de "falló" a "veo el input exacto del paso" en ≤3 clics; run de 50 pasos fluido (<1s).

### F-041 · Re-run desde paso (2d) `CORE`
**Funcional:** relanzar desde el paso exacto que falló, con el estado que había.
**Técnico:** reconstrucción de contexto hasta seq N desde el log; run hijo `{parent_run, resumed_from}`.
**Frontal:** botón "Replay from here" en cada paso; link padre↔hijo en ambas vistas.
**API/CLI:** `POST /v1/runs/{id}/replay {from_seq}`.
**DoD:** fallo en 4/6 → replay no re-ejecuta 1-3 (verificable en log) y completa; funciona desde UI y API.

### F-042 · Vista de agente (1d) `[post-beta ok]`
**Funcional:** sub-timeline por iteración del agente: qué pensó, qué tool, qué recibió.
**Frontal:** ES frontal (expande F-040 para pasos agente).
**DoD:** 5 iteraciones legibles de un vistazo; prompt/respuesta por iteración accesibles.

## M5 · SaaS shell (13d)

### F-050 · App + auth + orgs (3d) `SHELL`
**Funcional:** registro, login, org con miembros; la casa de todo.
**Técnico:** TanStack Start + better-auth (email+pass, Google). Org-céntrico; invitaciones (Resend); sesión → `app.tenant_id`. Tema tinta-cobre, sidebar.
**Frontal:** ES frontal: onboarding, settings de org, gestión de miembros.
**API/CLI:** `trazium login` (device flow o token pegado).
**DoD:** signup→org→invitar→segundo usuario ve los mismos workflows; smoke test de rutas sin sesión → 401/redirect.

### F-051 · Billing Stripe (2d) `SHELL`
**Funcional:** trial 14 días con tarjeta, Early Access 149€ congelado, portal de cliente.
**Técnico:** Checkout + Portal + webhooks → `entitlements` → `tenant_limits`. Estados trialing/active/past_due/read_only.
**Frontal:** página plan y uso (días de trial, límites, botón portal); banner de trial.
**API/CLI:** n/a (deliberado: billing solo por UI).
**DoD:** alta→trial→cobro día 15 (test clock); impago → read_only sin borrar datos.

### F-052 · Enforcement de cuotas (2d) `CORE`
**Funcional:** límites del plan aplicados solos y con avisos; nunca cortar un workflow en producción por sorpresa.
**Técnico:** retención = drop de particiones por tier (job nocturno) + lifecycle R2; storage diario con aviso a 80% y degradación avisada.
**Frontal:** settings → "Usage": storage, retención, concurrencia con barras; avisos por email a 80/95%.
**API/CLI:** `GET /v1/usage` completa.
**DoD:** retención test 1 día → eventos viejos fuera, cadenas activas verificables; contador visible y correcto.

### F-053 · Editor visual de workflows (5d) `SHELL`
**Funcional:** construir workflows arrastrando nodos, configurarlos y guardar creando versión — la puerta para el usuario no-CLI.
**Técnico:** @xyflow/react, nodos custom del design system, panel config tipado por nodo, validación de grafo, guardar → canon+hash → opción promote. Sin autolayout/undo avanzado `[post-beta ok]`. **Válvula de calendario:** si M0-M4 se retrasan, la beta puede salir CLI+YAML-first con un editor read-only (2d) y esta feature completa pasa a post-beta — los design partners técnicos no se bloquean.
**Frontal:** ES frontal.
**API/CLI:** el guardado usa los mismos endpoints que la CLI (una sola ruta de escritura).
**DoD:** workflow demo completo solo con UI en <15 min; guardar sin cambios no crea versión.

### F-054 · Onboarding wizard (1d) `[post-beta ok — en beta lo haces tú]` `CONCIERGE`
**Funcional:** registro → API key → template → primer run en <10 min sin ayuda.
**Frontal:** stepper 3 pasos + 2-3 templates + "run demo".
**DoD:** usuario externo completa solo; evento de activación registrado.

## M6 · Package Recruiting — concierge (5d)

### F-060 · Workflow screening de CVs (2d) `CONCIERGE`
**Funcional:** lote de candidaturas (CSV/webhook ATS) → scoring estructurado con justificación por criterio, auditable candidato a candidato.
**Técnico:** def en `packages/recruiting/`: ingesta → extracción con schema → scoring por rúbrica (pesos en el def) → Sheets+webhook. HITL opcional en franjas dudosas.
**Frontal:** los runs del package usan la timeline estándar; vista de resultados = el Sheet del cliente (deliberado en v1).
**API/CLI:** el package se versiona/instala como defs → push/promote estándar.
**DoD:** 50 CVs procesados; cada score trazable a su extracción; rúbrica editable sin código.

### F-061 · Workflow síntesis de entrevistas (1d) `CONCIERGE`
**Funcional:** transcripciones → síntesis estructurada comparable con citas verificables.
**DoD:** 3 entrevistas del mismo candidato → consolidado con citas literales trazables al log.

### F-062 · Plantilla de evidencia AI Act (1d) `CONCIERGE`
**Funcional:** documento de evidencia Anexo III generado desde runs reales (modelo, rúbrica, supervisión humana, evals de sesgo). Manual en beta; automatización en F-143.
**Frontal:** n/a en v1 (entregable directo tuyo).
**DoD:** documento completo para un design partner con sus datos reales; contrastado con guías AESIA.

### F-063 · Instalación del package (1d) `CONCIERGE`
**Funcional:** bundle versionado (defs+policy con manifest hasheado) importable en la cuenta del cliente — mecánicamente real aunque lo ejecutes tú.
**API/CLI:** `trazium push --bundle packages/recruiting` (la CLI ya lo cubre); registro de versión de package por tenant.
**DoD:** mismo bundle hash instalado en 2 partners; actualización = push+promote registrado.

## M7 · Hardening → 🔶 beta / 🚀 lanzamiento (5d)

### F-070 · Observabilidad interna (1d) `SHELL` — tracing+Sentry+métricas. **DoD:** error en prod llega a Sentry con tenant/run.
### F-071 · Backups + runbook (1d) `CORE` — pg_dump→R2 30d + restore probado y cronometrado. **DoD:** restore <1h documentado.
### F-072 · Seguridad de lanzamiento (1d) `CORE` — rate limits, headers, Turnstile signup, cargo/pnpm audit, checklist OWASP archivada (evidencia CRA propia). **DoD:** checklist completa firmada con fecha.
### F-073 · Docs mínimas (2d) `SHELL` — trazium.dev: quickstart 10-min, conceptos (runs/log/refs/replay), referencia de nodos, **referencia /v1 y CLI** (nuevo en v2), FAQ BYOK. **DoD:** dev externo llega al primer run vía UI Y vía CLI solo con docs.

**🚀 LANZAMIENTO = M0-M7 done.**

---

# FASE 2 · POST-LANZAMIENTO (M8-M12) — por tirón real de clientes

## M8 · CI/CD pulido (4d — reducido en v2: lo esencial ya salió en M1)
### F-080 · CLI completa (1.5d) — `runs --watch`, `logs`, `diff`, homebrew tap, shell completions. **DoD:** brew install trazium funciona.
### F-081 · OpenAPI + docs API (1d) — spec generada, publicada en trazium.dev, ejemplos por endpoint. **DoD:** un dev integra sin preguntarte.
### F-082 · GitHub Action oficial (0.5d) — envuelve la CLI; repo demo público. **DoD:** PR→merge→deploy visible en el log.
### F-083 · Diff de versiones en UI (1d) — diff estructural del JSON canónico, legible por nodo/campo, integrado en el confirm de promote. **DoD:** cambio de prompt → línea exacta visible antes de promover.


## M9 · Agent harness & human oversight (12d) — *nuevo en v3*

> La taxonomía completa de supervisión humana del AI Act (Art. 14) queda cubierta así: **human-IN-the-loop** = F-033 (aprobación por paso, ya en fase 1/fast-follow) · **human-ON-the-loop** = F-152 (supervisión en vivo con intervención) · **human-IN-command** = F-153 (mando y kill-switch). El harness (F-150/F-151) es la ingeniería que hace que el agente sea gobernable en primer lugar.

### F-150 · Agent harness engineering (3d) `CORE`
**Funcional:** el arnés operativo del agente, configurable y versionado: qué tools puede usar, con qué argumentos válidos, qué outputs son aceptables, cuándo reintentar y cuándo pararse — el "modelo + arnés = agente fiable" hecho producto.
**Técnico:** bloque `harness` en el def del nodo agente (content-addressed como todo): tool allowlist con JSON-schema de argumentos por tool (validación pre-ejecución), output guards (schema/regex sobre resultados), retry policy por tool (n, backoff), stop conditions (errores consecutivos, patrones de output), scoping de credenciales por tool. Violación → evento `harness.violation` + acción (block|fail|approval).
**Frontal:** sección "Harness" en la config del agente; violaciones visibles en la timeline con la regla exacta que saltó.
**API/CLI:** vive en el def → push/promote estándar; el hash del harness queda pinneado en cada run.
**DoD:** agente intenta tool fuera de allowlist → bloqueado con evento y regla; argumento inválido rechazado ANTES de ejecutar la tool (test); harness distinto = hash de def distinto.

### F-151 · Loop engineering (3d) `CORE`
**Funcional:** control fino del bucle agéntico: el contexto no explota, el loop sabe cuándo ha terminado de verdad, y cada iteración es medible.
**Técnico:** gestión de contexto configurable (ventana deslizante / summarización del historial con el propio modelo, registrada como evento), paso de reflexión opcional cada N iteraciones, condiciones de terminación custom (éxito declarado por schema del output, no solo "el modelo dejó de pedir tools"), telemetría por iteración (tokens, coste estimado, latencia).
**Frontal:** en la vista de agente (F-042): gráfico tokens/coste por iteración + marca de dónde se resumió contexto.
**API/CLI:** en el def; telemetría en `GET /v1/runs/{id}/events`.
**DoD:** loop de 20 iteraciones no supera el límite de contexto (summarización verificable en el log); terminación por condición custom registrada con el output que la satisfizo.

### F-152 · Human-on-the-loop: supervisión en vivo (3d) `CORE`
**Funcional:** el humano observa agentes en ejecución y puede intervenir: pausar, reanudar o matar un run en vuelo — sin aprobar cada paso, pero con la mano en el freno. Intervención = evidencia.
**Técnico:** señal de control cooperativa chequeada entre pasos y entre iteraciones del loop (no kill -9: parada limpia en el siguiente checkpoint). Estados `paused` reanudable. Eventos `run.paused|resumed|cancelled {actor, reason}`.
**Frontal:** vista "Live": runs activos en tiempo real (SSE), botones pause/kill con confirmación + razón obligatoria.
**API/CLI:** `POST /v1/runs/{id}/pause|resume|cancel {reason}`; `trazium kill <run>`.
**DoD:** kill a mitad de iteración → parada limpia en <2s en el siguiente checkpoint; el evento lleva actor humano y razón; reanudar una pausa continúa exactamente donde estaba.

### F-153 · Human-in-command: mando y kill-switch (3d) `CORE`
**Funcional:** la autoridad última es humana y demostrable: parada de emergencia por workflow, entorno u organización entera, y fronteras de delegación — acciones que un agente JAMÁS ejecuta sin humano, decididas a nivel org. El Art. 14 del AI Act, hecho consola.
**Técnico:** kill-switch jerárquico (workflow/env/org): detiene runs activos (vía F-152), drena la cola, bloquea nuevos lanzamientos hasta re-armado explícito (dos pasos, razón obligatoria). Delegation boundaries como policy org-wide especial (hereda F-111): patrones de acción que fuerzan approval siempre, no rebajables por ningún workflow. Todo movimiento → eventos.
**Frontal:** consola de mando en settings: estado por entorno, botón de emergencia (confirmación fuerte), historial de activaciones; banner rojo global mientras esté activo.
**API/CLI:** `POST /v1/killswitch {scope, reason}` (scope `admin`); `trazium stop --org`.
**DoD:** kill-switch org → todo detenido en <5s y ningún run nuevo arranca (test); boundary org impide auto-ejecución de la acción vetada aunque el workflow no declare approval; el informe de evidencia (F-090) incluye las activaciones.

## M10 · Export de evidencia + verificador OSS (5d)
### F-090 · Export JSONL + manifest (2d) `CORE` — endpoint streaming: `events.jsonl` + `payloads/` + `manifest.json {chain_head, algos, sha256}`. **Frontal:** botón "Export evidence" en run/rango. **API/CLI:** `GET /v1/runs/{id}/export`; `trazium export`. **DoD:** run de 200 pasos <30s; el jsonl entra en jq/Splunk directo.
### F-091 · Verificador standalone OSS (2d) — repo público `trazium/verify` (Apache-2.0, Rust, <500 líneas, cero deps del core). **DoD:** verifica export real; detecta 1 byte alterado; release firmada; README con modelo de amenaza.
### F-092 · Sello en el export + página de verificación (1d) — portada del export con el sello de custodia + instrucciones de verificación para el auditor. **DoD:** un design partner entrega evidencia a su compliance sin tu ayuda.

## M11 · Testing avanzado (7d)
### F-100 · Cassettes (3d) `CORE` — modo replay del runtime: outputs servidos desde el run grabado (match por paso+input hash; política fail|live si difiere). **Frontal:** "Save as cassette" en el run; lista de cassettes por workflow. **API/CLI:** `POST /v1/runs {mode: cassette, cassette_id}`; `trazium test`. **DoD:** cambio de prompt detectado contra cassette; cero llamadas externas en modo cassette (test de red).
### F-101 · Fault injection (2d) — faults por nodo `{node: timeout|500|malformed}` en runs de test. **Frontal:** selector de faults al lanzar run de test. **DoD:** matriz de 3 faults documentada como runs con comportamientos visibles.
### F-102 · Suites en CI (2d) — manifest de suite (cassettes+asserts), `trazium test` con exit code, integrado en la Action. **DoD:** PR que rompe un workflow falla en GitHub Actions con reporte legible.

## M12 · Policy-as-code completo + alertas (7d)
### F-110 · Policies versionadas ejecutables (3d) `CORE` — schema propio (budget, allowed_tools, require_approval_on, deny_patterns), evaluador Rust auditable, content-addressed, vinculadas por ref; violación → evento + acción (block|approval|warn). **Frontal:** pestaña Policies del workflow: versión activa, violaciones recientes. **API/CLI:** push/promote estándar (son definitions). **DoD:** budget corta agente desbocado con evento; el run muestra el policy hash activo; cambiar policy vía ref sin tocar el workflow.
### F-111 · Policies org-wide + herencia (2d) — merge org→entorno→workflow, "más restrictivo gana". **Frontal:** settings → Policies de organización. **DoD:** policy org aplica a workflow que no la declara.
### F-112 · Alertas (2d) — reglas sobre el stream (tipo+condiciones) → email/Slack/webhook, dedupe+throttle. **Frontal:** CRUD de reglas + historial de alertas. **API/CLI:** `GET/POST /v1/alert-rules`. **DoD:** fallo en prod → Slack <30s con link al run.

## M12b · Migradores (consolidado de v5 — ⚠️ verificar contra v5 local)

> **Gate de demanda explícito:** no se construye hasta 3+ peticiones de prospectos o un deal donde la migración sea condición de cierre. Mientras tanto: **migración concierge** (la haces tú a mano con el cliente). Señales registradas hasta la fecha: 1/3 (Santander opera n8n — señal indirecta, jul-2026).
> **Lenguaje honesto obligatorio:** best-effort con gap report de lo no convertible. La palabra "seamless" está prohibida en backlog y comunicaciones.
> **Prioridad de plataformas:** n8n → Flowise → Make (Workato solo por deal). **v1 = importador CLI mínimo viable**; el conversor multi-plataforma completo es estado final deseable, no compromiso.

### F-115 · IR compartida + importador n8n (CLI) `CORE`
**Funcional:** `trazium import --from n8n <export.json>` → defs Trazium + gap report (nodos sin equivalente, listados con honestidad).
**Técnico:** representación intermedia (IR) compartida como framework de todos los adaptadores: cada plataforma nueva solo escribe su parser → IR; IR → def Trazium es común y se escribe una vez.
**DoD:** workflow n8n real de un prospecto importado; gap report legible; lo convertible corre.

### F-116 · Adaptador Flowise `SHELL` — parser Flowise → IR. **DoD:** flujo Flowise de ejemplo importado con gap report.
### F-117 · Adaptador Make `SHELL` — parser Make → IR. **DoD:** escenario Make de ejemplo importado con gap report.

---

# FASE 3 · GA Y ENTERPRISE (M13-M16) — activar por señal de demanda

## M13 · GA multi-tier (5d)
### F-120 · Tiers Pro/Business (2d) — matriz GA en Stripe, EA congelado respetado, pricing público. **DoD:** upgrade/downgrade self-serve con límites aplicados.
### F-121 · Packages self-serve (2d) — instalar Recruiting desde UI, suscripción package, updates con changelog. **DoD:** instalación sin ti en <5 min.
### F-122 · Packages Sales/Support (1d esqueleto c/u) — solo con ≥5 peticiones reales.

## M14 · Enterprise readiness (10d)
### F-130 · RBAC (3d) — owner/admin/editor/approver/viewer, permisos por entorno; cambios de rol → evento. **Frontal:** matriz de roles en settings. **DoD:** viewer no puede promote (test rol×acción).
### F-131 · SSO OIDC (3d) — OIDC genérico (Entra/Google/Okta), JIT provisioning; SAML vía WorkOS solo si un deal lo exige. **DoD:** login con Entra de tenant de prueba.
### F-132 · Multi-entorno completo (2d) — staging + gates de policy en promociones (suite verde exigible vía F-102). **Frontal:** pipeline visual dev→staging→prod en Versions. **DoD:** promote bloqueado si staging sin suite verde cuando la policy lo exige.
### F-133 · Audit del plano de control (2d) — toda acción de usuario también al event log; el producto se audita a sí mismo. **Frontal:** pestaña "Audit" en settings. **DoD:** "¿quién cambió esta policy y cuándo?" respondible desde la UI.

## M15 · Dedicated + self-hosted (15d — construir contra el primer deal firmado)
### F-140 · Artefacto self-hosted (5d) `CORE` — docker compose único, config TOML, licencia fichero firmado ed25519 offline, flag air-gap (cero llamadas salientes). **DoD:** instalación en VM limpia sin internet <1h con docs.
### F-141 · Provisioning Dedicated (3d) — Terraform/script: Hetzner + cliente.trazium.app + backups; runbook. **DoD:** instancia nueva <30 min; upgrade con ventana probado.
### F-142 · Updates offline + docs enterprise (3d) — bundles firmados air-gap, guía VPC/on-prem, matriz de requisitos. **DoD:** update offline aplicado y verificado en la VM de F-140.
### F-143 · Compliance Pack AI Act (4d) — automatización de F-062: informes desde el log (obligaciones de logging/trazabilidad, supervisión humana, versiones), plantillas por sector según guías AESIA. **Frontal:** "Generate compliance report" por periodo. **DoD:** informe de un trimestre en <5 min, validado con tu criterio de consultor.

---


## M16 · Responsible AI & cobertura AI Act (22d) — *nuevo en v4 · fase 3 · activar por deal, es el Compliance Pack expandido*

> **Matriz de cobertura AI Act → producto.** Doble uso: roadmap interno y collateral de venta enterprise ("enséñame cómo cubrís el artículo X"). Estados: ✅ cubierto por features existentes · 🔶 nueva feature abajo · 🏛️ deber organizativo del cliente donde Trazium aporta la evidencia, no el proceso.

| Artículo AI Act | Obligación | Cobertura |
|---|---|---|
| Art. 4 · Alfabetización | Formación del personal | 🏛️ (tu consultoría; docs de Trazium ayudan) |
| Art. 9 · Gestión de riesgos | Sistema de gestión de riesgos continuo | 🔶 F-161 |
| Art. 10 · Datos y gobernanza | Calidad, sesgos, relevancia de datos | 🔶 F-169 (evals de sesgo) + lineage ya existente (payload hashes) |
| Art. 11 + Anexo IV · Documentación técnica | Doc técnica completa y actualizada | 🔶 F-162 |
| Art. 12 · Registro de eventos | Logging automático durante todo el ciclo de vida | ✅ El event log ES esto (F-011/012/090) — tu artículo estrella |
| Art. 13 · Transparencia e instrucciones de uso | Info clara al deployer | 🔶 F-162 (genera instrucciones) + F-160 |
| Art. 14 · Supervisión humana | Medidas de supervisión efectivas | ✅ F-033 (in-the-loop) + F-152 (on-the-loop) + F-153 (in-command) |
| Art. 15 · Precisión, robustez, ciberseguridad | Niveles apropiados y consistentes | ✅ parcial (cassettes F-100, faults F-101) + 🔶 F-163 |
| Art. 17 · Sistema de gestión de calidad | QMS del proveedor | 🏛️ + evidencia desde F-090/F-162 |
| Art. 26 · Obligaciones del deployer | Uso conforme, supervisión, logs | ✅ (logs+oversight de serie) + F-143 informes |
| Art. 27 · Evaluación de impacto en derechos fundamentales (FRIA) | Para deployers públicos/ciertos privados | 🔶 F-164 |
| Art. 49-51 · Registro UE / clasificación | Registro del sistema | 🏛️ (F-161 aporta la clasificación documentada) |
| Art. 50 · Transparencia (IA interactiva y contenido generado) | Aviso de IA + marcado de contenido | 🔶 F-165 |
| Art. 72 · Monitorización post-comercialización | Plan y ejecución de monitoring | 🔶 F-166 (con F-163 como motor) |
| Art. 73 · Notificación de incidentes graves | Reporte con plazos | 🔶 F-166 |
| Art. 86 · Derecho a explicación de decisiones individuales | Explicación clara y significativa | 🔶 F-160 |

### F-160 · Explainability report por run (2d) `CORE`
**Funcional:** para cualquier run que afecte a una persona (screening, scoring, decisión), un informe legible: qué decidió el sistema, en qué se basó, qué reglas aplicaron, quién supervisó — el Art. 86 pulsando un botón.
**Técnico:** generador que recorre el log del run: cadena de `agent.decision` + rationales, inputs relevantes (refs), policy/harness hashes aplicados, aprobaciones humanas; render a MD/PDF con plantilla por tipo de workflow.
**Frontal:** botón "Explain this run" en la timeline; para packages de decisión (Recruiting), sección "Explicación" por candidato.
**API/CLI:** `GET /v1/runs/{id}/explanation`.
**DoD:** informe de un run de Recruiting comprensible por un no-técnico (test con humano real); toda afirmación del informe trazable a un evento.

### F-161 · Risk register por workflow (2d)
**Funcional:** cada workflow declara su clasificación AI Act (prohibido/alto/limitado/mínimo) y sus riesgos con mitigaciones vinculadas — el Art. 9 vivo, no un Excel muerto.
**Técnico:** bloque `risk` en el def (versionado): clasificación justificada, riesgos identificados, mitigación → referencia a policy/harness/eval concretos (hashes). Cambios de clasificación → evento.
**Frontal:** pestaña "Risk" del workflow con semáforo de mitigaciones (¿la policy referenciada sigue activa?).
**DoD:** workflow de alto riesgo sin mitigaciones vinculadas → warning bloqueante en promote a prod (configurable por org).

### F-162 · Documentación técnica Anexo IV autogenerada (3d)
**Funcional:** el documento que todo proveedor de alto riesgo debe mantener (descripción del sistema, capacidades, límites, datos, validación) generado desde lo que ya existe: defs, versiones, evals, logs.
**Técnico:** compilador de doc: def+harness+risk register+resultados de evals+estadísticas de runs → estructura Anexo IV en MD/PDF; regenerable por versión (el doc queda ligado al hash del sistema documentado).
**Frontal:** "Generate technical documentation" por workflow+versión.
**DoD:** doc completo de un workflow real contrastado contra la checklist del Anexo IV y las guías AESIA; regenerarlo tras un cambio refleja el cambio.

### F-163 · Evals continuas y drift (3d) `CORE`
**Funcional:** la precisión no se declara, se mide en continuo: suites de evaluación programadas sobre runs reales y golden sets, con alertas cuando el comportamiento deriva.
**Técnico:** eval definitions (versionadas): golden sets, métricas (exact/schema/LLM-judge con el modelo del cliente), scheduling sobre muestras de producción; series temporales por workflow+versión de modelo; alertas (F-112) sobre umbrales.
**Frontal:** pestaña "Evals": tendencia por métrica, comparación entre versiones de modelo, drift señalado.
**API/CLI:** `trazium eval run`; resultados por API.
**DoD:** cambio de versión de modelo del provider → el drift se detecta y alerta antes de 24h (test simulado); resultados exportables como evidencia (F-090).

### F-164 · FRIA generator (2d)
**Funcional:** la Evaluación de Impacto en Derechos Fundamentales (Art. 27) pre-rellenada con los datos reales del sistema: propósito, categorías de afectados, riesgos, medidas de supervisión — el consultor (tú) valida en horas, no días.
**Técnico:** plantilla estructurada alimentada del risk register + harness + oversight config + estadísticas; huecos marcados para juicio humano (deliberadamente no automatizables).
**DoD:** FRIA de un cliente real completada en <2h de trabajo humano partiendo del generado.

### F-165 · Transparency toolkit — Art. 50 (2d)
**Funcional:** cumplir transparencia sin que el cliente lo programe: aviso "estás interactuando con IA" listo para incrustar, y marcado de contenido generado.
**Técnico:** endpoint/snippet de disclosure por workflow interactivo; marcado de outputs generados (metadatos estándar + manifiesto de procedencia ligado al run hash — la procedencia C2PA-style barata: el log ya es la prueba).
**DoD:** chatbot demo muestra el aviso conforme a las guías; un output marcado es trazable a su run.

### F-166 · Post-market monitoring + incidentes graves (2d)
**Funcional:** el plan del Art. 72 ejecutándose solo (evals+alertas+métricas = el monitoring), y cuando algo grave pasa, el flujo del Art. 73: incidente documentado con evidencia del log, plazos, y borrador de notificación a la autoridad.
**Técnico:** entidad `incident` (severidad, runs vinculados, timeline, export de evidencia asociado); recordatorios de plazos (15 días / 2 en casos graves); plantilla de notificación AESIA.
**Frontal:** "Report incident" desde cualquier run; registro de incidentes en settings.
**DoD:** incidente simulado → dossier completo (descripción+evidencia+plazos) en <30 min.

### F-167 · Dashboards operativos (2d) `SHELL`
**Funcional:** la vista de plataforma: coste estimado, latencia, error-rate, throughput y aprobaciones pendientes por workflow/entorno — observabilidad de negocio, no solo forense.
**Técnico:** agregaciones sobre el event log (PG; si duele, la señal para la proyección ClickHouse); widgets por workflow con series 30d.
**DoD:** "¿cuánto nos cuesta este workflow al mes y cuánto falla?" respondible en un vistazo.

### F-168 · Export OpenTelemetry (1d) `SHELL`
**Funcional:** los runs como traces OTLP hacia el APM que el cliente ya tiene (Datadog/Grafana/Jaeger) — Trazium se suma a su observabilidad, no la sustituye.
**Técnico:** exporter OTLP opcional: run=trace, paso=span, atributos con hashes (nunca payloads); config por org.
**DoD:** un run visible en Grafana Tempo del cliente con spans correctos y links de vuelta a Trazium.

### F-169 · Bias & fairness eval harness (3d) `CORE`
**Funcional:** para workflows que deciden sobre personas: evaluación de sesgo sistemática (distribuciones de resultados por grupos, métricas de paridad), documentada como evidencia — generaliza lo que Recruiting hace a mano.
**Técnico:** framework de evals de fairness sobre F-163: atributos protegidos declarados (solo si el cliente los aporta, con base legal suya), métricas (demographic parity, equalized odds simplificadas), reporte con intervalos y advertencias metodológicas honestas (n pequeño, proxies).
**DoD:** eval de sesgo del package Recruiting ejecutada y reportada; el informe declara explícitamente sus límites metodológicos.


---

## Resumen de esfuerzo

| Fase | Milestones | Días ideales | Calendario aprox. |
|---|---|---|---|
| Sprint 1 + Sprint 2 (→ 4-nov) | selección M0-M5+M7 | ~49d (+1d F-034, absorbido) | 14-jul → 4-nov (luna de miel fuera) |
| Fast-follow + fase 2 | resto fase 1 + M8-M12b (incl. harness/oversight y migradores) | ~50d + migradores | nov 2026→mar 2027, intercalado con ventas |
| GA + Enterprise | M13-M16 (incl. Responsible AI/AI Act 22d) | ~52d | 2027, por demanda y por deal |

**Las tres reglas siguen mandando:** WIP=1 · el DoD es "hecho" · M8+ no existe hasta M7 en producción. Y la métrica de salud v2 es más exigente que la v1: cada semana debe terminar con algo que un design partner **usa** — no que tú demuestras. Si una semana no lo produce, la feature era demasiado grande: pártela.
