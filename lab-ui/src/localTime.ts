/**
 * How the UIs show a time of day: always in the browser's local time zone, on a 24-hour clock.
 * The wire (OpenADR intervals, stored plans) stays UTC; this is only how an instant is labelled,
 * so every chart axis, hour table, tooltip and message on a page reads on the same clock.
 * One implementation: callers never format a time of day themselves.
 */

const pad = (n: number) => String(n).padStart(2, "0");

const toDate = (t: number | string) => new Date(typeof t === "string" ? Date.parse(t) : t);

/** "21:05". */
export function localHhmm(t: number | string): string {
  const d = toDate(t);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** "21" on the hour, "21:30" off it: an hour table's column head. */
export function localHourLabel(t: number | string): string {
  const d = toDate(t);
  return d.getMinutes() === 0 ? pad(d.getHours()) : localHhmm(t);
}

/** The hour of the local day as a number, 21.5 for 21:30. */
export function localHourOfDay(t: number | string): number {
  const d = toDate(t);
  return d.getHours() + d.getMinutes() / 60;
}

/** The local calendar day, "2026-12-31": a key, not a label. */
export function localDayKey(t: number | string): string {
  const d = toDate(t);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** "Thu 31 Dec". */
export function localDayLabel(t: number | string): string {
  return toDate(t).toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });
}

/** A time axis tick: the day ("Thu 31 Dec") at local midnight, else "21:00". */
export function localTimeTick(t: number | string): string {
  const d = toDate(t);
  return d.getHours() === 0 && d.getMinutes() === 0 ? localDayLabel(t) : localHhmm(t);
}

/** The zone offset in force at `t`, "UTC+1". */
export function localOffsetLabel(t: number | string): string {
  const minutes = -toDate(t).getTimezoneOffset();
  const sign = minutes < 0 ? "-" : "+";
  const abs = Math.abs(minutes);
  return `UTC${sign}${Math.floor(abs / 60)}${abs % 60 ? `:${pad(abs % 60)}` : ""}`;
}

/** "2026-12-30 21:13 UTC+1": an instant that names its zone, for text that outlives the page. */
export function localStamp(t: number | string): string {
  return `${localDayKey(t)} ${localHhmm(t)} ${localOffsetLabel(t)}`;
}

/**
 * Tick instants every `intervalMinutes` on the local wall clock, counted from local midnight, so
 * a 6-hour axis ticks at 00, 06, 12 and 18 local and not at UTC's (01, 07, 13, 19 in CET). Across
 * a daylight-saving change the ticks stay on round local hours.
 */
export function localWallClockTicks(fromMs: number, toMs: number, intervalMinutes: number): number[] {
  const ticks: number[] = [];
  const day = new Date(fromMs);
  day.setHours(0, 0, 0, 0);
  for (let k = 0; ; k += 1) {
    const t = new Date(day.getFullYear(), day.getMonth(), day.getDate(), 0, k * intervalMinutes).getTime();
    if (t > toMs) break;
    if (t >= fromMs && ticks[ticks.length - 1] !== t) ticks.push(t);
  }
  return ticks;
}
