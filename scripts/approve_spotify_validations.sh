#!/usr/bin/env bash
set -euo pipefail

# Bulk-approves pending Spotify validation tracks through the Soundome HTTP API
# (`PATCH /api/validations/<id>` with `{}`), preserving their existing Spotify
# metadata while running the normal finalization pipeline (tag, move, persist).
#
# Dry-run by default; pass --apply to actually approve tracks.
#
# Usage:
#   ./scripts/approve_spotify_validations.sh [options]
#
# Options:
#   --db <path>          SQLite database path (default: $DATABASE_URL or ./data/soundome.db)
#   --api <url>          Soundome API base URL (default: http://127.0.0.1:8777)
#   --playlist-id <id>   Restrict to pending tracks in a specific Spotify playlist ID
#   --limit <n>          Approve at most <n> tracks (useful to test a small batch first)
#   --delay <seconds>    Delay between PATCH requests (default: 0.1)
#   --apply              Execute approvals (without this flag, only prints a dry-run preview)
#   --reject-missing     With --apply, DELETE tracks whose staged file is missing on disk
#   -h, --help           Show this help message

db_path="${DATABASE_URL:-./data/soundome.db}"
api_url="http://127.0.0.1:8777"
playlist_id=""
limit=""
delay="0.1"
apply=0
reject_missing=0

usage() {
    sed -n '4,22p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --db)
            db_path="$2"
            shift 2
            ;;
        --api)
            api_url="${2%/}"
            shift 2
            ;;
        --playlist-id)
            playlist_id="$2"
            shift 2
            ;;
        --limit)
            limit="$2"
            shift 2
            ;;
        --delay)
            delay="$2"
            shift 2
            ;;
        --apply)
            apply=1
            shift
            ;;
        --reject-missing)
            reject_missing=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'Unknown option: %s\n\n' "$1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

db_path="${db_path#sqlite://}"

if [[ ! -f "$db_path" ]]; then
    printf 'Database not found: %s\n' "$db_path" >&2
    exit 1
fi

if [[ -n "$playlist_id" && ! "$playlist_id" =~ ^[0-9]+$ ]]; then
    printf 'Invalid --playlist-id: %s (expected integer)\n' "$playlist_id" >&2
    exit 1
fi

if [[ -n "$limit" && ! "$limit" =~ ^[0-9]+$ ]]; then
    printf 'Invalid --limit: %s (expected integer)\n' "$limit" >&2
    exit 1
fi

playlist_filter=""
if [[ -n "$playlist_id" ]]; then
    playlist_filter="AND EXISTS (
        SELECT 1
        FROM playlist_tracks pt
        JOIN playlist p ON p.id = pt.playlist_id
        WHERE pt.track_id = t.id
          AND p.id = ${playlist_id}
          AND LOWER(p.source) = 'spotify'
    )"
else
    playlist_filter="AND (
        EXISTS (
            SELECT 1
            FROM track_ref tr
            WHERE tr.track_id = t.id
              AND LOWER(tr.type) = 'source'
              AND LOWER(tr.platform) = 'spotify'
        )
        OR EXISTS (
            SELECT 1
            FROM playlist_tracks pt
            JOIN playlist p ON p.id = pt.playlist_id
            WHERE pt.track_id = t.id
              AND LOWER(p.source) = 'spotify'
        )
    )"
fi

limit_clause=""
if [[ -n "$limit" ]]; then
    limit_clause="LIMIT ${limit}"
fi

query="
SELECT t.id, COALESCE(t.validation_reason, ''), REPLACE(t.title, char(9), ' ')
FROM track t
WHERE t.needs_validation = 1
  AND t.validation_reason IN ('metadata_partial_match', 'metadata_no_match')
  ${playlist_filter}
ORDER BY t.id ASC
${limit_clause};
"

mapfile -t rows < <(sqlite3 -noheader -batch -separator $'\t' "$db_path" "$query")

total="${#rows[@]}"
if [[ "$total" -eq 0 ]]; then
    printf 'No matching pending Spotify tracks found in %s.\n' "$db_path"
    exit 0
fi

printf 'Found %d pending Spotify track(s) eligible for approval in %s.\n' "$total" "$db_path"

if [[ "$apply" -eq 0 ]]; then
    printf 'Dry-run mode (pass --apply to approve via %s/api/validations/<id>).\n' "$api_url"
    printf '\nSample (first 20):\n'
    count=0
    for row in "${rows[@]}"; do
        IFS=$'\t' read -r id reason title <<<"$row"
        printf '  #%-6s [%-22s] %s\n' "$id" "$reason" "$title"
        count=$((count + 1))
        if [[ "$count" -ge 20 ]]; then
            break
        fi
    done
    if [[ "$total" -gt 20 ]]; then
        printf '  ... and %d more.\n' "$((total - 20))"
    fi
    exit 0
fi

ok=0
rejected=0
failed=0
failed_ids=()

for i in "${!rows[@]}"; do
    IFS=$'\t' read -r id reason title <<<"${rows[$i]}"
    idx=$((i + 1))

    resp_file="$(mktemp)"
    http_code="$(
        curl -sS -o "$resp_file" -w '%{http_code}' \
            -X PATCH "${api_url}/api/validations/${id}" \
            -H 'Content-Type: application/json' \
            -d '{}' || printf '000'
    )"

    if [[ "$http_code" -ge 200 && "$http_code" -lt 300 ]]; then
        ok=$((ok + 1))
        printf '[%d/%d] OK     #%-6s (%s) %s\n' "$idx" "$total" "$id" "$reason" "$title"
    else
        err_body="$(tr '\n' ' ' <"$resp_file" | cut -c1-200)"
        if [[ "$reject_missing" -eq 1 && "$err_body" == *"missing on disk"* ]]; then
            del_code="$(
                curl -sS -o /dev/null -w '%{http_code}' \
                    -X DELETE "${api_url}/api/validations/${id}" || printf '000'
            )"
            if [[ "$del_code" -ge 200 && "$del_code" -lt 300 ]]; then
                rejected=$((rejected + 1))
                printf '[%d/%d] REJECT #%-6s (missing on disk) %s\n' "$idx" "$total" "$id" "$title"
            else
                failed=$((failed + 1))
                failed_ids+=("$id")
                printf '[%d/%d] FAIL   #%-6s DELETE HTTP %s — %s\n' "$idx" "$total" "$id" "$del_code" "$title" >&2
            fi
        else
            failed=$((failed + 1))
            failed_ids+=("$id")
            printf '[%d/%d] FAIL   #%-6s HTTP %s — %s (%s)\n' "$idx" "$total" "$id" "$http_code" "$title" "$err_body" >&2
        fi
    fi
    rm -f "$resp_file"

    if [[ "$idx" -lt "$total" && "$delay" != "0" ]]; then
        sleep "$delay"
    fi
done

printf '\nDone: %d approved, %d rejected (missing on disk), %d failed (total %d).\n' "$ok" "$rejected" "$failed" "$total"
if [[ "${#failed_ids[@]}" -gt 0 ]]; then
    printf 'Failed track IDs: %s\n' "${failed_ids[*]}" >&2
    exit 1
fi
