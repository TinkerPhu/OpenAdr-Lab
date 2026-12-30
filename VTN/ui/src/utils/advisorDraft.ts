/**
 * The advisor's starting event (openspec `fleet-steering-page` D6): the tariff the steered VENs
 * are on now, held hour by hour over the target, as a non-repeating draft the page publishes with
 * `toEventInput`. The advisor then only rewrites its numbers, so the event goes out with the
 * contract the editor writes and nothing on the BFF side builds one.
 */
import type { FleetSignals, TargetSlot, VtnEvent } from "../api/types";
import { heldValue, tariffGroups } from "./fleetTariff";
import { TARIFF_KIND } from "./signalKinds";
import type { SignalDraft } from "./signalDraft";
import type { SignalRegistry } from "./signalRegistry";
import { localStamp } from "@lab/ui/localTime";

export type AdvisorDraft =
  | { ok: true; draft: SignalDraft; fromTariff: string; mixed: boolean }
  | { ok: false; reason: string };

/**
 * The draft over `target` for `vens` (empty: every VEN), from the tariff of the group the first
 * steered VEN is on (the largest group when every VEN is steered). `mixed` says the steered VENs
 * are on more than one tariff, so the page can warn that the others start from this one.
 *
 * Where the VTN announces no tariff to them, it starts from `assumed`, the tariff the VENs plan
 * with (`useAssumedTariffs`, from their plans): that is the price they react to, so it is the
 * neutral first round. A repeating tariff that stopped (GB-79) is the usual case.
 */
export function advisorDraft({
  target,
  vens,
  signals,
  events,
  registry,
  nowMs,
  fallbackProgramID,
  assumed,
}: {
  target: TargetSlot[];
  vens: string[];
  signals: FleetSignals | undefined;
  /** What the VENs plan with, from their plans: the start where nothing is announced. */
  assumed?: FleetSignals;
  events: VtnEvent[];
  registry: SignalRegistry;
  nowMs: number;
  fallbackProgramID: string;
}): AdvisorDraft {
  if (target.length === 0) return { ok: false, reason: "There is no target to steer to." };
  const steered = (g: { vens: string[] }) => vens.length === 0 || g.vens.some((v) => vens.includes(v));
  const pick = (s: FleetSignals | undefined) => {
    const { groups } = tariffGroups(s, nowMs);
    const touched = groups.filter(steered);
    const group = vens.length === 0 ? groups[0] : groups.find((g) => g.vens.includes(vens[0])) ?? touched[0];
    return { group, touched };
  };
  const announced = pick(signals);
  const { group, touched } = announced.group ? announced : pick(assumed);
  if (!group) {
    return {
      ok: false,
      reason: "No tariff to start from: none is announced to the steered VENs and their plans are not read yet.",
    };
  }

  const [importType, exportType] = TARIFF_KIND.types;
  const of = (t: string) => group.bands.filter((b) => b.payloadType === t);
  const hasExport = of(exportType).length > 0 && exportType in registry;
  const types = hasExport ? [importType, exportType] : [importType];
  const intervals = target.map((slot) => {
    const at = Date.parse(slot.start);
    return {
      start: slot.start,
      end: slot.end,
      values: Object.fromEntries(types.map((t) => [t, heldValue(of(t), at, TARIFF_KIND)])),
    };
  });
  const missing = intervals.find((r) => r.values[importType] === null);
  if (missing) {
    return { ok: false, reason: `No import price is in force at ${missing.start} to start from.` };
  }
  const source = events.find((e) => e.id === of(importType)[0]?.eventID);
  return {
    ok: true,
    fromTariff: announced.group ? group.label : `the tariff the VENs plan with (${group.label}; none is announced)`,
    mixed: touched.length > 1,
    draft: {
      programID: source?.programID ?? fallbackProgramID,
      eventName: `steering ${localStamp(nowMs)}`,
      targets: [...vens],
      types,
      recurrence: { kind: "once" },
      intervals,
    },
  };
}
