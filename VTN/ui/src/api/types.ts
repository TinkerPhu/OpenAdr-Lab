export type RecorderStatus = {
  enabled: boolean;
  connected: boolean;
  lastPollAt: string | null;
  lastSuccessAt: string | null;
  consecutiveFailures: number;
  lastError: string | null;
};

/**
 * The live fleet feed (fleet-monitor phase 0 §7).
 *
 * `enabled` and `connected` are deliberately separate: a deployment without a
 * broker is a configuration, a configured broker that cannot be reached is a
 * fault, and one boolean cannot tell them apart.
 *
 * `vensKnown` counts every VEN that has ever spoken; `vensOnline` excludes the
 * ones whose last-will has fired. A VEN that died is still known, so the two
 * numbers together say what the feed is worth.
 */
export type FleetStatus = {
  enabled: boolean;
  connected: boolean;
  lastMessageAt: string | null;
  lastError: string | null;
  vensKnown: number;
  vensOnline: number;
};

/**
 * One VEN's latest telemetry, as the BFF last received it.
 *
 * `netPowerKw` is signed — import positive, export negative — and is `null`
 * when that VEN has not said. Null is not zero: a fleet total that treated
 * silence as "drawing nothing" would be wrong in the way hardest to notice.
 */
export type FleetVenLive = {
  venName: string;
  netPowerKw: number | null;
  state: string | null;
  receivedAt: string;
  /** The VEN's own `objective` leaf (its `GET /plan/objective` body), passed through. */
  objective?: VenObjective | null;
  /** The fleet's command for this VEN, as the broker holds it; null once released. */
  command?: ObjectiveCommand | null;
  /** A command is in force that the VEN does not report applied yet. */
  commandPending?: boolean;
  /** When the BFF saw this VEN's objective last change (not set by the first one seen). */
  objectiveChangedAt?: string | null;
};

/** What a VEN says about its objective (VEN `ObjectiveSetting`, wire names kept). */
export type VenObjective = {
  objective: string;
  source: "profile" | "ven_ui" | "fleet";
  set_at: string | null;
  profile_objective: string;
  available_objectives: string[];
};

/** The body of a VEN's `command/objective` leaf. */
export type ObjectiveCommand = { objective: string; requested_at: string };

/** The part of a VEN's adopted plan the drill-down draws: its `plan` leaf (VEN
 *  `telemetry_port::plan_body`, wire names kept), as the BFF stored it. */
export type VenPlan = {
  objective: string;
  solve_status: string;
  slots: {
    start: string;
    end: string;
    net_import_kw: number;
    net_export_kw: number;
    planned_kw_by_asset: Record<string, number>;
  }[];
};

export type FleetLive = {
  source: "live";
  vens: FleetVenLive[];
  fleet: {
    netPowerKw: number;
    contributingVens: number;
    knownVens: number;
  };
};

export type FleetSample = { ts: string; netPowerKw: number };

/**
 * A window of stored telemetry. `source` says which table answered: `raw` is
 * the published cadence, `rollup` is 1-minute means once the raw rows have
 * aged out. Both are true and they are not the same resolution.
 */
export type FleetHistory = {
  source: "raw" | "rollup";
  from: string;
  to: string;
  stepSeconds: number;
  vens: { venName: string; samples: FleetSample[] }[];
  fleet: (FleetSample & { contributingVens: number })[];
};

/**
 * One VEN's part of an event's reaction chain (§6.3).
 *
 * There is deliberately no "reacted" flag: the numbers are reported and the
 * judgement is the reader's. A threshold decided here would be a second
 * opinion about a site's own behaviour, and wrong differently for every asset
 * mix in the fleet.
 */
export type VenReaction = {
  venName: string;
  seenAt: string;
  seenReceivedAt: string;
  modificationDateTime: string | null;
  replannedAt: string | null;
  /** True when the VEN's own PlanCycle named this event; false when the time
   *  window inferred it. An operator judging whether an event worked needs to
   *  know which of the two they are looking at. */
  replanAttributed: boolean;
  powerBeforeKw: number | null;
  powerAfterKw: number | null;
  deltaKw: number | null;
};

export type FleetReactions = {
  eventID: string;
  vensSeen: number;
  vens: VenReaction[];
};

/**
 * One interval of one event, as it applied to one VEN.
 *
 * `payloadType` is spelled as OpenADR spells it, so a reader can grep from a
 * chart label straight to the wire (`dto`). `value` is null for payload types
 * that carry no number — never 0, which would be a claim about the signal.
 */
export type SignalBand = {
  from: string;
  to: string;
  eventID: string;
  eventName: string | null;
  payloadType: string;
  value: number | null;
  /**
   * Who said what unit `value` is in: the event, its program, or nobody (`PROFILE_DEFAULT`:
   * the lab profile's default was assumed). Null when the type has no unit to declare.
   */
  unitsDeclaredBy?: "EVENT" | "PROGRAM" | "PROFILE_DEFAULT" | null;
  /** Why `value` was not read: the payload declares a unit the profile does not read, so a
   *  VEN drops it too. Null otherwise. */
  refused?: string | null;
};

