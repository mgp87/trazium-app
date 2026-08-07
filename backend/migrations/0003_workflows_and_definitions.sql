-- 0003 · Environments, workflows, content-addressed definitions, refs,
--        drafts, projects.
--
-- A definition IS its hash: immutable, idempotent by (org_id, def_hash).
-- "Production" is a pointer (`refs`); moving it is itself an event. The
-- workflow row is the named container the UI lists — name, description,
-- trigger — never a second copy of the definition.

CREATE TYPE env_kind     AS ENUM ('draft', 'standard', 'protected');
CREATE TYPE def_kind     AS ENUM ('workflow', 'policy', 'harness', 'eval', 'alert_rule');
CREATE TYPE trigger_kind AS ENUM ('webhook', 'cron', 'manual');

-- The customer's ordered pipeline. Only `draft` and `prod` are mandatory;
-- count, names and order are theirs.
CREATE TABLE environments (
  org_id      uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  slug        text NOT NULL,
  name        text NOT NULL,
  rank        integer NOT NULL,
  kind        env_kind NOT NULL DEFAULT 'standard',
  mandatory   boolean NOT NULL DEFAULT false,
  description text NOT NULL DEFAULT '',
  PRIMARY KEY (org_id, slug),
  UNIQUE (org_id, rank)
);

CREATE TABLE projects (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  -- URL identity (/projects/hiring). Stable after creation; the name renames,
  -- the slug does not — a drifting slug breaks every link an auditor filed.
  slug        text NOT NULL,
  name        text NOT NULL,
  description text NOT NULL DEFAULT '',
  tag         text NOT NULL DEFAULT '',
  owner_id    uuid REFERENCES users(id) ON DELETE SET NULL,
  created_by  text NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_by  text NOT NULL,
  updated_at  timestamptz NOT NULL DEFAULT now(),
  UNIQUE (org_id, slug)
);

CREATE TABLE project_members (
  project_id uuid NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  org_id     uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role       org_role NOT NULL,
  -- How the organisation describes the person ("Tech lead"). Decides nothing;
  -- a permission model has no place encoding it, a reader still needs it.
  title      text,
  PRIMARY KEY (project_id, user_id)
);

CREATE TABLE workflows (
  org_id      uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  slug        text NOT NULL,
  name        text NOT NULL,
  description text NOT NULL DEFAULT '',
  trigger     trigger_kind NOT NULL DEFAULT 'manual',
  -- A workflow files under at most one project.
  project_id  uuid REFERENCES projects(id) ON DELETE SET NULL,
  -- Human counter of draft saves — "revision 12" said out loud. Not a hash.
  revision    integer NOT NULL DEFAULT 0,
  created_by  text NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_by  text NOT NULL,
  updated_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, slug)
);
CREATE INDEX workflows_project_idx ON workflows (project_id);

-- Immutable versions. Insert is idempotent by hash (ON CONFLICT DO NOTHING):
-- pushing the same canonical content twice is one definition. `analysis`
-- stores the static analyser's findings at push time, so what the analyser
-- said about the code that ran is answerable without re-running anything.
CREATE TABLE definitions (
  org_id     uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  -- blake3 over the canonical form, hex. The artifact's own identity.
  def_hash   text NOT NULL,
  kind       def_kind NOT NULL DEFAULT 'workflow',
  content    jsonb NOT NULL,
  analysis   jsonb,
  created_by text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, def_hash)
);

-- What each environment points at, per workflow. Every change also emits
-- `ref.updated {from, to, actor}` into the chain — this row is the pointer,
-- the event is the record of who moved it.
CREATE TABLE refs (
  org_id        uuid NOT NULL,
  workflow_slug text NOT NULL,
  env_slug      text NOT NULL,
  def_hash      text NOT NULL,
  previous_hash text,
  updated_by    text NOT NULL,
  updated_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, workflow_slug, env_slug),
  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug) ON DELETE CASCADE,
  FOREIGN KEY (org_id, env_slug)      REFERENCES environments (org_id, slug),
  FOREIGN KEY (org_id, def_hash)      REFERENCES definitions (org_id, def_hash)
);

-- The editor's working copy. Mutable by design — it is the one thing here
-- that is not part of the record; a save bumps workflows.revision.
CREATE TABLE definition_drafts (
  org_id        uuid NOT NULL,
  workflow_slug text NOT NULL,
  content       jsonb NOT NULL,
  updated_by    text NOT NULL,
  updated_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, workflow_slug),
  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug) ON DELETE CASCADE
);

-- ---------------------------------------------------------------- RLS
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY[
    'environments','projects','project_members','workflows',
    'definitions','refs','definition_drafts'
  ] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format(
      'CREATE POLICY tenant_rows ON %I USING (org_id = app_current_tenant()) WITH CHECK (org_id = app_current_tenant())',
      t
    );
  END LOOP;
END
$$;
