-- 0010 · A verification belongs to a chain, not to a projection.
--
-- `verifications.run_id` referenced `runs`, which reads sensibly until you
-- notice the direction: `runs` is a projection the runtime maintains for
-- listing, and the log is the truth (0004 says so in its own comment). A
-- foreign key from the record to the projection inverts that, and it has two
-- concrete consequences:
--
--   * control-plane chains (F-014's `ref.updated`, F-133's everything else)
--     have no execution and therefore no `runs` row, yet a promotion history
--     that cannot be verified is not evidence of anything;
--   * ingested runs (F-116) arrive as a chain first; refusing to verify one
--     until a projection catches up would make custody depend on bookkeeping.
--
-- The verification still names its run, and RLS still confines it to the
-- tenant. What goes away is the requirement that somebody else wrote a row
-- first.

ALTER TABLE verifications DROP CONSTRAINT IF EXISTS verifications_run_id_fkey;
