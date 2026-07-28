-- Seed the register with the three founding entries, in both languages.
-- Idempotent: safe to run repeatedly against the same database.
--
-- Run after db/init_blog.sql:
--   psql "$DATABASE_URL" -f db/init_blog.sql -f db/seed_blog.sql

begin;

-- ============================================================
-- Author
-- ============================================================

insert into blog_authors (name, slug, headline, headline_es, email)
values (
    'Miguel Girón',
    'miguel-giron',
    'Founder of Trazium — former CTO and EU AI Act advisor.',
    'Fundador de Trazium — ex CTO y asesor del Reglamento Europeo de IA.',
    'hello@trazium.ai'
)
on conflict (slug) do update
    set name = excluded.name,
        headline = excluded.headline,
        headline_es = excluded.headline_es;

-- ============================================================
-- Tags
-- ============================================================

insert into blog_tags (name, slug) values
    ('Architecture', 'architecture'),
    ('Canonicalisation', 'canonicalisation'),
    ('Runtime', 'runtime'),
    ('Evidence', 'evidence')
on conflict (slug) do update set name = excluded.name;

-- ============================================================
-- Entry 01 — the log is the source of truth
-- ============================================================

insert into blog_posts (
    author_id, slug, status, language, translation_key,
    title, description, excerpt, content_markdown, content_html,
    takeaway_markdown, takeaway_html, reading_minutes, published_at
)
select
    a.id,
    'run-state-is-a-fold',
    'published',
    'en',
    'log-source-of-truth',
    'Run state is a fold, not a row',
    'Why Trazium derives every run''s state from its event log instead of storing it, and what recovery, replay and evidence get for free as a result.',
    'Most workflow engines keep a runs table with a status column. It is the obvious design, and it quietly makes three things impossible.',
    '(see content_html)',
    $html$
<p>Most workflow engines keep a <code>runs</code> table with a <code>status</code> column. A worker picks up a job, sets <code>status = 'running'</code>, does the work, sets <code>status = 'completed'</code>. It is the obvious design, and it quietly makes three things impossible.</p>
<p>You cannot answer <em>what happened</em>, only <em>what is true now</em>. You cannot recover a run that died between the work and the <code>UPDATE</code>. And you cannot prove that the row you are looking at is the row the system wrote, because the same code path that writes it can rewrite it.</p>
<p>Trazium does not have that column. Run state is a fold over the event log:</p>
<pre><code>pending → running → waiting_approval → completed | failed | cancelled</code></pre>
<p>Every one of those transitions is an event, appended and hashed. The current state is what you get by replaying the events in sequence order. There is nothing to keep in sync, because there is only one thing.</p>
<h2>What falls out for free</h2>
<p><strong>Recovery.</strong> On startup the runtime looks for runs whose last event is not terminal, and resumes from the last completed step. There is no reconciliation pass comparing a status column against reality, because the log <em>is</em> reality. Where resume is not safe — a node type that cannot be re-executed idempotently — that is documented per node type rather than assumed.</p>
<p><strong>Replay.</strong> From a run's timeline you can relaunch from the exact step that failed, with the state it had at that point. The state is not reconstructed from a snapshot; it is the fold up to that sequence number.</p>
<p><strong>Evidence.</strong> This is the one that matters commercially. A <code>status</code> column tells an auditor what a system claims. A hash-chained log tells them what the system did, and lets them check it:</p>
<pre><code>event_hash = blake3( canon(event) || prev_hash )</code></pre>
<p>The application role has no <code>UPDATE</code> and no <code>DELETE</code> on the events table. That grant is tested, not assumed — a test in CI asserts the role cannot write those statements.</p>
<h2>The cost</h2>
<p>Being honest about it: reads get more expensive. Rendering a run timeline means reading events rather than selecting one row, and aggregate questions ("how many runs failed last week") are folds over a partitioned table rather than an index scan on a status column.</p>
<p>We took that trade deliberately. Events are partitioned monthly with <code>pg_partman</code>, which also makes retention a partition drop instead of a delete storm. If aggregation in Postgres starts to hurt, that is the signal to add a projection into something built for it — and not before. A projection is a cache you can rebuild from the log. A status column is not.</p>
<h2>Where the boundary sits</h2>
<p>One thing does get written outside the log: <code>chain_heads</code>, holding the latest hash per run. It is written in the same transaction as the event it points at, which is what makes an append atomic — you cannot end up with an event whose predecessor's head was never advanced.</p>
<p>That is the whole exception, and it exists to serve the chain rather than to work around it.</p>
$html$,
    null,
    $html$<p>A projection is a cache you can rebuild from the log. A status column is not.</p>$html$,
    5,
    timestamptz '2026-06-12 09:00:00+00'
