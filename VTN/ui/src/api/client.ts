import type { EventInput, FleetHistory, FleetLive, FleetPlan, FleetService, AdvisorRun, AdvisorRunSummary, AdvisorStart, FlexibilityHour, SignalEffect, PlanAccuracy, PlanChange, SteeringGapResponse, SteeringTarget, TargetShape, TargetSlot, FleetReactions, FleetSignals, HealthStatus, PatternInterval, Program, ProgramInput, Report, SignalPreview, Ven, VenPlan, VtnEvent, WireSignalFacts } from "./types";
import { debugLog } from "@lab/ui/debugLog";

let reqCounter = 0;
function requestId(): string {
  return `${Date.now()}-${++reqCounter}-${Math.random().toString(36).slice(2, 8)}`;
}

export class BffApi {
  constructor(public baseUrl: string = "") {}

  private url(path: string) {
    return `${this.baseUrl.replace(/\/$/, "")}${path}`;
  }

  private async jsonReq(method: string, path: string, body?: unknown): Promise<Response> {
    const url = this.url(path);
    debugLog(`[BFF] ${method} ${url}`);
    const opts: RequestInit = {
      method,
      headers: {
        "Content-Type": "application/json",
        "X-Request-ID": requestId(),
      },
    };
    if (body !== undefined) opts.body = JSON.stringify(body);
    try {
      const r = await fetch(url, opts);
      debugLog(`[BFF] ${method} ${url} → ${r.status}`);
      return r;
    } catch (err) {
      console.error(`[BFF] ${method} ${url} → network error:`, err);
      throw err;
    }
  }

  private async getReq(path: string): Promise<Response> {
    const url = this.url(path);
    debugLog(`[BFF] GET ${url}`);
    try {
      const r = await fetch(url, {
        headers: { "X-Request-ID": requestId() },
      });
      debugLog(`[BFF] GET ${url} → ${r.status}`);
      return r;
    } catch (err) {
      console.error(`[BFF] GET ${url} → network error:`, err);
      throw err;
    }
  }

  async health(): Promise<HealthStatus> {
    const r = await this.getReq("/api/health");
    if (!r.ok) throw new Error(`health ${r.status}`);
    return r.json();
  }

  /** The fleet's latest reading per VEN. */
  async fleetPower(): Promise<FleetLive> {
    const r = await this.getReq("/api/fleet/power");
    if (!r.ok) throw new Error(`fleet power ${r.status}`);
    return r.json();
  }

  /** The plan a VEN adopted last, as it published it. */
  async venPlan(venName: string): Promise<VenPlan> {
    const r = await this.getReq(`/api/fleet/vens/${encodeURIComponent(venName)}/plan`);
    if (!r.ok) throw new Error(`VEN plan ${r.status}`);
    return r.json();
  }

