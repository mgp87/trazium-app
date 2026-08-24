-- 0014 · A partition is not a back door.
--
-- `events` is partitioned by month, and 0004 enabled RLS on the parent. That is
-- enough when the query names the parent: Postgres checks the parent's policies
-- and privileges, and every tenant sees only its own rows.
--
-- It is not enough when the query names a partition. Row security is a property
-- of the table being queried, and policies are not inherited by partitions, so
-- `SELECT * FROM events_2026_08` was checked against a table with no policies
-- at all. 0007's blanket `GRANT SELECT ON ALL TABLES` had handed the app role
-- direct access to every partition that existed at the time — which meant one
-- table name away from every tenant's log.
--
-- Two fixes, because either alone leaves a way back in:
--
--   1. the app role loses direct access to partitions. It never wanted it:
--      partitions are how retention works (drop a month), not something the
--      application names. Access through the parent is unaffected — a
--      partitioned table's privileges are checked on the parent.
--   2. every partition gets row security and the same tenant policy anyway, so
--      that a future grant — by a migration, by an operator, by pg_partman —
--      cannot reopen this.
--
-- Future partitions inherit neither problem nor protection automatically, so
-- `app_secure_event_partition` exists to be called on each new one. pg_partman
-- applies a template table's grants and policies to partitions it creates;
-- this is that template, as a function, for the native partitions the dev stack
-- and the migrations create.

CREATE OR REPLACE FUNCTION app_secure_event_partition(p_table regclass)
RETURNS void
LANGUAGE plpgsql AS
$$
BEGIN
  EXECUTE format('REVOKE ALL ON %s FROM trazium_app', p_table);
  EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', p_table);
  EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', p_table);

  -- Same policy as the parent's: a row belongs to the tenant of the request.
  IF NOT EXISTS (
    SELECT 1 FROM pg_policies
     WHERE schemaname = 'public'
       AND tablename = p_table::text
       AND policyname = 'tenant_rows'
  ) THEN
    EXECUTE format(
      'CREATE POLICY tenant_rows ON %s USING (org_id = app_current_tenant())
       WITH CHECK (org_id = app_current_tenant())',
      p_table
    );
  END IF;
END
$$;

-- Every partition that exists today, including the default one.
DO $$
DECLARE p regclass;
BEGIN
  FOR p IN
    SELECT c.oid::regclass
      FROM pg_inherits i
      JOIN pg_class c ON c.oid = i.inhrelid
     WHERE i.inhparent = 'events'::regclass
  LOOP
    PERFORM app_secure_event_partition(p);
  END LOOP;
END
$$;