from blog_authors a where a.slug = 'miguel-giron'
on conflict (slug) do update
    set title = excluded.title,
        description = excluded.description,
        content_html = excluded.content_html,
        takeaway_html = excluded.takeaway_html,
        status = excluded.status,
        published_at = excluded.published_at;

insert into blog_posts (
    author_id, slug, status, language, translation_key,
    title, description, excerpt, content_markdown, content_html,
    takeaway_html, reading_minutes, published_at
)
select
    a.id,
    'el-estado-es-un-fold',
    'published',
    'es',
    'log-source-of-truth',
    'El estado de una ejecución es un fold, no una fila',
    'Por qué Trazium deriva el estado de cada ejecución de su registro de eventos en lugar de almacenarlo, y qué obtienen gratis la recuperación, el replay y la evidencia.',
    'Casi todos los motores de flujos guardan una tabla runs con una columna status. Es el diseño evidente, y en silencio vuelve imposibles tres cosas.',
    '(ver content_html)',
    $html$
<p>Casi todos los motores de flujos mantienen una tabla <code>runs</code> con una columna <code>status</code>. Un worker toma un trabajo, pone <code>status = 'running'</code>, hace la tarea y pone <code>status = 'completed'</code>. Es el diseño evidente, y en silencio vuelve imposibles tres cosas.</p>
<p>No puedes responder <em>qué pasó</em>, solo <em>qué es cierto ahora</em>. No puedes recuperar una ejecución que murió entre el trabajo y el <code>UPDATE</code>. Y no puedes demostrar que la fila que estás mirando es la fila que el sistema escribió, porque la misma ruta de código que la escribe puede reescribirla.</p>
<p>Trazium no tiene esa columna. El estado de una ejecución es un fold sobre el registro de eventos:</p>
<pre><code>pending → running → waiting_approval → completed | failed | cancelled</code></pre>
<p>Cada una de esas transiciones es un evento, anexado y hasheado. El estado actual es lo que obtienes al reproducir los eventos en orden de secuencia. No hay nada que mantener sincronizado, porque solo hay una cosa.</p>
<h2>Lo que sale gratis</h2>
<p><strong>Recuperación.</strong> Al arrancar, el runtime busca ejecuciones cuyo último evento no sea terminal y reanuda desde el último paso completado. No hay una pasada de reconciliación comparando una columna de estado contra la realidad, porque el log <em>es</em> la realidad. Cuando reanudar no es seguro —un tipo de nodo que no puede reejecutarse de forma idempotente— eso se documenta por tipo de nodo en lugar de darse por supuesto.</p>
<p><strong>Replay.</strong> Desde la línea temporal de una ejecución puedes relanzar exactamente desde el paso que falló, con el estado que tenía en ese punto. Ese estado no se reconstruye desde una instantánea: es el fold hasta ese número de secuencia.</p>
<p><strong>Evidencia.</strong> Esta es la que importa comercialmente. Una columna <code>status</code> le dice a un auditor lo que un sistema afirma. Un log encadenado por hash le dice lo que el sistema hizo, y le deja comprobarlo:</p>
<pre><code>event_hash = blake3( canon(event) || prev_hash )</code></pre>
<p>El rol de aplicación no tiene <code>UPDATE</code> ni <code>DELETE</code> sobre la tabla de eventos. Ese grant se comprueba, no se supone: un test en CI afirma que el rol no puede ejecutar esas sentencias.</p>
<h2>El coste</h2>
<p>Siendo honestos: las lecturas salen más caras. Pintar la línea temporal de una ejecución significa leer eventos en lugar de seleccionar una fila, y las preguntas agregadas («cuántas ejecuciones fallaron la semana pasada») son folds sobre una tabla particionada en vez de un recorrido de índice sobre una columna de estado.</p>
<p>Aceptamos ese intercambio a propósito. Los eventos se particionan por mes con <code>pg_partman</code>, lo que además convierte la retención en un drop de partición en lugar de una tormenta de borrados. Si la agregación en Postgres empieza a doler, esa es la señal para añadir una proyección a algo construido para ello, y no antes. Una proyección es una caché que puedes reconstruir desde el log. Una columna de estado no.</p>
<h2>Dónde está la frontera</h2>
<p>Una cosa sí se escribe fuera del log: <code>chain_heads</code>, que guarda el último hash por ejecución. Se escribe en la misma transacción que el evento al que apunta, y eso es lo que hace atómico un append: no puedes acabar con un evento cuya cabeza predecesora nunca avanzó.</p>
<p>Esa es toda la excepción, y existe para servir a la cadena, no para esquivarla.</p>
$html$,
    $html$<p>Una proyección es una caché que puedes reconstruir desde el log. Una columna de estado no.</p>$html$,
    5,
    timestamptz '2026-06-12 09:00:00+00'
