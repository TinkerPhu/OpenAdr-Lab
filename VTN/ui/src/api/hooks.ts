import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useBffContext } from "./bffContext";
import type { AdvisorStart, EventInput, PlanChange, ProgramInput, TargetShape, TargetSlot } from "./types";
import { debugLog } from "@lab/ui/debugLog";
import { buildSignalRegistry } from "../utils/signalRegistry";

export function useHealth() {
  const { api } = useBffContext();
  debugLog("[VTN-UI] useHealth hook called");
  return useQuery({
    queryKey: ["health"],
    queryFn: () => { debugLog("[VTN-UI] useHealth queryFn firing"); return api.health(); },
    refetchInterval: 10_000,
  });
}

/**
 * The fleet's live state. Refetched on roughly the publish cadence — faster
 * would show the same message twice, slower would make a dashboard lag the
 * thing it is watching.
 */
export function useFleetPower() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "power"],
    queryFn: () => api.fleetPower(),
    refetchInterval: 5_000,
  });
}

/**
 * The fleet's last `minutes` of stored telemetry.
 *
 * `from` is derived once per query rather than per render, so the window does
 * not shift under the chart between refetches.
 */
export function useFleetHistory(minutes: number, stepSeconds: number) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "history", minutes, stepSeconds],
    queryFn: () =>
      api.fleetHistory(new Date(Date.now() - minutes * 60_000).toISOString(), stepSeconds),
    refetchInterval: 30_000,
  });
}

/**
 * The reaction chain for one event. Idle until an event is actually named --
 * "no event selected" is not a query with an empty answer.
 */
export function useFleetReactions(eventId: string) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "reactions", eventId],
    queryFn: () => api.fleetReactions(eventId),
    enabled: eventId.trim().length > 0,
  });
}

/** One VEN's adopted plan, fetched only while its row is open. */
export function useVenPlan(venName: string, open: boolean) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "vens", venName, "plan"],
    queryFn: () => api.venPlan(venName),
    enabled: open,
    refetchInterval: 60_000,
  });
}

/** Command one VEN's objective (`objective: null` releases it). */
export function useSetVenObjective() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ venName, objective }: { venName: string; objective: string | null }) =>
      api.setVenObjective(venName, objective),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["fleet", "power"] }),
  });
}

/** Command the fleet's objective, or a group's (`vens`); `null` releases them. */
export function useSetFleetObjective() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ objective, vens = [] }: { objective: string | null; vens?: string[] }) =>
      api.setFleetObjective(objective, vens),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["fleet", "power"] }),
  });
}

/** The signal bands over the same window the power chart is drawing. */
export function useFleetSignals(minutes: number, aheadMinutes = 0) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "signals", minutes, aheadMinutes],
    queryFn: () =>
      api.fleetSignals(
        new Date(Date.now() - minutes * 60_000).toISOString(),
        // Without `to` the BFF stops at now; a tariff workbench also wants what is announced ahead.
        aheadMinutes > 0 ? new Date(Date.now() + aheadMinutes * 60_000).toISOString() : undefined,
      ),
    refetchInterval: 30_000,
  });
}

/**
 * The tariff the VENs plan with over the next `aheadMinutes`, from their plans: what they assume
 * where the VTN announced nothing. Nothing is asked for while `aheadMinutes` is 0.
 */
export function useAssumedTariffs(aheadMinutes: number) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "assumed-tariffs", aheadMinutes],
    queryFn: () =>
      api.assumedTariffs(
        new Date().toISOString(),
        new Date(Date.now() + aheadMinutes * 60_000).toISOString(),
      ),
    enabled: aheadMinutes > 0,
    refetchInterval: 30_000,
    // A 503 means the plan store is not connected; the chart then shows the announced tariff only.
    retry: false,
  });
}

/** An event's declared intervals, timed but not repeated: what the workbench loads into a draft. */
export function useEventPattern() {
  const { api } = useBffContext();
  return useMutation({ mutationFn: (event: unknown) => api.eventPattern(event) });
}

/** A draft event as receivers expand it. Disabled while there is no valid draft to send. */
export function useSignalPreview(event: unknown | null, fromIso: string, toIso: string) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["signals", "preview", JSON.stringify(event), fromIso, toIso],
    queryFn: () => api.signalPreview(event, fromIso, toIso),
    enabled: event !== null,
    // The previous preview stays on screen while the next one is computed.
    placeholderData: (previous) => previous,
  });
}

/**
 * What the fleet planned to import and export. With `atIso` it is the plan current at that instant
 * (a past plan does not change, so it is not polled); without, it is now and follows the fleet.
 * `enabled` false asks nothing (an instant that is not known yet).
 */
export function useFleetPlan(atIso?: string, enabled = true, change?: PlanChange) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "plan", atIso ?? "now", change ?? null],
    queryFn: () => api.fleetPlan(atIso, change),
    enabled,
    refetchInterval: atIso ? false : 30_000,
    // A 503 means the store is not connected; the card says so, so do not hammer it.
    retry: false,
  });
}

/** What one published signal did, polled while the VENs replan (`GET /api/steering/effect`). */
export function useSignalEffect(eventId: string, since: string) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["steering", "effect", eventId, since],
    queryFn: () => api.signalEffect(eventId, since),
    refetchInterval: 30_000,
    retry: false,
  });
}

/**
 * What the fleet delivered to its owners over a closed window. A window in the past does not
 * change, so it is not polled; the caller cuts windows on a grid so the key moves only then.
 */
