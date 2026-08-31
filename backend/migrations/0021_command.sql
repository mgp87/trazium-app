-- 0021 · Human-in-command (F-153): the authority is human, and demonstrable.
--
-- Two things live here, and they answer different questions.
--
-- A **kill-switch** answers "stop everything, now". It is scoped, because the
-- blast radius of an incident usually is: one workflow misbehaving is not a
-- reason to stop payroll. Engaging one is a row, disarming it is the same row
-- closed, and neither deletes anything — the history of who stopped what and
-- when is the point, not a side effect.
--
-- A **boundary** answers "there are things nothing decides alone". It is
-- org-wide by construction, and a workflow cannot lower it: the whole reason to
-- write one down is that the people who write workflows are not the people who
-- get to decide this.
--
-- Both are projections of events, like everything else. They are tables because
-- they are read on every run creation and every claim, and folding a log to
-- answer "may this start?" would put a scan on the hot path of the thing the
-- switch exists to stop.

CREATE TABLE kill_switches (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id       uuid NOT NULL REFERENCES orgs (id) ON DELETE CASCADE,

  -- 'org' stops everything. 'env' and 'workflow' name what they stop.
  scope        text NOT NULL CHECK (scope IN ('org', 'env', 'workflow')),
  -- NULL for org scope, and the slug otherwise.
  target       text,
  CHECK ((scope = 'org') = (target IS NULL)),

  engaged_at   timestamptz NOT NULL DEFAULT now(),
  engaged_by   text NOT NULL,
  reason       text NOT NULL CHECK (length(btrim(reason)) > 0),

  -- Disarming is two steps. The first proposes and stores what the second has
  -- to echo back; a switch released by one distracted click is a switch nobody
  -- trusts enough to engage in the first place.
  disarm_token text,
  disarm_asked_at timestamptz,
  disarm_asked_by text,

  disarmed_at  timestamptz,
  disarmed_by  text,
  disarm_reason text
);

-- One live switch per target. Engaging an engaged switch is not a second
-- incident, and two rows would mean disarming one leaves the other.
CREATE UNIQUE INDEX kill_switches_live
  ON kill_switches (org_id, scope, coalesce(target, ''))
  WHERE disarmed_at IS NULL;

CREATE INDEX kill_switches_history ON kill_switches (org_id, engaged_at DESC);

-- Actions no agent takes on its own, whatever a workflow says.
--
-- Matched on the node's type and, optionally, a pattern over its
-- configuration — "any HTTP call whose url mentions payouts" is the shape of
-- the rule people actually want, and a type alone cannot say it.
CREATE TABLE delegation_boundaries (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id      uuid NOT NULL REFERENCES orgs (id) ON DELETE CASCADE,

  -- The node type this is about, or '*' for every type.
  node_kind   text NOT NULL,
  -- A regular expression over the node's configuration, or NULL for any.
  matches     text,

  -- Why this exists, in the words of whoever decided it. Shown to the person
  -- who ends up approving, because "policy" is not a reason anybody can act on.
  reason      text NOT NULL CHECK (length(btrim(reason)) > 0),

  created_at  timestamptz NOT NULL DEFAULT now(),
  created_by  text NOT NULL,
  -- Removing one is a decision with a date, not a delete.
  removed_at  timestamptz,
  removed_by  text
);

CREATE INDEX delegation_boundaries_live
  ON delegation_boundaries (org_id) WHERE removed_at IS NULL;

-- ---------------------------------------------------------------- RLS
ALTER TABLE kill_switches         ENABLE ROW LEVEL SECURITY;
ALTER TABLE kill_switches         FORCE  ROW LEVEL SECURITY;
ALTER TABLE delegation_boundaries ENABLE ROW LEVEL SECURITY;
ALTER TABLE delegation_boundaries FORCE  ROW LEVEL SECURITY;

CREATE POLICY tenant_rows ON kill_switches
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());
CREATE POLICY tenant_rows ON delegation_boundaries
  USING (org_id = app_current_tenant())
  WITH CHECK (org_id = app_current_tenant());

GRANT SELECT, INSERT, UPDATE ON kill_switches         TO trazium_app;
GRANT SELECT, INSERT, UPDATE ON delegation_boundaries TO trazium_app;

-- The worker claims across tenants, before anyone is signed in — the same
-- shape as recovery (0012) and the approval sweep (0017). It must not hand out
-- a run whose organisation, environment or workflow is stopped, and it cannot
-- ask RLS because it has no tenant yet.
--
-- Narrow on purpose: one boolean, and it says nothing about who engaged the
-- switch or why.
CREATE OR REPLACE FUNCTION app_run_is_stopped(p_run uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT EXISTS (
    SELECT 1
      FROM runs r
      JOIN kill_switches k ON k.org_id = r.org_id AND k.disarmed_at IS NULL
     WHERE r.id = p_run
       AND (k.scope = 'org'
         OR (k.scope = 'env'      AND k.target = r.env_slug)
         OR (k.scope = 'workflow' AND k.target = r.workflow_slug))
  )
$$;

REVOKE ALL ON FUNCTION app_run_is_stopped(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_run_is_stopped(uuid) TO trazium_app;
