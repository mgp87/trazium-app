#!/usr/bin/env bash
# The rehearsal. Dump a database, restore it somewhere else, check what came
# back, and say how long it took.
#
# This is `backup.sh` and `restore.sh` with the bucket and the encryption taken
# out, so it needs nothing but Postgres and can therefore run in CI on every
# change. That matters more than it sounds: the reason restores fail is almost
# never the encryption or the upload, it is a schema that moved, a role that
# does not exist, or an extension nobody remembered. Those break here.
#
#   SOURCE_URL   the database to dump
#   TARGET_URL   where to put it (dropped and recreated)

set -euo pipefail

: "${SOURCE_URL:?SOURCE_URL is required}"

# `pg_dump` must be at least the server's version. This is the most common way
# a rehearsal fails on somebody's laptop, and the error Postgres gives is clear
# but easy to skim past at three in the morning.
server="$(psql "${SOURCE_URL}" -qAt -c 'SHOW server_version' | cut -d. -f1)"
client="$(pg_dump --version | grep -oE '[0-9]+' | head -1)"
if [ "$client" -lt "$server" ]; then
  echo "rehearse: pg_dump is ${client} and the server is ${server}." >&2
  echo "          Use the matching client — on macOS with Homebrew that is" >&2
  echo "          /opt/homebrew/opt/postgresql@${server}/bin, or run this inside" >&2
  echo "          the database container." >&2
  exit 1
fi
: "${TARGET_URL:?TARGET_URL is required}"

started="$(date +%s)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

target_db="${TARGET_URL##*/}"
admin_url="${TARGET_URL%/*}/postgres"

echo "rehearse: dumping"
pg_dump --format=custom --no-owner --no-privileges --file="$work/dump" "$SOURCE_URL"
echo "rehearse: $(wc -c < "$work/dump" | tr -d ' ') bytes"

echo "rehearse: recreating ${target_db}"
psql "$admin_url" -v ON_ERROR_STOP=1 -qAt \
  -c "DROP DATABASE IF EXISTS ${target_db} WITH (FORCE)" \
  -c "CREATE DATABASE ${target_db}" >/dev/null

psql "$TARGET_URL" -v ON_ERROR_STOP=1 -qAt -c \
  "DO \$\$ BEGIN
     IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'trazium_app') THEN
       CREATE ROLE trazium_app LOGIN PASSWORD 'trazium_app';
     END IF;
   END \$\$;" >/dev/null

echo "rehearse: restoring"
pg_restore --dbname="$TARGET_URL" --no-owner --no-privileges --exit-on-error "$work/dump"

elapsed=$(( $(date +%s) - started ))
echo "rehearse: restored in ${elapsed}s"

# ------------------------------------------------------------------ proof
failures=0
check() {
  local label="$1" sql="$2"
  local result
  result="$(psql "$TARGET_URL" -qAt -c "$sql")"
  if [ "$result" = "0" ]; then
    echo "  ok    ${label}"
  else
    echo "  FAIL  ${label}: ${result}"
    failures=$((failures + 1))
  fi
}

echo "rehearse: checking"
psql "$TARGET_URL" -qAt -c \
  "SELECT format('  %s org(s), %s run(s), %s event(s)',
    (SELECT count(*) FROM orgs), (SELECT count(*) FROM runs), (SELECT count(*) FROM events))"

check "every run with events has a chain head" \
  "SELECT count(*) FROM runs r
    WHERE NOT EXISTS (SELECT 1 FROM chain_heads c WHERE c.run_id = r.id)
      AND EXISTS (SELECT 1 FROM events e WHERE e.run_id = r.id)"

check "no chain has a gap in its sequence" \
  "SELECT count(*) FROM (
     SELECT run_id FROM events GROUP BY run_id
     HAVING max(seq) - min(seq) + 1 <> count(*)) gaps"

check "every event's previous hash is the one before it" \
  "SELECT count(*) FROM (
     SELECT run_id, seq, prev_hash,
            lag(event_hash) OVER (PARTITION BY run_id ORDER BY seq) AS should_be
       FROM events) walked
    WHERE should_be IS NOT NULL AND prev_hash <> should_be"

check "row level security is still forced on every tenant table" \
  "SELECT count(*) FROM pg_class
    WHERE relname IN ('orgs','users','org_members','api_tokens','tenant_limits',
                      'workflows','definitions','refs','runs','events','chain_heads')
      AND (NOT relrowsecurity OR NOT relforcerowsecurity)"

check "the app role still cannot delete an event" \
  "SELECT count(*) FROM information_schema.role_table_grants
    WHERE grantee = 'trazium_app' AND table_name = 'events'
      AND privilege_type IN ('DELETE','UPDATE')"

echo
if [ "$failures" -gt 0 ]; then
  echo "rehearse: ${failures} check(s) failed after ${elapsed}s"
  exit 1
fi
echo "rehearse: restored and checked in ${elapsed}s"
