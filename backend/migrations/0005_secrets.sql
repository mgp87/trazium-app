-- 0005 · Secrets and BYOK credentials, under envelope encryption.
--
-- master key (env/file) → per-tenant data key → AES-256-GCM per value.
-- The API is write-only: reads return metadata, never the value — there is no
-- reveal endpoint to design. The value decrypts in memory immediately before
-- the node runs, and the log records the reference {{secrets.x}}, never it.

CREATE TYPE secret_kind AS ENUM ('secret', 'credential');

-- One wrapped data key per tenant. Rotating the master key rewraps these
-- rows; the per-value ciphertexts do not move.
CREATE TABLE tenant_keys (
  org_id           uuid PRIMARY KEY REFERENCES orgs(id) ON DELETE CASCADE,
  wrapped_data_key bytea NOT NULL,
  created_at       timestamptz NOT NULL DEFAULT now(),
  rotated_at       timestamptz
);

-- One name, a different value per environment — which is what lets one
-- definition hash run everywhere. Promotion into an environment missing the
-- name is blocked at promote time, not discovered at run time.
CREATE TABLE secrets (
  org_id       uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  name         text NOT NULL,
  env_slug     text NOT NULL,
  kind         secret_kind NOT NULL DEFAULT 'secret',
  -- Present only for credentials ('anthropic', 'openai', 'azure', …).
  provider     text,
  ciphertext   bytea NOT NULL,
  nonce        bytea NOT NULL,
  updated_by   text NOT NULL,
  updated_at   timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz,
  PRIMARY KEY (org_id, name, env_slug),
  FOREIGN KEY (org_id, env_slug) REFERENCES environments (org_id, slug)
);

-- Metadata-only shape for list endpoints; the ciphertext never crosses this
-- view. The API reads secrets through here except in the runtime's resolve
-- step.
CREATE VIEW secrets_metadata WITH (security_invoker = true) AS
SELECT org_id, name, env_slug, kind, provider, updated_by, updated_at, last_used_at
FROM secrets;

-- ---------------------------------------------------------------- RLS
ALTER TABLE tenant_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_keys FORCE  ROW LEVEL SECURITY;
ALTER TABLE secrets     ENABLE ROW LEVEL SECURITY;
ALTER TABLE secrets     FORCE  ROW LEVEL SECURITY;

CREATE POLICY tenant_rows ON tenant_keys
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());
CREATE POLICY tenant_rows ON secrets
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());
