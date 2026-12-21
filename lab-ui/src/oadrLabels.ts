/**
 * How OpenADR objects are named on screen, in both UIs (R-155): by their name
 * field, or by their id when the VTN gave them no name.
 */

export type ProgramNaming = { id: string; programName?: string | null };
export type EventNaming = { id: string; eventName?: string | null };

export function programLabel(program: ProgramNaming): string {
  return program.programName ?? program.id;
}

/** Program id -> label, for rows (events, reports) that carry only a `programID`. */
export function programNames(programs: ProgramNaming[]): Map<string, string> {
  return new Map(programs.map((p) => [p.id, programLabel(p)]));
}

export function eventLabel(event: EventNaming): string {
  return event.eventName ?? event.id;
}
