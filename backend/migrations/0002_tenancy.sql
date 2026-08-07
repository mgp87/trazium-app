-- 0002 · Tenancy and auth: orgs, users, memberships, API tokens, limits.
--
-- Identity lives in WorkOS AuthKit; `users` mirrors what the session asserts
-- so the log can name an actor and RBAC can hold a role. Every data table
-- carries org_id with RLS — isolation below the application, so an
-- application bug is not a data breach.

CREATE TYPE org_role AS ENUM ('owner', 'admin', 'developer', 'auditor');
CREATE TYPE member_status AS ENUM ('active', 'invited');
CREATE TYPE token_scope AS ENUM ('read', 'write', 'deploy', 'admin');

CREATE TABLE orgs (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name       text NOT NULL,
  slug       text NOT NULL UNIQUE,
  plan       text NOT NULL DEFAULT 'Early access',
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  -- WorkOS user id, so a session maps to a row without guessing by email.
  external_id text UNIQUE,
  email       text NOT NULL UNIQUE,
  name        text NOT NULL,
  timezone    text NOT NULL DEFAULT 'UTC',
  avatar_url  text,
  created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE org_members (
  org_id         uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  user_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role           org_role NOT NULL,
  status         member_status NOT NULL DEFAULT 'invited',
  last_active_at timestamptz,
  created_at     timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, user_id)
);

CREATE TABLE api_tokens (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id       uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  name         text NOT NULL,
  -- The first characters shown in the UI ("trz_live_9f3a"). The token itself
  -- is never stored: argon2 hash only, verified at auth time.
  prefix       text NOT NULL,
  token_hash   text NOT NULL,
  scopes       token_scope[] NOT NULL,
  created_by   text NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz,
  expires_at   timestamptz
);
CREATE INDEX api_tokens_org_idx ON api_tokens (org_id);
-- Auth looks tokens up by prefix before verifying the hash.
CREATE INDEX api_tokens_prefix_idx ON api_tokens (prefix);

-- Per-tenant caps, fed by entitlements from billing. One row per org; the
-- defaults are the early-access tier.
CREATE TABLE tenant_limits (
  org_id              uuid PRIMARY KEY REFERENCES orgs(id) ON DELETE CASCADE,
  concurrency         integer NOT NULL DEFAULT 5,
  runs_per_month      integer NOT NULL DEFAULT 10000,
  retention_days      integer NOT NULL DEFAULT 90,
  max_run_minutes     integer NOT NULL DEFAULT 30,
  max_step_payload_mb integer NOT NULL DEFAULT 10,
  max_steps           integer NOT NULL DEFAULT 500,
  updated_at          timestamptz NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------- RLS
ALTER TABLE orgs          ENABLE ROW LEVEL SECURITY;
ALTER TABLE orgs          FORCE  ROW LEVEL SECURITY;
ALTER TABLE users         ENABLE ROW LEVEL SECURITY;
ALTER TABLE users         FORCE  ROW LEVEL SECURITY;
ALTER TABLE org_members   ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_members   FORCE  ROW LEVEL SECURITY;
ALTER TABLE api_tokens    ENABLE ROW LEVEL SECURITY;
ALTER TABLE api_tokens    FORCE  ROW LEVEL SECURITY;
ALTER TABLE tenant_limits ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_limits FORCE  ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON orgs
  USING (id = app_current_tenant());

-- A user row is visible when they belong to the current tenant. Insertion of
-- new users happens during signup/invite, before membership exists, so writes
-- are open to the app role (the row carries nothing tenant-scoped).
CREATE POLICY users_of_tenant ON users
  USING (EXISTS (
    SELECT 1 FROM org_members m
    WHERE m.user_id = users.id AND m.org_id = app_current_tenant()
  ));
CREATE POLICY users_insert ON users FOR INSERT WITH CHECK (true);

CREATE POLICY tenant_rows ON org_members
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());
CREATE POLICY tenant_rows ON api_tokens
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());
CREATE POLICY tenant_rows ON tenant_limits
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());