export type FleetSignals = {
  from: string;
  to: string;
  vens: { venName: string; bands: SignalBand[] }[];
  /** Events the BFF could not read. Surfaced because fewer bands than expected
   *  should not be indistinguishable from a quiet grid. */
  rejectedEvents: number;
  /** Repeating events that receivers unroll only up to `endedAt` inside the window: they read at
   *  most 2000 intervals ahead of the window start (their now), though the duration runs on. */
  repetitionsEnded?: { eventID: string; eventName: string | null; endedAt: string; payloadTypes: string[] }[];
};

export type HealthStatus = {
  time: string;
  bff: { ok: boolean; version: string };
  vtn: { reachable: boolean; authOk: boolean };
  recorder: RecorderStatus;
  fleet: FleetStatus;
};

/**
 * OpenADR 3.1 targets: a flat list of target strings, replacing 3.0's
 * `{type, values}` entries. Non-optional on the wire and defaulting to `[]`,
 * where an empty list means "visible to every VEN".
 *
 * A VEN matches an object when its own targets (plus its resources') intersect
 * the object's — so the lab gives each VEN its own name as a target, and a
 * program targets `"ven-1"` to reach it.
 */
export type Targets = string[];

export type ProgramDescription = {
  URL: string;
};

export type Program = {
  id: string;
  programName: string | null;
  programDescriptions?: ProgramDescription[] | null;
  /** valuesMap list; carries the lab profile pointer (GB-50). */
  attributes?: unknown[] | null;
  targets?: Targets | null;
  createdDateTime: string | null;
};

export type IntervalPeriod = {
  start: string;
  duration?: string | null;
};

export type VtnEvent = {
  id: string;
  programID: string | null;
  eventName: string | null;
  priority?: number | null;
  /** New in 3.1: an event-level duration, independent of `intervals`. */
  duration?: string | null;
  intervalPeriod?: IntervalPeriod | null;
  targets?: Targets | null;
  createdDateTime: string | null;
  /** Optional in 3.1: an event may declare a duration and no intervals. */
  intervals?: unknown;
};

export type Ven = {
  id: string;
  venName: string | null;
  /** The VEN's own name, then its tags (`utils/steeringScope`). */
  targets?: Targets | null;
  createdDateTime: string | null;
};

export type ProgramInput = {
  programName: string;
  programDescriptions?: ProgramDescription[] | null;
  attributes?: unknown[] | null;
  targets?: Targets | null;
};

/** `GET /api/signals/registry`: what a number of this payload type means on the wire. */
export type WireSignalFacts = {
  payloadType: string;
  units: string | null;
  currency: string | null;
};

/** `GET /api/fleet/plan?at=`: what the fleet planned to import and export, as of an instant. */
export type FleetPlanPoint = {
  ts: string;
  netImportKw: number;
  netExportKw: number;
  /** How many VENs this total is built from; a VEN past its plan's horizon is absent, not zero. */
  contributingVens: number;
};

/**
 * A change to the fleet's plan: a published event, or an objective switch (no `eventId`). The fleet
 * plan query counts its replans, the effect query compares each VEN's plan before it with now.
 */
export type PlanChange = {
  /** When the change happened (ISO 8601): the event's creation, the switch's first change. */
  since: string;
  /** The event it published, so a VEN counts only after it saw it. */
  eventId?: string;
  /** The VENs it targeted, or the VENs the switch moved; empty means every VEN. */
  vens: string[];
};

/** What one published signal did to a VEN's plan (BFF `signal_effect`). */
export type VenSignalEffect = {
  ven: string;
  beforePlanId: string | null;
  afterPlanId: string | null;
  replanned: boolean;
  hours: { start: string; end: string; beforeKw: number; afterKw: number }[];
  /** Per asset, the energy it planned more of and less of over the compared hours. */
  assets: { asset: string; addedKwh: number; removedKwh: number }[];
  netChangeKwh: number;
  extraCostEur: number | null;
};

/** The freedom score, in the operator's order (docs/plans/fleet-monitor/vision.md, steering goals). */
export type SignalFreedom = {
  /** For limits: the reachable import the limits take away; null for a tariff. */
  envelopeCutKwh: number | null;
  venHoursTouched: number;
  extraCostEur: number | null;
};

export type SignalEffect = {
  since: string;
  vens: VenSignalEffect[];
  fleet: { start: string; end: string; beforeKw: number; afterKw: number; vens: number }[];
  freedom: SignalFreedom;
};

