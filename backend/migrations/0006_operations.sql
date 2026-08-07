-- 0006 · Operations: schedules, alert rules, alert events.
--
-- Alert rules are heading for everything-as-code (F-112: rules as versioned
-- definitions, pushed and promoted; rule changes as events with actor and
-- version). This table is the evaluated form the alerter reads; when F-112
-- lands, def_hash ties each row to the definition that produced it.

CREATE TYPE alert_metric AS ENUM (
  'failure_rate', 'divergences', 'run_duration_p95', 'spend', 'queue_depth', 'approvals_waiting'
);
CREATE TYPE alert_channel  AS ENUM ('email', 'slack', 'webhook');
CREATE TYPE alert_severity AS ENUM ('critical', 'warning', 'info');

CREATE TABLE schedules (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id        uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  workflow_slug text NOT NULL,
  env_slug      text NOT NULL,
  -- Standard five-field cron. The schedule is also versioned inside the
  -- definition, as it should be; this row is what the scheduler polls.
  cron          text NOT NULL,
  timezone      text NOT NULL DEFAULT 'UTC',
  enabled       boolean NOT NULL DEFAULT true,
  last_run_at   timestamptz,
  next_run_at   timestamptz NOT NULL,
  created_by    text NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (org_id, workflow_slug, env_slug),
  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug) ON DELETE CASCADE,
  FOREIGN KEY (org_id, env_slug)      REFERENCES environments (org_id, slug)
);
CREATE INDEX schedules_due_idx ON schedules (next_run_at) WHERE enabled;

CREATE TABLE alert_rules (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id         uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  name           text NOT NULL,
  metric         alert_metric NOT NULL,
  threshold      numeric(14, 4) NOT NULL,
  window_minutes integer NOT NULL,
  -- Empty array means every workflow / every environment. An org-wide rule
  -- belongs to every project scope: narrowing it out would hide the
  -- divergence alert exactly when a project needs it.
  workflows      text[] NOT NULL DEFAULT '{}',
  environments   text[] NOT NULL DEFAULT '{}',
  channel        alert_channel NOT NULL,
  target         text NOT NULL,
  enabled        boolean NOT NULL DEFAULT true,
  -- Set when F-112 makes rules definitions; NULL for rows created via CRUD.
  def_hash       text,
  created_by     text NOT NULL,
  created_at     timestamptz NOT NULL DEFAULT now(),
  last_fired_at  timestamptz,
  fired_count    integer NOT NULL DEFAULT 0
);
CREATE INDEX alert_rules_org_idx ON alert_rules (org_id) WHERE enabled;

CREATE TABLE alert_events (
  id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id          uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  rule_id         uuid NOT NULL REFERENCES alert_rules(id) ON DELETE CASCADE,
  severity        alert_severity NOT NULL,
  message         text NOT NULL,
  observed        numeric(14, 4) NOT NULL,
  threshold       numeric(14, 4) NOT NULL,
  run_id          uuid REFERENCES runs(id) ON DELETE SET NULL,
  fired_at        timestamptz NOT NULL DEFAULT now(),
  acknowledged_by text
);
CREATE INDEX alert_events_org_time_idx ON alert_events (org_id, fired_at DESC);

-- ---------------------------------------------------------------- RLS
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY['schedules', 'alert_rules', 'alert_events'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format(
      'CREATE POLICY tenant_rows ON %I USING (org_id = app_current_tenant()) WITH CHECK (org_id = app_current_tenant())',
      t
    );
  END LOOP;
END
$$;
