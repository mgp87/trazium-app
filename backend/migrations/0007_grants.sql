-- 0007 · Grants: what the application role may do, and — the point — what it
--        may not.
--
-- The app role holds no UPDATE or DELETE on `events`. Append-only is enforced
-- by grant, below the application: alter one bit and `verify` reports the
-- exact seq, and there is no privileged path around the record. This is
-- tested, not assumed — a CI check connects as trazium_app and expects
-- UPDATE/DELETE on events to fail.

GRANT USAGE ON SCHEMA public TO trazium_app;

-- Default: full DML on ordinary tables (RLS still constrains every row).
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO trazium_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO trazium_app;

-- The chain: INSERT and SELECT only. Revoke covers the parent and every
-- partition, present and future (partitions inherit the parent's grants at
-- creation when created by the same owner; pg_partman is configured to apply
-- the template's grants — belt and braces, the CI test is the truth).
REVOKE UPDATE, DELETE, TRUNCATE ON events FROM trazium_app;
REVOKE UPDATE, DELETE, TRUNCATE ON events_2026_07 FROM trazium_app;
REVOKE UPDATE, DELETE, TRUNCATE ON events_2026_08 FROM trazium_app;
REVOKE UPDATE, DELETE, TRUNCATE ON events_2026_09 FROM trazium_app;
REVOKE UPDATE, DELETE, TRUNCATE ON events_2026_10 FROM trazium_app;
REVOKE UPDATE, DELETE, TRUNCATE ON events_default FROM trazium_app;

-- Definitions are immutable: insert-idempotent by hash, never rewritten.
-- (No DELETE either: retention of the record outlives the workflow.)
REVOKE UPDATE, DELETE, TRUNCATE ON definitions FROM trazium_app;

-- Verifications are themselves part of the record.
REVOKE UPDATE, DELETE, TRUNCATE ON verifications FROM trazium_app;

GRANT SELECT ON secrets_metadata TO trazium_app;