from blog_authors a where a.slug = 'miguel-giron'
on conflict (slug) do update
    set title = excluded.title,
        description = excluded.description,
        content_html = excluded.content_html,
        status = excluded.status,
        published_at = excluded.published_at;

-- ============================================================
-- Entry 02 — canonical form
-- ============================================================

insert into blog_posts (
    author_id, slug, status, language, translation_key,
    title, description, excerpt, content_markdown, content_html,
    takeaway_html, reading_minutes, published_at
)
select
    a.id,
    'two-yaml-files-one-hash',
    'published',
    'en',
    'canonical-form',
    'Two YAML files, one hash',
    'Content addressing only works if two independent producers agree byte for byte on what a definition is. That agreement is a specification, and it is enforced by golden vectors in CI.',
    'In Trazium a workflow is not a name. It is the hash of its canonical form.',
    '(see content_html)',
    $html$
<p>In Trazium a workflow is not a name. It is the hash of its canonical form. "Production" is a pointer to one such hash, and moving that pointer is an event carrying who moved it.</p>
<p>That design is only worth anything if the hash is stable. If reindenting a YAML file produces a new definition, content addressing stops being a feature and becomes an irritation — every cosmetic edit looks like a deploy.</p>
<p>So canonicalisation is a specification, not a helper function.</p>
<h2>What canon does</h2>
<p><code>canon</code> takes the parsed document — not the file — and emits one deterministic byte sequence:</p>
<ul>
<li><strong>Keys sort.</strong> Lexicographic, by code point, at every depth.</li>
<li><strong>Numbers normalise.</strong> <code>1.0</code>, <code>1.00</code> and <code>1</code> are the same number and serialise identically. Integers do not acquire a decimal point.</li>
<li><strong>Strings normalise.</strong> NFC, so a composed and a decomposed accent are the same string. This matters more than it sounds: a workflow authored on macOS and one authored on Linux can differ only in Unicode normalisation form and look identical in every editor.</li>
<li><strong>No insignificant whitespace survives.</strong> Indentation, trailing newlines and comment position are properties of the file, not of the definition.</li>
</ul>
<p>The result is hashed with BLAKE3. SHA-256 is computed alongside it for export manifests, because auditor tooling expects SHA-256 and arguing with that is not a good use of anyone's afternoon.</p>
<h2>Two producers must agree</h2>
<p>The canonicaliser lives in <code>crates/core</code>. But the browser also needs it — the app has to be able to show a definition's hash before it is pushed, and it cannot round-trip to the server for that without lying about what it is showing.</p>
<p>Two implementations of a specification will diverge. The only question is when you find out.</p>
<p>We find out in CI. The repository carries golden vectors: input documents paired with their expected canonical bytes and expected hash. Both implementations run against the same vectors on every push. A vector is added whenever a case turns out to be interesting — the first was an empty map nested inside a sequence, the one after that was a key that is a number in one YAML parser and a string in another.</p>
<p>That second one is the real lesson. Most canonicalisation bugs are not in the canonicaliser. They are in the parser upstream of it, quietly disagreeing about what the document says before canon ever sees it.</p>
<h2>Why not just hash the file</h2>
<p>Because then formatting is semantics, and every team that runs <code>prettier</code> on a repository would rewrite its entire deployment history.</p>
<p>The definition is what the document means. The file is one of many ways to write it down.</p>
$html$,
    $html$<p>The definition is what the document means. The file is one of many ways to write it down.</p>$html$,
    4,
    timestamptz '2026-07-02 09:00:00+00'
from blog_authors a where a.slug = 'miguel-giron'
on conflict (slug) do update
    set title = excluded.title,
        description = excluded.description,
        content_html = excluded.content_html,
        status = excluded.status,
        published_at = excluded.published_at;

