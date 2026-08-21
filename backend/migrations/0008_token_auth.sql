-- 0008 · What authentication needs that tenancy could not provide.
--
-- Three things, all forced by the same fact: a request presents a token
-- BEFORE anyone knows which tenant it belongs to, and `api_tokens` is behind
-- RLS keyed on that tenant. So the lookup cannot go through the app role's
-- normal view of the table.
--
--   1. `ingest` joins the scope enum. Reserved: no endpoint accepts it until
--      F-116, but a token minted today for an external runtime should not
--      need a migration later.
--   2. `revoked_at`, so revocation is instant and part of the record. A
--      deleted row would answer "who revoked this, and when?" with silence.
--   3. `app_token_by_prefix`, a SECURITY DEFINER function — the single,
--      deliberate hole in RLS, narrow by construction: it takes a prefix,
--      returns only the candidate rows for that prefix, and never the tenant's
--      other data. The secret still has to survive an argon2 verify in the
--      api; the prefix alone authenticates nothing.

ALTER TYPE token_scope ADD VALUE IF NOT EXISTS 'ingest';

ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS revoked_at timestamptz;
ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS revoked_by text;

-- Only live tokens are ever candidates: expiry and revocation are filtered
-- here rather than in the api, so a caller that forgets the check still
-- cannot authenticate a dead token.
CREATE OR REPLACE FUNCTION app_token_by_prefix(p_prefix text)
RETURNS TABLE (id uuid, org_id uuid, token_hash text, scopes token_scope[])
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT t.id, t.org_id, t.token_hash, t.scopes
  FROM api_tokens t
  WHERE t.prefix = p_prefix
    AND t.revoked_at IS NULL
    AND (t.expires_at IS NULL OR t.expires_at > now())
$$;

REVOKE ALL ON FUNCTION app_token_by_prefix(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_token_by_prefix(text) TO trazium_app;

-- "Last used" is written on the same authentication path, which still has no
-- tenant set, so it needs the same treatment. Touching a token id that does
-- not exist is a no-op rather than an error: this is telemetry, and telemetry
-- must never be able to fail a request.
CREATE OR REPLACE FUNCTION app_touch_token(p_id uuid)
RETURNS void
LANGUAGE sql
VOLATILE
SECURITY DEFINER
SET search_path = public
AS $$
  UPDATE api_tokens SET last_used_at = now() WHERE id = p_id
$$;

REVOKE ALL ON FUNCTION app_touch_token(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_touch_token(uuid) TO trazium_app;
