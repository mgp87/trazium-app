-- 0025 · The alerter reads every organisation's rules, then evaluates each
--        one inside that organisation's own transaction.
--
-- Same shape as `app_scheduled_refs` (0015), and for the same reason: a
-- background loop has no tenant until it has read the row that names one.
-- Narrow by construction — enabled rules and nothing else — so the widest
-- thing this connection can do is list what it is about to evaluate.

CREATE OR REPLACE FUNCTION app_enabled_alert_rules()
RETURNS TABLE (
  out_id             uuid,
  out_org_id         uuid,
  out_name           text,
  out_metric         text,
  out_threshold      double precision,
  out_window_minutes integer,
  out_workflows      text[],
  out_environments   text[],
  out_channel        text,
  out_target         text,
  out_last_fired_at  timestamptz
)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT id, org_id, name, metric::text, threshold::float8, window_minutes,
         workflows, environments, channel::text, target, last_fired_at
    FROM alert_rules
   WHERE enabled
$$;

REVOKE ALL ON FUNCTION app_enabled_alert_rules() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_enabled_alert_rules() TO trazium_app;