export function useFleetService(fromIso: string, toIso: string, enabled = true) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "service", fromIso, toIso],
    queryFn: () => api.fleetService(fromIso, toIso),
    enabled,
    refetchInterval: false,
    // A 503 means the store is not connected; the card says so, so do not hammer it.
    retry: false,
  });
}

/** The signal types the workbench can edit, with the units the wire profile declares. */
export function useSignalRegistry() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["signals", "registry"],
    queryFn: async () => buildSignalRegistry(await api.signalRegistry()),
    // Compiled into the BFF; it changes only with a deploy.
    staleTime: Infinity,
  });
}

export function usePrograms() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["programs"],
    queryFn: () => api.programs(),
    refetchInterval: 30_000,
  });
}

export function useCreateProgram() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: ProgramInput) => api.createProgram(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["programs"] }),
  });
}

export function useUpdateProgram() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string; input: ProgramInput }) => api.updateProgram(id, input),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["programs"] }),
  });
}

export function useDeleteProgram() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteProgram(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["programs"] }),
  });
}

export function useEvents(active?: boolean) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["events", active ?? "all"],
    queryFn: () => api.events(active),
    refetchInterval: 10_000,
  });
}

export function useCreateEvent() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: EventInput) => api.createEvent(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["events"] }),
  });
}

export function useUpdateEvent() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string; input: EventInput }) => api.updateEvent(id, input),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["events"] }),
  });
}

export function useDeleteEvent() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteEvent(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["events"] }),
  });
}

export function useVens() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["vens"],
    queryFn: () => api.vens(),
    refetchInterval: 15_000,
  });
}

export function useSetVenTags() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, tags }: { id: string; tags: string[] }) => api.setVenTags(id, tags),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["vens"] }),
  });
}

export function useDeleteVen() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteVen(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["vens"] }),
  });
}

export function useReports() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["reports"],
    queryFn: () => api.reports(),
    refetchInterval: 10_000,
  });
}

export function useDeleteReport() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteReport(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["reports"] }),
  });
}

export function useMetrics() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["metrics"],
    queryFn: () => api.metrics(),
    refetchInterval: 10_000,
  });
}

/** The steering target and its gap to the fleet plan over the steered VENs, refreshed as plans arrive. */
/** Each steered VEN's plan and reach per hour: the limits lever's room. */
export function useSteeringFlexibility(vens: string[]) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["steering", "flexibility", vens],
    queryFn: () => api.steeringFlexibility(vens),
    refetchInterval: 60_000,
    retry: false,
  });
}

export function useSteeringGap(vens: string[]) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["steering", "gap", vens],
    queryFn: () => api.steeringGap(vens),
    refetchInterval: 15_000,
    retry: false,
  });
}

/** Save the steering target; on success every steering query is read again. */
export function useSaveSteeringTarget() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ expectedVersion, slots }: { expectedVersion: number; slots: TargetSlot[] }) =>
      api.saveSteeringTarget(expectedVersion, slots),
    onSettled: () => qc.invalidateQueries({ queryKey: ["steering"] }),
  });
}

/** Start the steering target from the fleet plan over the steered VENs. */
export function useSteeringTargetFromPlan() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      expectedVersion,
      hours,
      vens,
      shape,
    }: {
      expectedVersion: number;
      hours: number;
      vens: string[];
      shape: TargetShape;
    }) => api.steeringTargetFromPlan(expectedVersion, hours, vens, shape),
    onSettled: () => qc.invalidateQueries({ queryKey: ["steering"] }),
  });
}

/** The plan's historical error for these VENs, per lead time; it changes by the hour. */
export function usePlanAccuracy(vens: string[]) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["fleet", "plan-accuracy", vens],
    queryFn: () => api.planAccuracy(vens),
    refetchInterval: 15 * 60_000,
    retry: false,
  });
}

/** The advisor run as it stands; read often while a round waits for the fleet. */
export function useSteeringRun() {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["steering", "run"],
    queryFn: () => api.steeringRun(),
    refetchInterval: 5_000,
    retry: false,
  });
}

/** The kept advisor runs, newest first (the run log). */
export function useSteeringRuns(limit = 20) {
  const { api } = useBffContext();
  return useQuery({
    queryKey: ["steering", "runs", limit],
    queryFn: () => api.steeringRuns(limit),
    refetchInterval: 15_000,
    retry: false,
  });
}

/** One advisor action: `/current/accept`, `/current/auto` ({rounds}), `/current/stop`, `/current/undo`. */
export function useSteeringRunAction() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ path, body }: { path: string; body?: unknown }) => api.steeringRunAction(path, body),
    onSettled: () => {
      qc.invalidateQueries({ queryKey: ["steering"] });
      qc.invalidateQueries({ queryKey: ["events"] });
    },
  });
}

/** Publish the advisor's starting event, then start the run on it. */
export function useStartSteeringRun() {
  const { api } = useBffContext();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({
      event,
      limitEvents,
      start,
    }: {
      event: EventInput;
      /** One import-limit event per steered VEN, when the strategy has limits. */
      limitEvents: { ven: string; event: EventInput }[];
      start: Omit<AdvisorStart, "eventId" | "limitEvents">;
    }) => {
      const created = await api.createEvent(event);
      const limits = [];
      for (const l of limitEvents) {
        limits.push({ ven: l.ven, eventId: (await api.createEvent(l.event)).id });
      }
      return api.startSteeringRun({ ...start, eventId: created.id, limitEvents: limits });
    },
    onSettled: () => {
      qc.invalidateQueries({ queryKey: ["steering"] });
      qc.invalidateQueries({ queryKey: ["events"] });
    },
  });
}

