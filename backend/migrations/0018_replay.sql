-- 0018 · Running it again, from the step that broke.
--
-- A replay is a new run, not an edit of the old one. The log is append-only
-- and a run that was rewritten to look like it succeeded is exactly the thing
-- this product exists to make impossible — so the failure stays, intact, and
-- the second attempt is its own chain that names its parent.
--
-- What is carried over lives in the child's own events: the steps it did not
-- re-execute are appended to its chain as `step.completed` payloads carrying
-- `replayed_from {run, seq}`. So "which steps actually ran this time?" is
-- answered by reading the child's log, and "where did the rest come from?" by
-- following that pointer into the parent's — both checkable by `verify`,
-- neither taking anyone's word for it.
--
-- These two columns are the projection of that, for a list that has to show
-- the link without walking a chain per row.

ALTER TABLE runs
  ADD COLUMN parent_run_id uuid REFERENCES runs (id) ON DELETE SET NULL,
  -- The parent seq the replay started from. Steps the parent completed before
  -- it were reused; the step containing it, and everything after, ran again.
  ADD COLUMN resumed_from  bigint;

-- Finding a run's children: rare per row, but a run detail asks it every time
-- it is opened, and a partial index costs nothing for the runs that have none.
CREATE INDEX runs_parent_idx ON runs (org_id, parent_run_id)
  WHERE parent_run_id IS NOT NULL;

/* RLS on `runs` already covers these columns — a policy is a row predicate,
not a column list, so a new column on a protected table is protected from the
moment it exists. The foreign key is within the same table and therefore within
the same tenant; a parent in another organisation could not be selected to be
named in the first place. */