insert into blog_posts (
    author_id, slug, status, language, translation_key,
    title, description, excerpt, content_markdown, content_html,
    takeaway_html, reading_minutes, published_at
)
select
    a.id,
    'dos-ficheros-yaml-un-hash',
    'published',
    'es',
    'canonical-form',
    'Dos ficheros YAML, un solo hash',
    'El direccionamiento por contenido solo funciona si dos productores independientes coinciden byte a byte en qué es una definición. Ese acuerdo es una especificación, y lo imponen los vectores dorados en CI.',
    'En Trazium un flujo no es un nombre. Es el hash de su forma canónica.',
    '(ver content_html)',
    $html$
<p>En Trazium un flujo no es un nombre. Es el hash de su forma canónica. «Producción» es un puntero a uno de esos hashes, y mover ese puntero es un evento que lleva quién lo movió.</p>
<p>Ese diseño solo vale algo si el hash es estable. Si reindentar un fichero YAML produce una definición nueva, el direccionamiento por contenido deja de ser una prestación y pasa a ser una molestia: cada edición cosmética parece un despliegue.</p>
<p>Así que la canonicalización es una especificación, no una función auxiliar.</p>
<h2>Qué hace canon</h2>
<p><code>canon</code> toma el documento parseado —no el fichero— y emite una única secuencia determinista de bytes:</p>
<ul>
<li><strong>Las claves se ordenan.</strong> Lexicográficamente, por punto de código, a cualquier profundidad.</li>
<li><strong>Los números se normalizan.</strong> <code>1.0</code>, <code>1.00</code> y <code>1</code> son el mismo número y se serializan igual. Los enteros no adquieren un punto decimal.</li>
<li><strong>Las cadenas se normalizan.</strong> NFC, de modo que un acento compuesto y uno descompuesto son la misma cadena. Esto importa más de lo que parece: un flujo escrito en macOS y otro escrito en Linux pueden diferir solo en la forma de normalización Unicode y verse idénticos en cualquier editor.</li>
<li><strong>No sobrevive ningún espacio en blanco insignificante.</strong> La indentación, los saltos finales y la posición de los comentarios son propiedades del fichero, no de la definición.</li>
</ul>
<p>El resultado se hashea con BLAKE3. SHA-256 se calcula a su lado para los manifiestos de exportación, porque las herramientas de los auditores esperan SHA-256 y discutirlo no es un buen uso de la tarde de nadie.</p>
<h2>Dos productores tienen que coincidir</h2>
<p>El canonicalizador vive en <code>crates/core</code>. Pero el navegador también lo necesita: la aplicación tiene que poder mostrar el hash de una definición antes de subirla, y no puede ir y volver del servidor sin mentir sobre lo que está enseñando.</p>
<p>Dos implementaciones de una especificación van a divergir. La única pregunta es cuándo te enteras.</p>
<p>Nosotros nos enteramos en CI. El repositorio lleva vectores dorados: documentos de entrada emparejados con sus bytes canónicos esperados y su hash esperado. Ambas implementaciones se ejecutan contra los mismos vectores en cada push. Se añade un vector cada vez que un caso resulta interesante; el primero fue un mapa vacío anidado dentro de una secuencia, y el siguiente una clave que es un número para un parser de YAML y una cadena para otro.</p>
<p>Esa segunda es la lección de verdad. La mayoría de los fallos de canonicalización no están en el canonicalizador: están en el parser que va por delante, discrepando en silencio sobre qué dice el documento antes de que canon llegue a verlo.</p>
<h2>Por qué no hashear el fichero y ya</h2>
<p>Porque entonces el formato sería semántica, y cualquier equipo que pase <code>prettier</code> a un repositorio reescribiría todo su historial de despliegues.</p>
<p>La definición es lo que el documento significa. El fichero es una de las muchas formas de escribirlo.</p>
$html$,
    $html$<p>La definición es lo que el documento significa. El fichero es una de las muchas formas de escribirlo.</p>$html$,
    4,
    timestamptz '2026-07-02 09:00:00+00'
from blog_authors a where a.slug = 'miguel-giron'
on conflict (slug) do update
    set title = excluded.title,
        description = excluded.description,
        content_html = excluded.content_html,
        status = excluded.status,
        published_at = excluded.published_at;

-- ============================================================
-- Entry 03 — the Postgres queue
-- ============================================================

