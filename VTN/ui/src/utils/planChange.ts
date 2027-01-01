import type { FleetVenLive, PlanChange, VtnEvent } from "../api/types";
import { objectiveSwitch } from "./fleetObjective";

/**
 * A change the Steering page can show the effect of (`PlanChange`, named for its picker): a
 * published event, or the newest objective switch. Both are compared the same way: the plan just
 * before `since` against the plan now, with a progress bar over the VENs it reached (`vens`). Only
 * an event has an `eventId`: its VENs count once they replanned after seeing it, a switch's once
 * they replanned after it began.
 */
export type NamedPlanChange = PlanChange & {
  /** The picker's value: the event's id, or "objective-switch". */
  key: string;
  name: string;
};

export const OBJECTIVE_SWITCH_KEY = "objective-switch";

/** Every dated event on the VTN and the newest objective switch, newest first. */
export function planChanges(events: VtnEvent[], vens: FleetVenLive[]): NamedPlanChange[] {
  const published: NamedPlanChange[] = events
    .filter((e): e is VtnEvent & { id: string; createdDateTime: string } => !!e.id && !!e.createdDateTime)
    .map((e) => ({
      key: e.id,
      name: e.eventName ?? e.id,
      since: e.createdDateTime,
      eventId: e.id,
      vens: e.targets ?? [],
    }));
  const switched = objectiveSwitch(vens);
  const all = switched
    ? [
        ...published,
        { key: OBJECTIVE_SWITCH_KEY, name: `objective switch: ${switched.mix}`, since: switched.at, vens: switched.vens },
      ]
    : published;
  return all.sort((a, b) => Date.parse(b.since) - Date.parse(a.since));
}
