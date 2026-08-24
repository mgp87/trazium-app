-- 0011 · Two ways in, and they do not meet.
--
-- A person authenticates with WorkOS and acts with the role their organisation
-- gave them. A machine authenticates with an API key and acts with the scopes
-- that key was minted with. They are separate planes on purpose:
--
--   * an API key can never mint or revoke an API key. Key management is a
--     person's action, taken by a person with a role that allows it. A leaked
--     CI token that could mint an admin key is not a leaked CI token, it is a
--     compromised organisation.
--   * a session can never be replayed as a key, and a key never carries a
--     user identity. The actor recorded in the log is either a named person or
--     a named key, never a guess about which.
--
-- Both planes still land on the same `app.tenant_id`, so RLS is unchanged and
-- neither plane can reach another tenant's rows.
--
-- Resolution runs before the tenant is known — same problem as
-- `app_token_by_prefix` (0008), same answer: a SECURITY DEFINER function,
-- narrow by construction.

-- The WorkOS organisation this org mirrors. Nullable: an org can exist before
-- anyone has signed into it (a seed script, a test, the issue-token path).
ALTER TABLE orgs ADD COLUMN IF NOT EXISTS external_id text;
CREATE UNIQUE INDEX IF NOT EXISTS orgs_external_idx ON orgs (external_id)
  WHERE external_id IS NOT NULL;

-- Resolve a verified WorkOS session into a tenant and a role, provisioning the
-- organisation, the user and the membership on first sight.
--
-- Everything it is handed has already been checked against WorkOS's signing
-- keys by the api. This function trusts its arguments and must therefore never
-- be reachable by anything that does not verify first — hence the grant at the
-- bottom, and hence its narrow return.
CREATE OR REPLACE FUNCTION app_principal_from_workos(
  p_user_external  text,
  p_org_external   text,
  p_email          text,
  p_name           text,
  p_role           text
)
-- The OUT columns are prefixed because plpgsql resolves an unqualified name
-- against them before it reaches a table's column of the same name, and
-- `org_id` appears in nearly every statement below.
RETURNS TABLE (out_user_id uuid, out_org_id uuid, out_role org_role)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public
AS $$
DECLARE
  v_org  uuid;
  v_user uuid;
  v_role org_role;
  v_first boolean;
BEGIN
  IF p_user_external IS NULL OR p_org_external IS NULL THEN
    RETURN;
  END IF;

  SELECT o.id INTO v_org FROM orgs o WHERE o.external_id = p_org_external;
  IF v_org IS NULL THEN
    /* The name is the WorkOS organisation id until someone renames it: a
       placeholder that is obviously a placeholder beats inventing a name from
       an email domain. The environments trigger (0009) fires here. */
    INSERT INTO orgs (name, slug, external_id)
    VALUES (p_org_external, 'org-' || substr(md5(p_org_external), 1, 10), p_org_external)
    RETURNING id INTO v_org;
  END IF;

  SELECT u.id INTO v_user FROM users u WHERE u.external_id = p_user_external;
  IF v_user IS NULL THEN
    INSERT INTO users (external_id, email, name)
    VALUES (p_user_external, p_email, COALESCE(NULLIF(p_name, ''), p_email))
    ON CONFLICT (email) DO UPDATE SET external_id = EXCLUDED.external_id
    RETURNING id INTO v_user;
  ELSE
    -- Keep the mirror current: a person who changes their name in WorkOS is
    -- the same person, and the log should say what they are called now.
    UPDATE users
       SET email = COALESCE(p_email, email),
           name  = COALESCE(NULLIF(p_name, ''), name)
     WHERE id = v_user;
  END IF;

  SELECT NOT EXISTS (SELECT 1 FROM org_members m WHERE m.org_id = v_org) INTO v_first;

  /* WorkOS names the role; anything it sends that this schema does not know
     becomes the least privileged one that can still do the job. The first
     member of a new organisation is its owner — otherwise nobody could ever
     grant anybody anything. */
  v_role := CASE
    WHEN v_first THEN 'owner'::org_role
    WHEN p_role IN ('owner', 'admin', 'developer', 'auditor') THEN p_role::org_role
    ELSE 'developer'::org_role
  END;

  /* On conflict the stored role wins: once a membership exists, this schema is
     authoritative about what it may do, and a claim in a token cannot promote
     anybody. F-130 owns changing a role, and it will be an event. */
  INSERT INTO org_members (org_id, user_id, role, status, last_active_at)
  VALUES (v_org, v_user, v_role, 'active', now())
  ON CONFLICT (org_id, user_id) DO UPDATE
    SET last_active_at = now(),
        status = 'active'
  RETURNING org_members.role INTO v_role;

  RETURN QUERY SELECT v_user, v_org, v_role;
END
$$;

REVOKE ALL ON FUNCTION app_principal_from_workos(text, text, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_principal_from_workos(text, text, text, text, text) TO trazium_app;

-- API keys are minted by people, so the record says which person. `created_by`
-- already holds free text; these make "who" answerable without parsing it.
ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS created_by_user uuid REFERENCES users(id);
ALTER TABLE api_tokens ADD COLUMN IF NOT EXISTS revoked_by_user uuid REFERENCES users(id);