/** How far the targeted VENs are through replanning on a change (BFF `replan_progress`). */
export type ReplanProgress = {
  replanned: number;
  total: number;
  settled: boolean;
  pending: string[];
  /** The VENs that have replanned, in the order they did. */
  replannedVens: { venName: string; adoptedAt: string }[];
  label: string;
};

export type FleetPlan = {
  at: string;
  stepSeconds: number;
  points: FleetPlanPoint[];
  /** The plan each contributing VEN was working to at `at`. */
  plans: { venName: string; planId: string; createdAt: string }[];
  /** Known VENs with no plan at `at`. */
  vensWithoutPlan: string[];
  /** Present when the plan was asked for with `since`. */
  replanProgress?: ReplanProgress;
};

/** A sum of declared energies [kWh] over the VENs that declared them (`null`: none did). */
export type ServiceTotal = { kwh: number | null; contributingVens: number };

/** `GET /api/fleet/service`: what each asset declared over a window, per asset, per VEN and for the fleet. */
export type FleetServiceReport = {
  unservedEnergyKwh: ServiceTotal;
  carryOverKwh: ServiceTotal;
  vens: {
    venName: string;
    unservedEnergyKwh: number | null;
    carryOverKwh: number | null;
    assets: { assetId: string; unservedEnergyKwh: number | null; carryOverKwh: number | null }[];
  }[];
};

export type FleetService = {
  from: string;
  to: string;
  /** False when the window starts before the raw telemetry horizon: no figure, never a zero. */
  available: boolean;
  reason?: string;
  report?: FleetServiceReport;
};

/** One declared interval of an event, timed but not repeated (`POST /api/signals/preview`, `pattern`). */

/** A draft event expanded the way receivers expand it (`POST /api/signals/preview`). */
export type SignalPreview = {
  bands: SignalBand[];
  /** The receivers' expansion cap falls inside the asked-for window. */
  truncated: boolean;
  maxLoopedIntervals: number;
  /** How far receivers reading from the window start unroll the event (2000 intervals ahead);
   *  null: they reach its declared end. */
  repeatsUntil: string | null;
};

export type EventInput = {
  programID: string;
  eventName: string;
  priority?: number | null;
  duration?: string | null;
  intervalPeriod?: IntervalPeriod | null;
  targets?: Targets | null;
  intervals?: unknown[];
  /** What each payload type's numbers mean (`wire-contracts`). */
  payloadDescriptors?: EventPayloadDescriptor[];
};

export type EventPayloadDescriptor = {
  payloadType: string;
  units?: string | null;
  currency?: string | null;
};

export type Report = {
  id: string;
  /** VTN-provisioned in 3.1, identifying the VEN that submitted the report. */
  clientID?: string | null;
  eventID: string | null;
  clientName: string | null;
  reportName?: string | null;
  resources: unknown;
  createdDateTime: string | null;
};

/** How far the summed plan was from the measured power for plans made this far ahead. */
export type BandAccuracy = {
  fromHours: number;
  toHours: number;
  label: string;
  meanAbsErrorKw: number | null;
  biasKw: number | null;
  hours: number;
  /** Enough hours behind it to be a figure; otherwise the figures are null. */
  enough: boolean;
};

/** `GET /api/fleet/plan-accuracy` (`plan_accuracy::accuracy`). */
export type PlanAccuracy = {
  windowFrom: string | null;
  windowTo: string | null;
  vens: number;
  bands: BandAccuracy[];
};

/** An event a publish from the Steering editor removes (`steering_publish::ReplacedEvent`). */
export type ReplacedEvent = { eventID: string; eventName: string | null; vens: string[] };

/** What the editor publishes: the event, its kind and whom it is for (`POST /api/steering/publish`). */
export type SteeringPublish = {
  event: EventInput;
  payloadTypes: string[];
  /** The chosen VENs; empty is the whole fleet. */
  vens: string[];
  kind: string;
  audience: string;
  /** The editor's draft, kept with the published list. */
  draft: unknown;
};

export type SteeringPublished = {
  event: VtnEvent;
  removed: ReplacedEvent[];
  /** Events the BFF could not delete: still on the VTN. */
  notRemoved: ReplacedEvent[];
  /** False when the published list could not record it (no store). */
  recorded: boolean;
};

/** A draft saved by name (`steering_library::SavedDraft`). */
export type SavedDraft = { kind: string; name: string; savedAt: string; draft: unknown };

/** One of the last published patterns (`steering_library::Published`). */
export type PublishedPattern = {
  id: number;
  kind: string;
  eventID: string;
  eventName: string | null;
  publishedAt: string;
  audience: string;
  vens: string[];
  draft: unknown;
  /** The name it was saved under from its tile (Save as), if it was. */
  savedName?: string | null;
  /** The lowest peak import of the fleet plans made with it, once every targeted VEN replanned. */
  lowestPeakImportKw?: number | null;
};
