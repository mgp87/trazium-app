# Checklist de seguridad de lanzamiento

**Sistema:** Trazium — plano de gobernanza para workflows de IA
**Alcance:** API `/v1` (Rust/axum), aplicación (TanStack Start), motor de ejecución, almacén de payloads, base de datos multitenant
**Fecha de esta revisión:** 30 de agosto de 2026
**Estado:** primera pasada — F-072. Las pasadas con herramienta (SAST/DAST) son #88 y #89; ésta es la revisión de diseño que las precede.

Cada línea dice lo que hay, no lo que se pretende. Una casilla marcada tiene detrás un mecanismo y, casi siempre, una prueba que falla si desaparece. Lo que no está hecho está escrito como no hecho.

---

## A01 · Control de acceso roto

| | |
|---|---|
| ✅ | Cada tabla con datos de cliente tiene RLS **forzada** (`FORCE ROW LEVEL SECURITY`), no sólo activada — el dueño de la tabla tampoco la esquiva. |
| ✅ | El tenant llega por `SET LOCAL app.tenant_id` dentro de la transacción, nunca por un `WHERE` que alguien pueda olvidar. |
| ✅ | Las particiones de `events` tienen su propia política. Se descubrió leyendo `events_2026_08` directamente: 22 filas sin tenant donde la tabla padre daba 0 (migración 0014). La prueba enumera lo legible desde `pg_class` en vez de una lista escrita a mano. |
| ✅ | Todo lo que ocurre antes de conocer un tenant pasa por una función `SECURITY DEFINER` estrecha, que devuelve una cosa y nada más. Son cinco y están enumeradas. |
| ✅ | Ninguna ruta responde sin credencial salvo cuatro, cada una con su motivo. La prueba recorre el router leyendo su propio código fuente, así que una ruta añadida mañana se comprueba mañana (`crates/api/tests/closed.rs`). |
| ✅ | La organización siempre tiene un owner y sólo un owner concede ownership; una clave de API tiene `admin` sin ser nadie, y por eso no puede. Reglas puras, con test exhaustivo. |
| ✅ | Un recurso de otro tenant y uno que no existe dan la misma respuesta. |

## A02 · Fallos criptográficos

| | |
|---|---|
| ✅ | Cifrado de sobre: clave maestra → clave de datos por tenant → AES-256-GCM por valor. La clave maestra no está en la base de datos. |
| ✅ | Las claves de API se guardan como hash argon2. El secreto existe en una única respuesta y en ningún sitio más. |
| ✅ | Comparaciones en tiempo constante donde se compara un secreto: token de enlace de aprobación (`notify.rs`) y firma de webhook (`hmac::verify_slice`). |
| ✅ | La cadena usa BLAKE3 sobre JSON canónico, con vectores dorados compartidos entre Rust y TypeScript. |
| ✅ | Los valores de secretos se enmascaran **antes** de que el payload se hashee, no al leerlo. Un log es append-only: una fuga dentro no se retira. |
| ⬜ | Rotación de la clave maestra. El envoltorio la admite; el procedimiento no está escrito. **F-071.** |

## A03 · Inyección

| | |
|---|---|
| ✅ | Todo parámetro va enlazado. Los `format!` que tocan SQL insertan literales de este repositorio (nombres de columna, granularidad), nunca entrada de usuario. |
| ✅ | El log acepta filtros como `($n IS NULL OR columna = $n)`: un plan, una sentencia preparada, ninguna concatenación. |
| ✅ | El hash de un payload se valida como 64 hex antes de tocar el almacén — es una clave de objeto, no una ruta. |
| ⬜ | Inyección de prompt. No es un fallo que se arregle: es una clase de ataque contra los workflows del cliente, y el producto responde midiéndola. **R-001 / R-002.** |

## A04 · Diseño inseguro

| | |
|---|---|
| ✅ | El log es la verdad y las proyecciones lo siguen. El rol de aplicación no tiene `UPDATE` ni `DELETE` sobre `events`: un evento no se puede cambiar desde la aplicación aunque alguien lo intente. |
| ✅ | Un replay es un run nuevo. Un fallo no se reescribe en éxito ni siquiera queriendo. |
| ✅ | Las herramientas de un agente son los nodos que dibuja la definición. No hay registro aparte que ampliar en caliente. |
| ✅ | Límites por run: pasos, minutos, tamaño de payload, iteraciones y tokens de agente. |
| ✅ | Un run parado en una aprobación no ocupa slot de concurrencia. |

## A05 · Configuración incorrecta

