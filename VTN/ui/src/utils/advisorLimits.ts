/**
 * The import-limit events a limits run starts from (openspec `fleet-cockpit-limits` D4): one per
 * steered VEN, over the target's hours, each hour at the highest import the VEN reports it could
 * reach (`GET /api/steering/flexibility`), rounded up. A plan cannot exceed what the site can reach,
 * so publishing them changes nothing; the advisor then only rewrites their numbers, and the events
 * go out with the contract `toEventInput` writes, as the price event does.
 */
import type { AdvisorStrategy, FlexibilityHour, TargetSlot } from "../api/types";
import type { SignalDraft } from "./signalDraft";

export const IMPORT_LIMIT = "IMPORT_CAPACITY_LIMIT";

/**
 * Each strategy's levers, as the BFF's `steering_run::Strategy` moves them: whether a round moves
 * the prices, the import limits, and whether the limits are one cap on one event for every steered
 * VEN (`common`) instead of one event per VEN split by room.
 */
export const STRATEGIES: Record<AdvisorStrategy, { label: string; prices: boolean; limits: boolean; common: boolean }> = {
  prices: { label: "Prices", prices: true, limits: false, common: false },
  limits: { label: "Import limits per VEN", prices: false, limits: true, common: false },
  both: { label: "Prices and import limits", prices: true, limits: true, common: false },
  common_limits: { label: "Common import limit", prices: false, limits: true, common: true },
};

/** What the advisor's strategy switch and run log call each strategy. */
export const STRATEGY_LABELS = Object.fromEntries(
  Object.entries(STRATEGIES).map(([k, s]) => [k, s.label]),
) as Record<AdvisorStrategy, string>;

export type LimitDrafts =
  | { ok: true; drafts: { ven: string; draft: SignalDraft }[] }
  | { ok: false; reason: string };

const roundUp = (kw: number) => Math.ceil(kw * 10 - 1e-9) / 10;

/**
 * The drafts for `vens` (empty: every VEN the flexibility names). With `common`, ONE draft for all
 * of them (its `ven` empty, targeted at `vens`), each hour at the most any of them could import.
 */
export function limitDrafts({
  target,
  vens,
  hours,
  programID,
  nowMs,
  common = false,
}: {
  target: TargetSlot[];
  vens: string[];
  hours: FlexibilityHour[] | undefined;
  programID: string;
  nowMs: number;
  common?: boolean;
}): LimitDrafts {
  if (target.length === 0) return { ok: false, reason: "There is no target to steer to." };
  if (!hours) return { ok: false, reason: "Reading the VENs' flexibility…" };
  const steered = vens.length > 0 ? vens : [...new Set(hours.flatMap((h) => h.vens.map((v) => v.ven)))];
  const stamp = new Date(nowMs).toISOString().slice(0, 16).replace("T", " ");
  const drafts: { ven: string; highest: (start: string) => number; draft: SignalDraft }[] = [];
  for (const ven of steered) {
    const highest = (start: string) =>
      hours.find((h) => h.start === start)?.vens.find((v) => v.ven === ven)?.highestKw ?? null;
    const known = hours.map((h) => highest(h.start)).filter((v): v is number => v !== null);
    if (known.length === 0) {
      return { ok: false, reason: `${ven} reports no flexibility yet, so it cannot be limited.` };
    }
    const fallback = Math.max(...known);
    drafts.push({
      ven,
      highest: (start: string) => highest(start) ?? fallback,
      draft: {
        programID,
        eventName: `steering limit ${ven} ${stamp} UTC`,
        targets: [ven],
        types: [IMPORT_LIMIT],
        recurrence: { kind: "once" as const },
        intervals: target.map((slot) => ({
          start: slot.start,
          end: slot.end,
          values: { [IMPORT_LIMIT]: roundUp(Math.max(0, highest(slot.start) ?? fallback)) },
        })),
      },
    });
  }
  if (!common) return { ok: true, drafts: drafts.map(({ ven, draft }) => ({ ven, draft })) };
  const first = drafts[0]?.draft;
  if (!first) return { ok: false, reason: "No VEN to limit." };
  return {
    ok: true,
    drafts: [
      {
        ven: "",
        draft: {
          ...first,
          eventName: `steering common limit ${stamp} UTC`,
          targets: [...vens],
          intervals: target.map((slot) => ({
            start: slot.start,
            end: slot.end,
            values: { [IMPORT_LIMIT]: roundUp(Math.max(0, ...drafts.map((d) => d.highest(slot.start)))) },
          })),
        },
      },
    ],
  };
}

/** The fleet's lowest reachable power per hour start: the sum over the VENs, when every one is known. */
export function fleetLowestKw(hours: FlexibilityHour[] | undefined): Map<string, number> {
  const out = new Map<string, number>();
  for (const h of hours ?? []) {
    if (h.vens.length === 0 || h.vens.some((v) => v.lowestKw === null)) continue;
    out.set(h.start, h.vens.reduce((sum, v) => sum + (v.lowestKw ?? 0), 0));
  }
  return out;
}
