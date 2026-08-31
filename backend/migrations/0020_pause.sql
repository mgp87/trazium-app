-- Human-on-the-loop (F-152): a run can be stopped without being ended.
--
-- `paused` is not a kind of failure and not a kind of approval. An approval is
-- the workflow asking; a pause is a person interrupting, and the difference
-- matters to everyone reading the list: one is the design working, the other is
-- somebody with their hand on the brake.
--
-- The signal itself is not here. Pause, resume and cancel are events, like
-- everything else — the log is the truth, and a control plane that kept its
-- intentions in a column would be a second record of what was asked for.

ALTER TYPE run_state ADD VALUE IF NOT EXISTS 'paused';
