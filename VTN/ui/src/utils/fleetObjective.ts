import type { FleetVenLive, VenObjective } from "../api/types";
import { compareVenNames } from "./venOrder";

/**
 * The objectives a fleet-wide switch may offer: those every VEN that declares its objectives
 * accepts. The BFF refuses a fleet switch any declaring VEN does not accept (all or nothing), so
 * offering anything else would offer a button that always fails.
 */
export function fleetObjectiveChoices(vens: FleetVenLive[]): string[] {
  const declared = vens
    .map((v) => v.objective?.available_objectives)
    .filter((a): a is string[] => Array.isArray(a));
  if (declared.length === 0) return [];
  return declared[0].filter((o) => declared.every((list) => list.includes(o)));
}

/** How many VENs report each objective in force. */
export function objectiveCounts(vens: FleetVenLive[]): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const v of vens) {
    const name = v.objective?.objective;
    if (name) counts[name] = (counts[name] ?? 0) + 1;
  }
  return counts;
}

/** Objective changes this close together are one switch: the BFF moves a fleet one VEN at a time. */
const SWITCH_GAP_MS = 10 * 60_000;

/** The newest objective switch: when it began, the VENs it moved (in number order), and to what. */
export type ObjectiveSwitch = { at: string; vens: string[]; mix: string };

/**
 * The newest objective switch: the newest run of changes (as the BFF saw them,
 * `objectiveChangedAt`), measured from its first change, so a fleet switch is compared from before
 * its first VEN changed, not from its last.
 */
export function objectiveSwitch(vens: FleetVenLive[]): ObjectiveSwitch | undefined {
  const changes = vens
    .filter((v): v is FleetVenLive & { objectiveChangedAt: string } => typeof v.objectiveChangedAt === "string")
    .sort((a, b) => Date.parse(a.objectiveChangedAt) - Date.parse(b.objectiveChangedAt));
  let run: typeof changes = [];
  let previousMs = -Infinity;
  for (const v of changes) {
    const ms = Date.parse(v.objectiveChangedAt);
    run = ms - previousMs > SWITCH_GAP_MS ? [v] : [...run, v];
    previousMs = ms;
  }
  if (run.length === 0) return undefined;
  return {
    at: run[0].objectiveChangedAt,
    vens: run.map((v) => v.venName).sort(compareVenNames),
    mix: objectiveMix(objectiveCounts(run)),
  };
}

/** When the newest objective switch began (`objectiveSwitch`). */
export function latestObjectiveSwitch(vens: FleetVenLive[]): string | undefined {
  return objectiveSwitch(vens)?.at;
}

/** "opportunistic 3 · min_cost 2": the objectives behind a fleet view, most VENs first. */
export function objectiveMix(objectives: Record<string, number>): string {
  return Object.entries(objectives)
    .sort(([a, na], [b, nb]) => nb - na || a.localeCompare(b))
    .map(([name, n]) => `${name} ${n}`)
    .join(" · ");
}

/** Who set the objective in force, in the words the VEN UI uses. */
const SOURCE_LABEL: Record<VenObjective["source"], string> = {
  profile: "profile",
  ven_ui: "VEN UI",
  fleet: "fleet",
};

export function sourceLabel(source: VenObjective["source"]): string {
  return SOURCE_LABEL[source] ?? source;
}