insert into blog_posts (
    author_id, slug, status, language, translation_key,
    title, description, excerpt, content_markdown, content_html,
    takeaway_html, reading_minutes, published_at
)
select
    a.id,
    'the-queue-is-just-postgres',
    'published',
    'en',
    'postgres-queue',
    'The queue is just Postgres',
    'Dropping Redis was an operational decision before it was a technical one. Here is what replaces it, how fairness survives, and the condition under which we would reverse it.',
    'Trazium has no Redis. Work is claimed straight out of Postgres with FOR UPDATE SKIP LOCKED.',
    '(see content_html)',
    $html$
<p>Trazium has no Redis. Work is claimed straight out of Postgres:</p>
<pre><code>SELECT ... FROM queue
WHERE ...
FOR UPDATE SKIP LOCKED
LIMIT $1</code></pre>
<p><code>SKIP LOCKED</code> is what makes this ordinary rather than clever. Each worker takes rows nobody else holds a lock on, in one round trip, without a coordination protocol and without the lost-update race that a naive <code>SELECT</code> then <code>UPDATE</code> would have.</p>
<h2>The actual reason</h2>
<p>The technical case is fine but not decisive — at our expected volumes, a Postgres queue is comfortably fast enough and the difference would not show up in a user-visible latency number.</p>
<p>The operational case is decisive. Redis would be a second stateful service: a second thing to back up, a second thing to restore, a second thing to reason about at three in the morning, and a second failure mode where the queue and the event log disagree about what happened. One stateful dependency means one backup story and one restore drill — and that drill is timed and documented, not assumed.</p>
<p>There is also a self-hosting argument. Trazium ships as one image plus Postgres plus a bucket. Every service we add to that list is a service a customer in a regulated sector has to get approved.</p>
<h2>Fair sharing without a broker</h2>
<p>The part a queue library usually gives you is fairness, and losing it silently would be the real regression. Two tenants must not be able to steal each other's capacity.</p>
<p>That is a per-tenant semaphore in the worker, bounded by <code>tenant_limits.concurrency</code>, which is fed from entitlements. A tenant at its limit stops claiming work; it does not queue-jump and it does not starve its neighbours. <code>tokio</code> gives us the semaphore as a primitive, so this is a few dozen lines rather than a subsystem.</p>
<p>Runs parked in <code>waiting_approval</code> release their slot entirely. A workflow waiting on a human for two days holds nothing.</p>
<h2>Limits are events</h2>
<p>Every run carries hard bounds — total wall clock, per-step payload size, step count — all tiered. When one is breached the run ends with <code>run.failed { limit_exceeded }</code> rather than a generic crash, and that event says which limit and what the value was. A limit that fails opaquely is indistinguishable from a bug, and the support conversation costs more than the limit saved.</p>
<h2>When we would reverse this</h2>
<p>When the queue is <em>measurably</em> the bottleneck — not when it feels slow, and not when someone points out that Postgres is not a message broker.</p>
<p>The condition is specific: claim latency under production load becoming a meaningful share of end-to-end run latency, with the query already tuned and the index already correct. Until that number exists, adding Redis would be paying an operational cost for a performance benefit nobody has demonstrated.</p>
$html$,
    $html$<p>Until that number exists, adding Redis would be paying an operational cost for a performance benefit nobody has demonstrated.</p>$html$,
    4,
    timestamptz '2026-07-21 09:00:00+00'
from blog_authors a where a.slug = 'miguel-giron'
on conflict (slug) do update
    set title = excluded.title,
        description = excluded.description,
        content_html = excluded.content_html,
        status = excluded.status,
        published_at = excluded.published_at;

insert into blog_posts (
    author_id, slug, status, language, translation_key,
    title, description, excerpt, content_markdown, content_html,
    takeaway_html, reading_minutes, published_at
)
select
    a.id,
    'la-cola-es-solo-postgres',
    'published',
    'es',
    'postgres-queue',
    'La cola es solo Postgres',
    'Quitar Redis fue una decisión operativa antes que técnica. Esto es lo que ocupa su lugar, cómo sobrevive el reparto justo y la condición bajo la que daríamos marcha atrás.',
    'Trazium no tiene Redis. El trabajo se reclama directamente desde Postgres con FOR UPDATE SKIP LOCKED.',
    '(ver content_html)',
    $html$
