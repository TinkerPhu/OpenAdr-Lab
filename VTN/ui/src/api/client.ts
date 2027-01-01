import type { EventInput, PublishedPattern, ReplacedEvent, SavedDraft, SteeringPublish, SteeringPublished, FleetHistory, FleetLive, FleetPlan, FleetService, SignalEffect, PlanAccuracy, PlanChange, FleetReactions, FleetSignals, HealthStatus, Program, ProgramInput, Report, SignalPreview, Ven, VenPlan, VtnEvent, WireSignalFacts } from "./types";
import { debugLog } from "@lab/ui/debugLog";

let reqCounter = 0;
function requestId(): string {
  return `${Date.now()}-${++reqCounter}-${Math.random().toString(36).slice(2, 8)}`;
}

/** A change's query parameters, the same for the fleet plan and the effect routes. */
function setChange(q: URLSearchParams, change: PlanChange) {
  q.set("since", change.since);
  if (change.eventId) q.set("eventID", change.eventId);
  if (change.vens.length > 0) q.set("vens", change.vens.join(","));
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
   * The prices and limits each VEN planned with over `[fromIso, toIso)`, from the plan it had
   * adopted at `atIso` (now when omitted), as bands shaped like `fleetSignals` (event name
   * "assumed by the VEN").
   */
  async plannedSignals(fromIso: string, toIso: string, atIso?: string): Promise<FleetSignals> {
    const q = new URLSearchParams({ from: fromIso, to: toIso, ...(atIso ? { at: atIso } : {}) });
    const r = await this.getReq(`/api/fleet/planned-signals?${q.toString()}`);
    if (!r.ok) throw new Error(`planned signals ${r.status}`);
    return r.json();
  }

  /**
   * What the fleet planned to import and export as of `atIso` (now when omitted). With `change`,
   * the answer also says how far the targeted VENs are through replanning on it.
   */
  async fleetPlan(atIso?: string, change?: PlanChange): Promise<FleetPlan> {
    const q = new URLSearchParams();
    if (atIso) q.set("at", atIso);
    if (change) setChange(q, change);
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

  /** How far the summed plan of these VENs (empty: every VEN) has been from what they did. */
  async planAccuracy(vens: string[]): Promise<PlanAccuracy> {
    const q = vens.length > 0 ? `?vens=${encodeURIComponent(vens.join(","))}` : "";
    const r = await this.getReq(`/api/fleet/plan-accuracy${q}`);
    if (!r.ok) throw new Error(`plan accuracy ${r.status}`);
    return r.json();
  }

  /** The events a publish of `payloadTypes` to `vens` (empty: the whole fleet) would remove. */
  async steeringReplaced(payloadTypes: string[], vens: string[]): Promise<ReplacedEvent[]> {
    const v = vens.length > 0 ? `&vens=${encodeURIComponent(vens.join(","))}` : "";
    const r = await this.getReq(`/api/steering/replaced?types=${encodeURIComponent(payloadTypes.join(","))}${v}`);
    if (!r.ok) throw new Error(`replaced events ${r.status}`);
    return (await r.json()).replaced;
  }

  /** Publishes the editor's pattern, replacing the active events of its kind for those VENs. */
  async steeringPublish(body: SteeringPublish): Promise<SteeringPublished> {
    const r = await this.jsonReq("POST", "/api/steering/publish", body);
    if (!r.ok) throw new Error(`publish ${r.status}`);
    return r.json();
  }

  async steeringDrafts(kind: string): Promise<SavedDraft[]> {
    const r = await this.getReq(`/api/steering/drafts?kind=${encodeURIComponent(kind)}`);
    if (!r.ok) throw new Error(`drafts ${r.status}`);
    return (await r.json()).drafts;
  }

  /** Saves a draft; with `publishedId` (the draft is that published pattern, unedited) its tile is named too. */
  async saveSteeringDraft(kind: string, name: string, draft: unknown, publishedId?: number): Promise<void> {
    const r = await this.jsonReq("PUT", "/api/steering/drafts", { kind, name, draft, publishedId });
    if (!r.ok) throw new Error(`save draft ${r.status}`);
  }

  async deleteSteeringDraft(kind: string, name: string): Promise<void> {
    const q = `?kind=${encodeURIComponent(kind)}&name=${encodeURIComponent(name)}`;
    const r = await this.jsonReq("DELETE", `/api/steering/drafts${q}`);
    if (!r.ok) throw new Error(`delete draft ${r.status}`);
  }

  async steeringPublished(kind: string): Promise<PublishedPattern[]> {
    const r = await this.getReq(`/api/steering/published?kind=${encodeURIComponent(kind)}`);
    if (!r.ok) throw new Error(`published ${r.status}`);
    return (await r.json()).published;
  }

  async signalEffect(change: PlanChange): Promise<SignalEffect> {
    const params = new URLSearchParams();
    setChange(params, change);
    const q = `?${params}`;
    const r = await this.getReq(`/api/steering/effect${q}`);
    if (!r.ok) throw new Error(`signal effect ${r.status}`);
    return r.json();
  }
}
