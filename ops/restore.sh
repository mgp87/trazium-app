#!/usr/bin/env bash
# Putting it back, and proving it went back.
#
# The half of a backup that matters. This is the script somebody runs at three
# in the morning having never run it before, so it is verbose on purpose, it
# times itself, and it finishes by checking the thing this product exists to
# check: that the chains still verify.
#
#   RESTORE_URL           where to restore *to* — never the live database by
#                         default; the script refuses one that looks live
#   BACKUP_BUCKET         s3://bucket/prefix
#   BACKUP_S3_ENDPOINT    R2's endpoint, or MinIO's for a rehearsal
#   BACKUP_AGE_KEY_FILE   the age identity file
#   BACKUP_FILE           which one; omitted means the newest
#
# Usage:
#   ops/restore.sh                       # newest backup into RESTORE_URL
#   BACKUP_FILE=trazium-….dump.age ops/restore.sh

set -euo pipefail

: "${RESTORE_URL:?RESTORE_URL is required}"
: "${BACKUP_BUCKET:?BACKUP_BUCKET is required}"
: "${BACKUP_AGE_KEY_FILE:?BACKUP_AGE_KEY_FILE is required}"

# A restore into the live database is a decision, not a default. Somebody who
# means it sets the variable; somebody who typed the wrong URL at 3am does not.
if [[ "$RESTORE_URL" == *"/trazium" && "${I_MEAN_IT:-}" != "yes" ]]; then
  echo "restore: RESTORE_URL looks like the live database." >&2
  echo "         Restore into a fresh one and switch over, or set I_MEAN_IT=yes." >&2
  exit 1
fi

started="$(date +%s)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

s3() { aws s3 "$@" ${BACKUP_S3_ENDPOINT:+--endpoint-url "$BACKUP_S3_ENDPOINT"}; }

file="${BACKUP_FILE:-}"
if [ -z "$file" ]; then
  file="$(s3 ls "${BACKUP_BUCKET}/" | awk '{print $4}' | grep '^trazium-' | sort | tail -1)"
  [ -n "$file" ] || { echo "restore: nothing in ${BACKUP_BUCKET}" >&2; exit 1; }
fi
echo "restore: using ${file}"

s3 cp "${BACKUP_BUCKET}/${file}" "$work/$file"
age --decrypt --identity "$BACKUP_AGE_KEY_FILE" --output "$work/dump" "$work/$file"
echo "restore: decrypted $(wc -c < "$work/dump" | tr -d ' ') bytes"

# The roles have to exist before the objects that belong to them. `--no-owner`
# on the dump means this does not have to match exactly, but the app role must
# be there for the grants in the migrations to land.
psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -c \
  "DO \$\$ BEGIN
     IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'trazium_app') THEN
       CREATE ROLE trazium_app LOGIN PASSWORD 'trazium_app';
     END IF;
   END \$\$;" >/dev/null

echo "restore: loading"
# Parallel where the machine allows it. `--exit-on-error` because a restore
# that half-worked is worse than one that failed: somebody will assume it is
# fine and find out in a month.
pg_restore --dbname="$RESTORE_URL" --no-owner --no-privileges \
  --jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)" \
  --exit-on-error "$work/dump"

elapsed=$(( $(date +%s) - started ))
echo "restore: loaded in ${elapsed}s"

# ------------------------------------------------------------------ proof
#
# A restore that loaded without error is not yet a restore that worked. These
# three checks are what "it worked" means for this product specifically.

echo "restore: checking"
psql "$RESTORE_URL" -v ON_ERROR_STOP=1 -qAt <<'SQL'
\echo -- organisations, runs and events
SELECT format('  %s organisation(s), %s run(s), %s event(s)',
  (SELECT count(*) FROM orgs), (SELECT count(*) FROM runs), (SELECT count(*) FROM events));

\echo -- every run still has its chain head
SELECT CASE WHEN count(*) = 0
  THEN '  ok    every run has a chain head'
  ELSE format('  FAIL  %s run(s) restored without a chain head', count(*)) END
FROM runs r WHERE NOT EXISTS (
  SELECT 1 FROM chain_heads c WHERE c.run_id = r.id
) AND EXISTS (SELECT 1 FROM events e WHERE e.run_id = r.id);

\echo -- no chain has a gap in its sequence
SELECT CASE WHEN count(*) = 0
  THEN '  ok    no gaps in any chain'
  ELSE format('  FAIL  %s run(s) have a gap in seq', count(*)) END
FROM (
  SELECT run_id FROM events GROUP BY run_id
  HAVING max(seq) - min(seq) + 1 <> count(*)
) gaps;

\echo -- row level security is still forced on every tenant table
SELECT CASE WHEN count(*) = 0
  THEN '  ok    RLS forced on every tenant table'
  ELSE format('  FAIL  %s table(s) restored without forced RLS: %s',
              count(*), string_agg(relname, ', ')) END
FROM pg_class
WHERE relname IN ('orgs','users','org_members','api_tokens','tenant_limits',
                  'workflows','definitions','refs','runs','events','chain_heads')
  AND (NOT relrowsecurity OR NOT relforcerowsecurity);
SQL

echo
echo "restore: ${elapsed}s from start to checked."
echo "         The chain arithmetic itself is checked by \`trazium verify\` against"
echo "         the restored database — see ops/RUNBOOK.md, step 6."
