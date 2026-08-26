-- 0015 · How a run starts when nobody is holding a token.
--
-- Three origins, and the log tells them apart because `runs.trigger` and the
-- `run.started` event both say which. "Who started this?" is the first question
-- asked of any execution, and "a person, a schedule, or something outside"
-- are three different answers.
--
-- Webhooks. One opaque token per workflow *and environment*: staging must not
-- be able to trigger production, and a URL that leaked from one is not a URL
-- into the other. The token IS the credential — that is how every webhook
-- sender in the world works — so it is generated with the same entropy an API
-- key is, and rotating it is deleting the row and making another. The optional
-- `secret` adds HMAC on top, for senders that can sign and customers who want
-- the URL alone not to be enough.
--
-- Schedules already have a table (0006), built for exactly this and left
-- waiting for an engine. Nothing here re-declares it. The cron expression lives
-- in the definition, versioned with the workflow it belongs to; that row is
-- where the *next* firing is tracked, so a tick can claim due work with the
-- same `FOR UPDATE SKIP LOCKED` the run queue uses and two processes cannot
-- fire the same schedule twice.

CREATE TABLE IF NOT EXISTS webhooks (
  org_id        uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  workflow_slug text NOT NULL,
  env_slug      text NOT NULL,
  -- The unguessable part of the URL. Unique globally: it is looked up before
  -- any tenant is known, exactly like an API key's prefix.
  token         text NOT NULL UNIQUE,
  -- Optional shared secret for HMAC-SHA256 over the request body.
  secret        text,
  created_by    text NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  last_called_at timestamptz,
  PRIMARY KEY (org_id, workflow_slug, env_slug),
  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug) ON DELETE CASCADE,
  FOREIGN KEY (org_id, env_slug)      REFERENCES environments (org_id, slug) ON DELETE CASCADE
);

-- ---------------------------------------------------------------- RLS
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY['webhooks'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format(
      'CREATE POLICY tenant_rows ON %I USING (org_id = app_current_tenant()) WITH CHECK (org_id = app_current_tenant())',
      t
    );
  END LOOP;
END
$$;

GRANT SELECT, INSERT, UPDATE, DELETE ON webhooks TO trazium_app;

-- A webhook is resolved before any tenant is known — the caller is the outside
-- world, holding a URL and nothing else. Same shape as the token lookup in
-- 0008, and just as narrow: one token in, one destination out, and the caller
-- still has to satisfy the HMAC if the customer configured one.
CREATE OR REPLACE FUNCTION app_webhook_by_token(p_token text)
RETURNS TABLE (out_org_id uuid, out_workflow text, out_env text, out_secret text)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT w.org_id, w.workflow_slug, w.env_slug, w.secret
    FROM webhooks w
   WHERE w.token = p_token
$$;

REVOKE ALL ON FUNCTION app_webhook_by_token(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_webhook_by_token(text) TO trazium_app;

-- Claiming a due schedule, across tenants, before anyone is signed in. The
-- same `FOR UPDATE SKIP LOCKED` as the run queue, and the same reason it is a
-- function: a ticker has no request to take a tenant from.
--
-- `next_run_at` moves before the row is returned, so a schedule fires once even
-- when several processes tick at the same instant.
CREATE OR REPLACE FUNCTION app_claim_due_schedule(p_next timestamptz)
RETURNS TABLE (out_org_id uuid, out_workflow text, out_env text, out_cron text)
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = public
AS $$
DECLARE
  v_org uuid;
  v_wf  text;
  v_env text;
  v_cron text;
BEGIN
  SELECT s.org_id, s.workflow_slug, s.env_slug, s.cron
    INTO v_org, v_wf, v_env, v_cron
    FROM schedules s
   WHERE s.enabled AND s.next_run_at <= now()
   ORDER BY s.next_run_at
   FOR UPDATE SKIP LOCKED
   LIMIT 1;

  IF v_org IS NULL THEN
    RETURN;
  END IF;

  UPDATE schedules
     SET last_run_at = now(), next_run_at = p_next
   WHERE org_id = v_org AND workflow_slug = v_wf AND env_slug = v_env;

  RETURN QUERY SELECT v_org, v_wf, v_env, v_cron;
END
$$;

REVOKE ALL ON FUNCTION app_claim_due_schedule(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_claim_due_schedule(timestamptz) TO trazium_app;

-- Every environment pointer, with the definition it points at: what the
-- reconciler reads to learn which workflows have a cron trigger today. Across
-- tenants, before anyone is signed in, like the rest of this file.
CREATE OR REPLACE FUNCTION app_scheduled_refs()
RETURNS TABLE (out_org_id uuid, out_workflow text, out_env text, out_content jsonb)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT r.org_id, r.workflow_slug, r.env_slug, d.content
    FROM refs r
    JOIN definitions d ON d.org_id = r.org_id AND d.def_hash = r.def_hash
$$;

REVOKE ALL ON FUNCTION app_scheduled_refs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_scheduled_refs() TO trazium_app;
