#!/usr/bin/env bash
# A backup that has been restored is a backup. Everything else is a file.
#
# Takes a consistent dump of the database, encrypts it, and puts it where the
# database is not. Runs from cron, a scheduled container, or by hand — it takes
# its configuration from the environment and says what it did.
#
#   DATABASE_URL          what to dump (the owner, not the app role)
#   BACKUP_BUCKET         s3://bucket/prefix
#   BACKUP_S3_ENDPOINT    R2's endpoint, or MinIO's for a rehearsal
#   BACKUP_AGE_RECIPIENT  age public key; without it the script refuses
#   BACKUP_KEEP_DAYS      default 30
#
# Encrypted with age rather than left to the bucket's server-side encryption,
# because server-side encryption protects against somebody stealing a disk and
# not against somebody holding the bucket's credentials. A dump of this
# database is every customer's chain: it deserves a key we hold separately.

set -euo pipefail

: "${DATABASE_URL:?DATABASE_URL is required}"
: "${BACKUP_BUCKET:?BACKUP_BUCKET is required, as s3://bucket/prefix}"
: "${BACKUP_AGE_RECIPIENT:?BACKUP_AGE_RECIPIENT is required — an unencrypted dump of this database is every customer's chain}"
KEEP_DAYS="${BACKUP_KEEP_DAYS:-30}"

stamp="$(date -u +%Y-%m-%dT%H-%M-%SZ)"
name="trazium-${stamp}.dump.age"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

echo "backup: dumping"
# Custom format: parallel restore, selective restore, and compressed already.
# `--no-owner` because the role names on the far side of a restore are not
# guaranteed to be these ones, and a restore that fails on `OWNER TO` at 3am is
# a restore that did not happen.
pg_dump --format=custom --no-owner --no-privileges --file="$work/dump" "$DATABASE_URL"

bytes="$(wc -c < "$work/dump" | tr -d ' ')"
echo "backup: dumped ${bytes} bytes"

# A dump that is suspiciously small is a dump of an empty database, which is
# what a misconfigured DATABASE_URL produces. Better to fail loudly than to
# overwrite thirty days of good backups with thirty days of nothing.
if [ "$bytes" -lt 10000 ]; then
  echo "backup: refusing — ${bytes} bytes is not this database" >&2
  exit 1
fi

age --encrypt --recipient "$BACKUP_AGE_RECIPIENT" --output "$work/$name" "$work/dump"
echo "backup: encrypted"

aws s3 cp "$work/$name" "${BACKUP_BUCKET}/${name}" \
  ${BACKUP_S3_ENDPOINT:+--endpoint-url "$BACKUP_S3_ENDPOINT"}
echo "backup: uploaded ${name}"

# Old ones go. The bucket's own lifecycle rule should do this too — belt and
# braces, because a lifecycle rule somebody removed is silent and this is not.
cutoff="$(date -u -d "${KEEP_DAYS} days ago" +%Y-%m-%d 2>/dev/null || date -u -v-"${KEEP_DAYS}"d +%Y-%m-%d)"
aws s3 ls "${BACKUP_BUCKET}/" ${BACKUP_S3_ENDPOINT:+--endpoint-url "$BACKUP_S3_ENDPOINT"} \
  | awk '{print $4}' | grep '^trazium-' | while read -r old; do
    when="${old#trazium-}"; when="${when%%T*}"
    if [[ "$when" < "$cutoff" ]]; then
      aws s3 rm "${BACKUP_BUCKET}/${old}" ${BACKUP_S3_ENDPOINT:+--endpoint-url "$BACKUP_S3_ENDPOINT"}
      echo "backup: removed ${old}, past ${KEEP_DAYS} days"
    fi
  done

echo "backup: done"
