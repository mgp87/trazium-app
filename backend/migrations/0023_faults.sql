-- 0023 · Fault injection (F-101): make a node misbehave on purpose.
--
-- A cassette (0022) proves a workflow does the right thing when its calls
-- succeed. This proves it does a sensible thing when they do not. A run can
-- carry a map of node → fault, and when the engine reaches a faulted node it
-- produces the fault instead of executing: a timeout, a 500, or a malformed
-- output that the downstream nodes have to survive.
--
-- Like a cassette, it makes no external call — the fault replaces the call — so
-- these runs are cheap and offline, which is what a test wants. And like a
-- cassette it is a property of the run, set once at creation, so the worker
-- reads one row.

ALTER TABLE runs ADD COLUMN faults jsonb;