  /** Command one VEN's objective; `null` releases the fleet's command. */
  async setVenObjective(venName: string, objective: string | null): Promise<void> {
    const r = await this.jsonReq("PUT", `/api/fleet/vens/${encodeURIComponent(venName)}/objective`, { objective });
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error ?? `objective ${r.status}`);
  }

  /** Command every VEN, or the listed group, one at a time; `null` releases them. */
  async setFleetObjective(objective: string | null, vens: string[] = []): Promise<void> {
    const r = await this.jsonReq("PUT", "/api/fleet/objective", vens.length > 0 ? { objective, vens } : { objective });
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error ?? `fleet objective ${r.status}`);
  }

  /** The fleet's stored telemetry over a window. */
  async fleetHistory(fromIso: string, stepSeconds: number): Promise<FleetHistory> {
    const r = await this.getReq(
      `/api/fleet/power?from=${encodeURIComponent(fromIso)}&stepSeconds=${stepSeconds}`,
    );
    if (!r.ok) throw new Error(`fleet history ${r.status}`);
    return r.json();
  }

  /** Who saw one event, and what their power did around it. */
  async fleetReactions(eventId: string): Promise<FleetReactions> {
    const r = await this.getReq(`/api/fleet/reactions?eventID=${encodeURIComponent(eventId)}`);
    if (!r.ok) throw new Error(`fleet reactions ${r.status}`);
    return r.json();
  }

  /** What each VEN was being told over a window. */
  async fleetSignals(fromIso: string, toIso?: string): Promise<FleetSignals> {
    const to = toIso ? `&to=${encodeURIComponent(toIso)}` : "";
    const r = await this.getReq(`/api/fleet/signals?from=${encodeURIComponent(fromIso)}${to}`);
    if (!r.ok) throw new Error(`fleet signals ${r.status}`);
    return r.json();
  }

  /**
   * The tariff each VEN plans with over `[fromIso, toIso)`, from the plan it last adopted, as
   * price bands shaped like `fleetSignals` (event name "assumed by the VEN").
   */
  async assumedTariffs(fromIso: string, toIso: string): Promise<FleetSignals> {
    const q = new URLSearchParams({ from: fromIso, to: toIso });
    const r = await this.getReq(`/api/fleet/assumed-tariffs?${q.toString()}`);
    if (!r.ok) throw new Error(`assumed tariffs ${r.status}`);
    return r.json();
  }

  /**
   * What the fleet planned to import and export as of `atIso` (now when omitted). With `change`,
   * the answer also says how far the targeted VENs are through replanning on it.
   */
  async fleetPlan(atIso?: string, change?: PlanChange): Promise<FleetPlan> {
    const q = new URLSearchParams();
    if (atIso) q.set("at", atIso);
    if (change) {
      q.set("since", change.since);
      if (change.eventId) q.set("eventID", change.eventId);
      if (change.vens.length > 0) q.set("vens", change.vens.join(","));
    }
    const qs = q.toString();
    const r = await this.getReq(`/api/fleet/plan${qs ? `?${qs}` : ""}`);
    if (!r.ok) throw new Error(`fleet plan ${r.status}`);
    return r.json();
  }

  /** What the fleet delivered to its owners over a window (unserved energy, carry-over). */
  async fleetService(fromIso: string, toIso: string): Promise<FleetService> {
    const r = await this.getReq(
      `/api/fleet/service?from=${encodeURIComponent(fromIso)}&to=${encodeURIComponent(toIso)}`,
    );
    if (!r.ok) throw new Error(`fleet service ${r.status}`);
    return r.json();
  }

  async signalRegistry(): Promise<WireSignalFacts[]> {
    const r = await this.getReq("/api/signals/registry");
    if (!r.ok) throw new Error(`signal registry ${r.status}`);
    return r.json();
  }

  /** The event's declared intervals, timed by the shared rule and not repeated. */
  async eventPattern(event: unknown): Promise<PatternInterval[]> {
    const r = await this.jsonReq("POST", "/api/signals/preview", { event, pattern: true });
    if (!r.ok) throw new Error(`event pattern ${r.status}`);
    return (await r.json()).pattern;
  }

  /** A draft event expanded the way receivers expand it, over [from, to). */
  async signalPreview(event: unknown, fromIso: string, toIso: string): Promise<SignalPreview> {
    const r = await this.jsonReq("POST", "/api/signals/preview", { event, from: fromIso, to: toIso });
    if (!r.ok) throw new Error(`signal preview ${r.status}`);
    return r.json();
  }

  async programs(): Promise<Program[]> {
    const r = await this.getReq("/api/programs");
    if (!r.ok) throw new Error(`programs ${r.status}`);
    return r.json();
  }

  async createProgram(input: ProgramInput): Promise<Program> {
    const r = await this.jsonReq("POST", "/api/programs", input);
    if (!r.ok) throw new Error(`createProgram ${r.status}`);
    return r.json();
  }

  async updateProgram(id: string, input: ProgramInput): Promise<Program> {
    const r = await this.jsonReq("PUT", `/api/programs/${id}`, input);
    if (!r.ok) throw new Error(`updateProgram ${r.status}`);
    return r.json();
  }

  async deleteProgram(id: string): Promise<void> {
    const r = await this.jsonReq("DELETE", `/api/programs/${id}`);
    if (!r.ok) throw new Error(`deleteProgram ${r.status}`);
  }

  async events(active?: boolean): Promise<VtnEvent[]> {
    const path = active === undefined ? "/api/events" : `/api/events?active=${active}`;
    const r = await this.getReq(path);
    if (!r.ok) throw new Error(`events ${r.status}`);
    return r.json();
  }

  async createEvent(input: EventInput): Promise<VtnEvent> {
    const r = await this.jsonReq("POST", "/api/events", input);
    if (!r.ok) throw new Error(`createEvent ${r.status}`);
    return r.json();
  }

  async updateEvent(id: string, input: EventInput): Promise<VtnEvent> {
    const r = await this.jsonReq("PUT", `/api/events/${id}`, input);
    if (!r.ok) throw new Error(`updateEvent ${r.status}`);
    return r.json();
  }

  async deleteEvent(id: string): Promise<void> {
    const r = await this.jsonReq("DELETE", `/api/events/${id}`);
    if (!r.ok) throw new Error(`deleteEvent ${r.status}`);
  }

  async vens(): Promise<Ven[]> {
    const r = await this.getReq("/api/vens");
    if (!r.ok) throw new Error(`vens ${r.status}`);
    return r.json();
  }

  /** Replace a VEN's tags, the groups it is steered in (`PUT /api/vens/:id/tags`). */
  async setVenTags(id: string, tags: string[]): Promise<void> {
    const r = await this.jsonReq("PUT", `/api/vens/${encodeURIComponent(id)}/tags`, { tags });
    if (!r.ok) {
      const body = await r.json().catch(() => ({}));
      throw new Error(body.error ?? `setVenTags ${r.status}`);
    }
  }

  async deleteVen(id: string): Promise<void> {
    const r = await this.jsonReq("DELETE", `/api/vens/${id}`);
    if (!r.ok) throw new Error(`deleteVen ${r.status}`);
  }

  async reports(): Promise<Report[]> {
    const r = await this.getReq("/api/reports");
    if (!r.ok) throw new Error(`reports ${r.status}`);
    return r.json();
  }

  async deleteReport(id: string): Promise<void> {
    const r = await this.jsonReq("DELETE", `/api/reports/${id}`);
    if (!r.ok) throw new Error(`deleteReport ${r.status}`);
  }

  async metrics(): Promise<string> {
    const r = await this.getReq("/api/metrics");
    if (!r.ok) throw new Error(`metrics ${r.status}`);
    return r.text();
  }

  /** The steering target the BFF keeps. */
  async steeringTarget(): Promise<SteeringTarget> {
    const r = await this.getReq("/api/steering/target");
    if (!r.ok) throw new Error(`steering target ${r.status}`);
    return r.json();
  }

  /** Save the target over the version it was edited from; a 409 means another save came first. */
  async saveSteeringTarget(expectedVersion: number, slots: TargetSlot[]): Promise<SteeringTarget> {
    const r = await this.jsonReq("PUT", "/api/steering/target", { expectedVersion, slots });
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error ?? `steering target ${r.status}`);
    return r.json();
  }

  /** A new target that starts as the fleet plan over the steered VENs. */
  async steeringTargetFromPlan(
    expectedVersion: number,
    hours: number,
    vens: string[],
    shape: TargetShape = { kind: "plan" },
  ): Promise<SteeringTarget> {
    const r = await this.jsonReq("POST", "/api/steering/target/from-plan", { expectedVersion, hours, vens, shape });
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error ?? `steering target ${r.status}`);
    return r.json();
  }

  /** The target against the fleet plan over the steered VENs (empty: every VEN). */
  async steeringGap(vens: string[]): Promise<SteeringGapResponse> {
    const q = vens.length > 0 ? `?vens=${encodeURIComponent(vens.join(","))}` : "";
    const r = await this.getReq(`/api/steering/gap${q}`);
    if (!r.ok) throw new Error(`steering gap ${r.status}`);
    return r.json();
  }

  /** How far the summed plan of these VENs (empty: every VEN) has been from what they did. */
  async planAccuracy(vens: string[]): Promise<PlanAccuracy> {
    const q = vens.length > 0 ? `?vens=${encodeURIComponent(vens.join(","))}` : "";
    const r = await this.getReq(`/api/fleet/plan-accuracy${q}`);
    if (!r.ok) throw new Error(`plan accuracy ${r.status}`);
    return r.json();
  }

  /** The newest advisor run (or null) and whether a round is running. */
  async steeringRun(): Promise<{ run: AdvisorRun | null; busy: boolean }> {
    const r = await this.getReq("/api/steering/runs/current");
    if (!r.ok) throw new Error(`steering run ${r.status}`);
    return r.json();
  }

  /** Start, accept, run N rounds, stop or undo; the BFF's refusal comes back as the error. */
  async steeringRunAction(path: string, body?: unknown): Promise<unknown> {
    const r = await this.jsonReq("POST", `/api/steering/runs${path}`, body ?? {});
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error ?? `steering run ${r.status}`);
    return r.json();
  }

  async startSteeringRun(start: AdvisorStart): Promise<AdvisorRun> {
    return (await this.steeringRunAction("", start)) as AdvisorRun;
  }

  /** The kept advisor runs, newest first. */
  async signalEffect(eventId: string, since: string): Promise<SignalEffect> {
    const q = `?eventID=${encodeURIComponent(eventId)}&since=${encodeURIComponent(since)}`;
    const r = await this.getReq(`/api/steering/effect${q}`);
    if (!r.ok) throw new Error(`signal effect ${r.status}`);
    return r.json();
  }

  async steeringFlexibility(vens: string[]): Promise<{ hours: FlexibilityHour[] }> {
    const q = vens.length > 0 ? `?vens=${encodeURIComponent(vens.join(","))}` : "";
    const r = await this.getReq(`/api/steering/flexibility${q}`);
    if (!r.ok) throw new Error(`steering flexibility ${r.status}`);
    return r.json();
  }

  async steeringRuns(limit = 20): Promise<AdvisorRunSummary[]> {
    const r = await this.getReq(`/api/steering/runs?limit=${limit}`);
    if (!r.ok) throw new Error(`steering runs ${r.status}`);
    return r.json();
  }

  /** Where one run's CSV is downloaded from. */
  steeringRunCsvUrl(id: number): string {
    return this.url(`/api/steering/runs/${id}/csv`);
  }
}
