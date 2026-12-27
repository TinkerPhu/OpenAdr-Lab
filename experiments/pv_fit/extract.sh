#!/bin/bash
# Extract the PV-fit inputs from InfluxDB, one UTC day per query, into <OUT>/<name>_<day>.csv.
#
#   bash extract.sh <config file>
#
# The config (bash, sourced; see extract.env.example) names the server, the read-only token file,
# the output directory and the series. Site-specific bucket, tag and filter names live only there,
# never in this repo. Each series is "name|mode|bucket|flux filter expression":
#   mode mean   hourly mean of the series, stamped at the hour START (timeSrc "_start")
#   mode pivot  all fields pivoted on (_time, age_h): the forecast grid, every lead
#
# Load rules for a small shared InfluxDB: one day per query, server-side aggregation, a pause
# between queries, no queries in the QUIET window (local time, e.g. the host's backup), and stop at
# the first refused query instead of saving the error as data. Days already extracted are skipped,
# so a rerun only fetches new days; the current UTC day is never fetched (it is not complete).
set -u
# shellcheck source=/dev/null
source "$1"
: "${INFLUX_URL:?}" "${INFLUX_ORG:?}" "${TOKEN_FILE:?}" "${OUT:?}" "${START:?}"
END=${END:-$(date -u +%F)}
PAUSE_S=${PAUSE_S:-2}
QUIET=${QUIET:-}          # e.g. 0425-0735 (HHMM-HHMM, local time)
TZ_LOCAL=${TZ_LOCAL:-Europe/Zurich}
mkdir -p "$OUT"

q() {
  curl -s --max-time 60 -XPOST "$INFLUX_URL/api/v2/query?org=$INFLUX_ORG" \
    -H "Authorization: Token $(cat "$TOKEN_FILE")" -H "Accept: application/csv" \
    -H "Content-type: application/vnd.flux" --data "$1"
}

wait_quiet() {
  [ -z "$QUIET" ] && return
  while h=$(TZ=$TZ_LOCAL date +%H%M); [ "$h" -ge "${QUIET%-*}" ] && [ "$h" -le "${QUIET#*-}" ]; do sleep 300; done
}

flux() {  # mode bucket filter day next-day
  local range="range(start: ${4}T00:00:00Z, stop: ${5}T00:00:00Z)"
  case "$1" in
    mean) echo "from(bucket:\"$2\") |> $range |> filter(fn:(r)=> $3) |> aggregateWindow(every: 1h, fn: mean, timeSrc: \"_start\", createEmpty: false) |> keep(columns:[\"_time\",\"_value\"])" ;;
    pivot) echo "from(bucket:\"$2\") |> $range |> filter(fn:(r)=> $3) |> pivot(rowKey:[\"_time\",\"age_h\"], columnKey:[\"_field\"], valueColumn:\"_value\") |> drop(columns:[\"_start\",\"_stop\",\"_measurement\"])" ;;
    *) echo "unknown mode $1" >&2; exit 2 ;;
  esac
}

d=$START
while [[ "$d" < "$END" ]]; do
  n=$(date -u -d "$d +1 day" +%F)
  for s in "${SERIES[@]}"; do
    IFS='|' read -r name mode bucket filter from <<< "$s"
    f="$OUT/${name}_$d.csv"
    [ -e "$f" ] && continue
    [ -n "${from:-}" ] && [[ "$d" < "$from" ]] && continue
    wait_quiet
    q "$(flux "$mode" "$bucket" "$filter" "$d" "$n")" > "$f.tmp"
    if grep -q '"code"' "$f.tmp"; then
      echo "$d $name refused: $(head -c 200 "$f.tmp")" >> "$OUT/progress.log"
      rm -f "$f.tmp"
      exit 1
    fi
    mv "$f.tmp" "$f"
    sleep "$PAUSE_S"
  done
  echo "$d done" >> "$OUT/progress.log"
  d=$n
done
echo "DONE $(date -u +%FT%TZ)" >> "$OUT/progress.log"