| | |
|---|---|
| ✅ | Cabeceras en toda respuesta, incluidas las negativas: `nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store`, HSTS. Con prueba. |
| ✅ | Límite de cuerpo declarado (2 MiB) en vez de heredado de un valor por defecto. |
| ✅ | `WORKOS_JWKS_URL` sin `WORKOS_CLIENT_ID` **impide arrancar**. Era la mitad peligrosa de una configuración: claves sin emisor fijado acepta cualquier token que esas claves hayan firmado. |
| ✅ | El almacén de payloads por defecto es un directorio, que es el que no se puede apuntar al bucket de otro por descuido. |
| ⬜ | CSP en la aplicación. Pendiente de revisar con el bundle real. **#88.** |

## A06 · Componentes vulnerables

| | |
|---|---|
| ✅ | `cargo audit` y `cargo deny` en CI, en su propio job que falla el build. `bun audit` para el frontal. |
| ✅ | Licencias restringidas a permisivas — esto se distribuye como binario, incluido self-hosted. |
| ✅ | Dos avisos altos cerrados en esta pasada: `quick-xml` (agotamiento de memoria y coste cuadrático) subiendo `rusty-s3` 0.7 → 0.10, que ya no lo usa. |
| ✅ | Un aviso aceptado por escrito con su motivo y su condición de revisión: `RUSTSEC-2023-0071` en `rsa`, que sólo existe como dependencia de test. Está en `.cargo/audit.toml`, no silenciado. |

## A07 · Identificación y autenticación

| | |
|---|---|
| ✅ | Dos planos que no se mezclan: el prefijo del token decide, y no hay reintento con el otro. La identidad de una petición no depende de qué intento acertó. |
| ✅ | Emisor de los JWT fijado siempre que el plano de sesión está activo. |
| ✅ | Presupuesto por dirección **antes** de autenticar. Verificar una clave cuesta un argon2 a propósito, y ese coste se pagaba antes de saber si el token era real: cualquiera podía gastar CPU de este proceso sin credencial ninguna. Con prueba. |
| ✅ | Presupuesto por credencial una vez identificada. |
| ⬜ | Turnstile en el registro. Implementado detrás de variable de entorno; sin clave configurada no se exige. **Falta la clave de Cloudflare.** |

## A08 · Integridad de software y datos

| | |
|---|---|
| ✅ | Las definiciones son direccionables por contenido: el mismo YAML es la misma versión, venga de donde venga. |
| ✅ | `trazium verify` recorre la cadena y sale 1 nombrando el `seq` exacto donde deja de cuadrar. |
| ✅ | Un run fija la versión que ejecutó, no el puntero que siguió. |
| ⬜ | Firma del artefacto de release y SBOM. **F-140 / #89.** |

## A09 · Registro y monitorización

| | |
|---|---|
| ✅ | Cada acto gobernado deja evento con actor: promociones, cambios de rol, bajas, renombrados, cancelaciones, decisiones de aprobación. |
| ✅ | Los eventos encadenan hash, así que borrar uno se nota. |
| ⬜ | Tracing y Sentry con tenant y run. **F-070.** |
| ⬜ | Alertas sobre el propio stream. **F-112.** |

## A10 · SSRF

| | |
|---|---|
| ✅ | Un `base_url` que apunte a loopback, rango privado, link-local, `100.64/10`, o a un nombre sin dominio se rechaza nombrando el motivo. Un despliegue que de verdad lo necesite lo dice con `TRAZIUM_ALLOW_INTERNAL_BASE_URLS`. |
| ⬜ | **Residual conocido:** un nombre público que resuelve a una dirección privada pasa este filtro, y el rebinding DNS también. El cierre correcto es un conector que compruebe la dirección que de verdad marcó. Anotado en el código y en **#88**. |
| ⬜ | El nodo `connection.http` (F-024) tendrá la misma superficie y tiene que usar el mismo guardián desde el primer día. |

---

## Lo que esta pasada cambió

1. Presupuesto por dirección delante de todo, para que verificar una clave inexistente deje de ser un servicio gratuito de consumo de CPU.
2. Cabeceras y límite de cuerpo declarados, con prueba de que llegan también a las respuestas negativas.
3. Arranque que falla ante una configuración de WorkOS a medias, en vez de seguir con la validación debilitada en silencio.
4. Guardián de SSRF en las llamadas a modelo, con su residual escrito y no disimulado.
5. `cargo audit` / `cargo deny` / `bun audit` en CI, dos avisos altos cerrados y uno aceptado por escrito.

## Lo que falta antes del 4 de noviembre

- Clave de Turnstile (bloqueado por credencial, no por código).
- CSP de la aplicación con el bundle real — **#88**.
- Conector consciente de la dirección para cerrar el residual de SSRF — **#88**.
- Las dos pasadas con herramienta: **#88** intermedia, **#89** final y firmada.
- La suite E2E que ejerce cada feature en caliente — **#90**.

---

*Revisado por: M. Girón · Próxima revisión: pasada intermedia (#88)*
