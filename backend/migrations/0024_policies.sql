-- 0024 · Executable policies (F-110): the rules a workflow runs under.
--
-- A policy is a definition of its own kind — the `def_kind` enum has had a
-- `policy` value since 0003, and the `definitions` table stores any kind by its
-- content hash. What is new is the binding: a workflow points at a policy
-- through a ref of its own, separate from the ref that points at its version,
-- so the policy can change without the workflow being touched. That separation
-- is the whole feature: the person who tightens a budget is not editing the
-- workflow, and a run records which policy hash it ran under either way.
--
-- Like `refs`, this is the pointer and the `policy.updated` event is the record
-- of who moved it.
CREATE TABLE policy_refs (
  org_id        uuid NOT NULL,
  workflow_slug text NOT NULL,
  env_slug      text NOT NULL,
  policy_hash   text NOT NULL,
  previous_hash text,
  updated_by    text NOT NULL,
  updated_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, workflow_slug, env_slug),
  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug) ON DELETE CASCADE,
  FOREIGN KEY (org_id, env_slug)      REFERENCES environments (org_id, slug),
  FOREIGN KEY (org_id, policy_hash)   REFERENCES definitions (org_id, def_hash)
);

-- A run records the policy it ran under, pinned at creation like its def_hash —
-- a policy promoted a minute later does not change what this run was governed
-- by. NULL when no policy was bound.
ALTER TABLE runs ADD COLUMN policy_hash text;

ALTER TABLE policy_refs ENABLE ROW LEVEL SECURITY;
ALTER TABLE policy_refs FORCE  ROW LEVEL SECURITY;
CREATE POLICY tenant_rows ON policy_refs
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());

GRANT SELECT, INSERT, UPDATE ON policy_refs TO trazium_app;
