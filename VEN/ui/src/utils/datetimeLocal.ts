// Shared local <-> ISO 8601 conversion for `datetime-local` inputs, and the one short local
// display of a wire timestamp. Each was once copied per device card
// (one-concept-one-function: one shared primitive instead of near-identical helpers).

/** Date -> "YYYY-MM-DDTHH:mm" local value for a datetime-local input. */
export function dateToLocalInputValue(d: Date): string {
  const off = d.getTimezoneOffset();
  const local = new Date(d.getTime() - off * 60_000);
  return local.toISOString().slice(0, 16);
}

/** ISO 8601 (wire format) -> "YYYY-MM-DDTHH:mm" local value for a datetime-local input. */
export function isoToLocalInput(iso: string): string {
  return dateToLocalInputValue(new Date(iso));
}

/**
 * datetime-local input value -> ISO 8601 (wire format), or `null` if `local`
 * isn't (yet) a valid date — e.g. the field was cleared or is mid-edit.
 * Callers should skip the update on `null` rather than propagate an invalid
 * value, so a momentarily-empty input degrades gracefully instead of
 * throwing (new Date(local).toISOString() throws RangeError on an invalid date).
 */
export function localInputToIso(local: string): string | null {
  const d = new Date(local);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

/** The datetime-local value `hours` from now: the default of a "by when" field. */
export function localInputValueInHours(hours: number): string {
  const d = new Date();
  d.setHours(d.getHours() + hours);
  return dateToLocalInputValue(d);
}

/** A wire timestamp as the short local date and time every view shows ("Jul 12, 13:05"), on a
 * 24-hour clock whatever the browser locale. */
export function fmtDate(iso: string): string {
  return new Date(iso).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}