<p>Trazium no tiene Redis. El trabajo se reclama directamente desde Postgres:</p>
<pre><code>SELECT ... FROM queue
WHERE ...
FOR UPDATE SKIP LOCKED
LIMIT $1</code></pre>
<p><code>SKIP LOCKED</code> es lo que hace que esto sea corriente en lugar de ingenioso. Cada worker toma filas sobre las que nadie más mantiene un lock, en una sola ida y vuelta, sin protocolo de coordinación y sin la carrera de actualización perdida que tendría un <code>SELECT</code> seguido de <code>UPDATE</code> hecho a la ligera.</p>
<h2>La razón de verdad</h2>
<p>El argumento técnico está bien pero no es decisivo: con los volúmenes que esperamos, una cola en Postgres va sobrada y la diferencia no aparecería en ninguna cifra de latencia visible para el usuario.</p>
<p>El argumento operativo sí es decisivo. Redis sería un segundo servicio con estado: una segunda cosa que respaldar, una segunda cosa que restaurar, una segunda cosa sobre la que razonar a las tres de la mañana y un segundo modo de fallo en el que la cola y el registro de eventos discrepan sobre lo que ocurrió. Una sola dependencia con estado significa una sola historia de backup y un solo simulacro de restauración, y ese simulacro está cronometrado y documentado, no dado por hecho.</p>
<p>Hay además un argumento de autoalojamiento. Trazium se distribuye como una imagen más Postgres más un bucket. Cada servicio que añadimos a esa lista es un servicio que un cliente de un sector regulado tiene que conseguir que le aprueben.</p>
<h2>Reparto justo sin broker</h2>
<p>Lo que normalmente te da una librería de colas es la equidad, y perderla en silencio sería la regresión de verdad. Dos tenants no pueden robarse capacidad el uno al otro.</p>
<p>Eso es un semáforo por tenant en el worker, acotado por <code>tenant_limits.concurrency</code>, que se alimenta de los entitlements. Un tenant en su límite deja de reclamar trabajo; no se cuela ni deja sin comer a sus vecinos. <code>tokio</code> nos da el semáforo como primitiva, así que esto son unas decenas de líneas y no un subsistema.</p>
<p>Las ejecuciones detenidas en <code>waiting_approval</code> liberan su cupo por completo. Un flujo esperando a una persona durante dos días no retiene nada.</p>
<h2>Los límites son eventos</h2>
<p>Cada ejecución lleva cotas duras —tiempo total, tamaño de payload por paso, número de pasos—, todas escalonadas por plan. Cuando se rebasa una, la ejecución termina con <code>run.failed { limit_exceeded }</code> en lugar de con un crash genérico, y ese evento dice qué límite era y cuál fue el valor. Un límite que falla de forma opaca es indistinguible de un bug, y la conversación de soporte cuesta más de lo que el límite ahorró.</p>
<h2>Cuándo daríamos marcha atrás</h2>
<p>Cuando la cola sea, de forma medible, el cuello de botella; no cuando parezca lenta, y no cuando alguien señale que Postgres no es un broker de mensajes.</p>
<p>La condición es concreta: que la latencia de reclamación bajo carga de producción pase a ser una fracción significativa de la latencia extremo a extremo de una ejecución, con la consulta ya ajustada y el índice ya correcto. Hasta que ese número exista, añadir Redis sería pagar un coste operativo por un beneficio de rendimiento que nadie ha demostrado.</p>
$html$,
    $html$<p>Hasta que ese número exista, añadir Redis sería pagar un coste operativo por un beneficio de rendimiento que nadie ha demostrado.</p>$html$,
    4,
    timestamptz '2026-07-21 09:00:00+00'
from blog_authors a where a.slug = 'miguel-giron'
on conflict (slug) do update
    set title = excluded.title,
        description = excluded.description,
        content_html = excluded.content_html,
        status = excluded.status,
        published_at = excluded.published_at;

-- ============================================================
-- Tag assignments
-- ============================================================

insert into blog_post_tags (post_id, tag_id)
select p.id, t.id
from (values
    ('run-state-is-a-fold', 'architecture'),
    ('run-state-is-a-fold', 'evidence'),
    ('el-estado-es-un-fold', 'architecture'),
    ('el-estado-es-un-fold', 'evidence'),
    ('two-yaml-files-one-hash', 'canonicalisation'),
    ('dos-ficheros-yaml-un-hash', 'canonicalisation'),
    ('the-queue-is-just-postgres', 'runtime'),
    ('la-cola-es-solo-postgres', 'runtime')
) as v(post_slug, tag_slug)
join blog_posts p on p.slug = v.post_slug
join blog_tags t on t.slug = v.tag_slug
on conflict do nothing;

commit;
