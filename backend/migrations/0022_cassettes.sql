-- 0022 · Cassettes (F-100): a recorded run, replayed without touching the world.
--
-- A cassette is a workflow's outputs, captured once and served back on demand.
-- In cassette mode the engine never calls a model or an endpoint — it looks up
-- what the recording produced for this node with this input, and returns it.
-- That is what makes a workflow testable: the same graph, the same data, no
-- money spent and no external service that has to be up.
--
-- The match is by node and by request — the node's configuration together with
-- its input — so a changed prompt is a changed request, and the run against the
-- cassette says so instead of quietly serving the old answer. What to do when
-- they differ is the run's own choice: `fail` stops and names the drift,
-- `live` falls through to real execution.
--
-- The body — the trigger input and one entry per node — is content-addressed in
-- the payload store, like everything large. This table is the metadata: which
-- workflow it belongs to, which run it was cut from, and where its body lives.

CREATE TABLE cassettes (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id        uuid NOT NULL REFERENCES orgs (id) ON DELETE CASCADE,
  workflow_slug text NOT NULL,
  name          text NOT NULL,

  -- The run this was recorded from, and the definition that run executed. A
  -- cassette replayed against a different definition is exactly the drift-
  -- detecting case the feature exists for, so the def is recorded, not enforced.
  source_run    uuid NOT NULL,
  def_hash      text NOT NULL,

  -- The cassette's JSON body, addressed by its BLAKE3 hash in the payload store.
  body_hash     text NOT NULL,
  entries       integer NOT NULL,

  created_by    text NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),

  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug)
);

CREATE INDEX cassettes_by_workflow ON cassettes (org_id, workflow_slug, created_at DESC);

-- A run created in cassette mode carries which cassette to replay and what to
-- do on drift. Denormalised onto the run so the worker needs one row, not a
-- join, on the hot path — and NULL for the ordinary runs, which is almost all.
ALTER TABLE runs ADD COLUMN cassette_body_hash text;
ALTER TABLE runs ADD COLUMN cassette_policy     text
  CHECK (cassette_policy IS NULL OR cassette_policy IN ('fail', 'live'));

ALTER TABLE cassettes ENABLE ROW LEVEL SECURITY;
ALTER TABLE cassettes FORCE  ROW LEVEL SECURITY;
CREATE POLICY tenant_rows ON cassettes
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());

GRANT SELECT, INSERT, DELETE ON cassettes TO trazium_app;

-- A cassette run is an origin of its own, so a replayed run is told from a live
-- one in the log without reading its columns.
ALTER TYPE trigger_kind ADD VALUE IF NOT EXISTS 'cassette';
