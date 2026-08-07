-- 0004 · The chain: events, chain heads, runs projection, queue, approvals,
--        verifications.
--
-- The log is the source of truth. `events` is append-only BY GRANT (0007
-- revokes UPDATE/DELETE from the app role — tested, not assumed) and
-- partitioned monthly, so retention is a partition drop, not a delete storm.
-- Run state is a fold over events; `runs` is a projection the runtime
-- maintains in the same transaction as the append, for listing without
-- folding the log per request. Alter one event byte and verify names the seq.

CREATE TYPE run_state AS ENUM (
  'pending', 'running', 'waiting_approval', 'completed', 'failed', 'cancelled'
);

CREATE TABLE events (
  org_id       uuid NOT NULL,
  run_id       uuid NOT NULL,
  seq          bigint NOT NULL,
  -- Open vocabulary on purpose: phase 2/M17 add oversight.*, accountability.*
  -- and more. An enum would make every new event type a migration; the
  -- canonical list lives with the canonicaliser and its golden vectors.
  event_type   text NOT NULL,
  actor        text NOT NULL,
  node         text,
  -- Small payloads inline; anything above the threshold lives in the payload
  -- store and this stays NULL. Either way payload_hash is inside the hashed
  -- event, so a tampered blob is as detectable as a tampered row.
  payload      jsonb,
  payload_hash text NOT NULL,
  payload_bytes integer NOT NULL DEFAULT 0,
  prev_hash    text NOT NULL,
  -- blake3( canon(event) || prev_hash ), hex.
  event_hash   text NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  -- A partitioned PK must include the partition key; real per-run sequence
  -- uniqueness is guaranteed by the append transaction, which advances
  -- chain_heads.seq under its row lock.
  PRIMARY KEY (org_id, run_id, seq, created_at)
) PARTITION BY RANGE (created_at);

-- Native monthly partitions for the dev window plus a DEFAULT so an insert
-- can never fail for lack of a partition. pg_partman owns this in production.
CREATE TABLE events_2026_07 PARTITION OF events FOR VALUES FROM ('2026-07-01') TO ('2026-08-01');
CREATE TABLE events_2026_08 PARTITION OF events FOR VALUES FROM ('2026-08-01') TO ('2026-09-01');
CREATE TABLE events_2026_09 PARTITION OF events FOR VALUES FROM ('2026-09-01') TO ('2026-10-01');
CREATE TABLE events_2026_10 PARTITION OF events FOR VALUES FROM ('2026-10-01') TO ('2026-11-01');
CREATE TABLE events_default PARTITION OF events DEFAULT;

CREATE INDEX events_run_idx  ON events (org_id, run_id, seq);
CREATE INDEX events_time_idx ON events (org_id, created_at DESC);
CREATE INDEX events_type_idx ON events (org_id, event_type);

-- Latest hash per run, written in the same transaction as the event append —
-- this row's lock is what makes appends atomic and seq gapless per run.
CREATE TABLE chain_heads (
  org_id     uuid NOT NULL,
  run_id     uuid NOT NULL,
  seq        bigint NOT NULL,
  event_hash text NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (org_id, run_id)
);

-- Projection, not truth: every column here is derivable from the log, and a
-- rebuild-from-events routine is the recovery story. Kept so the runs list,
-- filters and the overview are one indexed query.
CREATE TABLE runs (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id        uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  workflow_slug text NOT NULL,
  env_slug      text NOT NULL,
  def_hash      text NOT NULL,
  state         run_state NOT NULL DEFAULT 'pending',
  trigger       trigger_kind NOT NULL,
  started_at    timestamptz NOT NULL DEFAULT now(),
  ended_at      timestamptz,
  duration_ms   bigint,
  steps         integer NOT NULL DEFAULT 0,
  cost_usd      numeric(12, 4) NOT NULL DEFAULT 0,
  tokens        bigint NOT NULL DEFAULT 0,
  -- NULL until verify has run against this run; diverges_at set on failure.
  chain_ok      boolean,
  diverges_at   bigint,
  FOREIGN KEY (org_id, workflow_slug) REFERENCES workflows (org_id, slug),
  FOREIGN KEY (org_id, def_hash)      REFERENCES definitions (org_id, def_hash)
);
CREATE INDEX runs_org_time_idx     ON runs (org_id, started_at DESC);
CREATE INDEX runs_org_workflow_idx ON runs (org_id, workflow_slug, started_at DESC);
CREATE INDEX runs_org_state_idx    ON runs (org_id, state);

-- The queue. Postgres, no Redis: workers claim with
--   SELECT … FOR UPDATE SKIP LOCKED
-- and a per-tenant semaphore bounded by tenant_limits.concurrency keeps two
-- tenants from stealing each other's slots.
CREATE TABLE run_queue (
  id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  org_id       uuid NOT NULL,
  run_id       uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  available_at timestamptz NOT NULL DEFAULT now(),
  claimed_by   text,
  claimed_at   timestamptz,
  attempts     integer NOT NULL DEFAULT 0
);
CREATE INDEX run_queue_claim_idx ON run_queue (available_at) WHERE claimed_at IS NULL;

-- Parked human decisions, as a projection: the truth is the
-- approval.requested / granted / denied events. A parked run holds no
-- concurrency slot; the row exists so the approvals inbox is one query.
CREATE TABLE approvals (
  org_id        uuid NOT NULL,
  run_id        uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  seq           bigint NOT NULL,
  workflow_slug text NOT NULL,
  env_slug      text NOT NULL,
  node          text NOT NULL,
  question      text NOT NULL,
  summary       text NOT NULL DEFAULT '',
  requested_at  timestamptz NOT NULL DEFAULT now(),
  decided_at    timestamptz,
  decided_by    text,
  decision      text CHECK (decision IN ('granted', 'denied')),
  reason        text,
  PRIMARY KEY (org_id, run_id, seq)
);
CREATE INDEX approvals_open_idx ON approvals (org_id, requested_at) WHERE decided_at IS NULL;

-- One row per `trazium verify` invocation: exit code, chain head, and the
-- named checks with their verdicts — the report the CI acted on.
CREATE TABLE verifications (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  org_id     uuid NOT NULL,
  run_id     uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  exit_code  integer NOT NULL,
  chain_head text NOT NULL,
  checks     jsonb NOT NULL,
  ran_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX verifications_run_idx ON verifications (org_id, run_id, ran_at DESC);

-- ---------------------------------------------------------------- RLS
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY[
    'events','chain_heads','runs','run_queue','approvals','verifications'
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
