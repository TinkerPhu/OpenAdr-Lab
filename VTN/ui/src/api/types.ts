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
  /** The VEN's own `forecast_pin` leaf; null until it has reported one. */
  forecastPin?: ForecastPin | null;
};

/** Whether a VEN holds its forecast inputs still (lab-core `ForecastPinState`, wire names kept). */
export type ForecastPin = {
  pinned: boolean;
  since: string | null;
  until: string | null;
  weather_issued_at: string | null;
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
  /** Repeating events receivers stop early (at most 2000 intervals from the first): past
   *  `endedAt` they apply to no VEN although their duration runs on. */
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

/** A change whose replan progress a fleet plan query asks for. */
export type PlanChange = {
  /** When the change happened (ISO 8601). */
  since: string;
  /** The event it published, so a VEN counts only after it saw it. */
  eventId?: string;
  /** The VENs it targeted; empty means every VEN. */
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

/** The freedom score, in the operator's order (docs/plans/roadmap/fleet_cockpit.md). */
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
export type PatternInterval = {
  start: string;
  end: string;
  payloads: { type: string; value: number | null }[];
};

/** A draft event expanded the way receivers expand it (`POST /api/signals/preview`). */
export type SignalPreview = {
  bands: SignalBand[];
  /** The receivers' expansion cap falls inside the asked-for window. */
  truncated: boolean;
  maxLoopedIntervals: number;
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

/** One interval of the steering target: wanted net fleet power, kW, positive = import. */
export type TargetSlot = { start: string; end: string; targetKw: number };

/** The steering target as the BFF keeps it (`steering_target`); version 0 means none was saved. */
export type SteeringTarget = { version: number; updatedAt: string | null; slots: TargetSlot[] };

/** One target slot against the fleet plan over the steered VENs (`steering_gap::GapRow`). */
export type GapRow = {
  start: string;
  end: string;
  targetKw: number;
  plannedKw: number | null;
  /** planned − target: positive means more import planned than wanted. */
  gapKw: number | null;
  contributingVens: number;
  complete: boolean;
};

export type SteeringGap = {
  rows: GapRow[];
  meanAbsGapKw: number | null;
  completeRows: number;
  steeredVens: number;
};

/**
 * How a target started from the plan is shaped (`steering_shape::TargetShape`): as planned, flat at
 * the plan's mean, or capped with the shaved energy moved into the lowest hours.
 */
export type TargetShape = { kind: "plan" } | { kind: "flatten" } | { kind: "cap"; capKw: number };

/** The plan of the steered VENs over one hour of the steering grid (`steering_gap::PlanHour`). */
export type PlanHour = {
  start: string;
  end: string;
  /** Mean net power, kW, positive = import; null where the plan has no point in the hour. */
  plannedKw: number | null;
  contributingVens: number;
  /** Every steered VEN planned the whole hour. */
  complete: boolean;
};

/**
 * `GET /api/steering/gap`: the target, its gap and the plan it was measured on, and the plan on
 * the 48 h steering grid, which the cockpit draws with or without a target.
 */
export type SteeringGapResponse = {
  target: SteeringTarget;
  gap: SteeringGap;
  plan: FleetPlan;
  planHours: PlanHour[];
  /** While no target is stored: the plan as an unsaved target, what the editor opens on. */
  draftTarget?: TargetSlot[];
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

/** The advisor's tuning knobs (`steering_advice::AdvisorSettings`). */
export type AdvisorSettings = {
  k0EurPerKwhPerKw: number;
  maxStepEurPerKwh: number;
  damping: number;
  priceMinEurPerKwh: number;
  priceMaxEurPerKwh: number;
  priceStepEurPerKwh: number;
};

export type HourPrices = {
  start: string;
  end: string;
  importEurPerKwh: number;
  exportEurPerKwh: number | null;
};

/** One hour of a suggestion: its gap, its gain, and the prices from and to. */
export type SuggestedHour = {
  start: string;
  end: string;
  gapKw: number | null;
  gain: number;
  from: HourPrices;
  to: HourPrices;
  limited: boolean;
};

export type RunState = "suggesting" | "waiting" | "done" | "stopped" | "undone" | "interrupted";
export type StopReason = "target_reached" | "no_improvement" | "rounds_used" | "nothing_to_steer";

/** The levers an advisor run moves (`steering_run::Strategy`). */
export type AdvisorStrategy = "prices" | "limits" | "both" | "common_limits";

/** The import limits of one hour (`steering_limits::HourLimits`). */
export type HourLimits = {
  start: string;
  end: string;
  fleetLimitKw: number;
  limits: { ven: string; limitKw: number }[];
  /** The excess no VEN had room for. */
  shortfallKw: number;
};

/** One VEN's import-limit event in a run. */
export type LimitEvent = { ven: string; eventId: string };

/** One VEN in one hour: its plan and how far it could go (`steering_flexibility::VenHour`). */
export type VenFlexibilityHour = {
  ven: string;
  plannedKw: number | null;
  lowestKw: number | null;
  highestKw: number | null;
};

export type FlexibilityHour = { start: string; end: string; vens: VenFlexibilityHour[] };

export type AdvisorRound = {
  n: number;
  publishedAt: string;
  changes: SuggestedHour[];
  replan: ReplanProgress | null;
  partial: boolean;
  measuredAt: string | null;
  gap: SteeringGap | null;
  /** The import limits this round published. */
  limits: HourLimits[];
  /** What the limits asked for that the adopted plans do not deliver, once measured. */
  unservedKwh: number | null;
};

/** An advisor run as the BFF keeps it (`steering_run::Run`). */
export type AdvisorRun = {
  id: number;
  createdAt: string;
  eventId: string;
  vens: string[];
  target: TargetSlot[];
  settings: AdvisorSettings;
  thresholdKw: number;
  roundsAsked: number;
  state: RunState;
  stopReason: StopReason | null;
  note: string | null;
  baseline: SteeringGap;
  hours: string[];
  gains: number[];
  suggestion: SuggestedHour[];
  rounds: AdvisorRound[];
  /** The steered VENs' forecast inputs are pinned while the run is open. */
  frozen: boolean;
  strategy: AdvisorStrategy;
  limitEvents: LimitEvent[];
  /** The limits in force, and the ones the next round publishes. */
  limits: HourLimits[];
  limitSuggestion: HourLimits[];
};

export type AdvisorStart = {
  eventId: string;
  vens: string[];
  thresholdKw: number;
  settings: AdvisorSettings;
  /** Pin the steered VENs' forecast inputs for the run. */
  freeze: boolean;
  strategy: AdvisorStrategy;
  limitEvents: LimitEvent[];
};

/** One kept advisor run, as `GET /api/steering/runs` lists it. */
export type AdvisorRunSummary = {
  id: number;
  createdAt: string;
  state: RunState;
  stopReason: StopReason | null;
  vens: string[];
  frozen: boolean;
  strategy: AdvisorStrategy;
  rounds: number;
  lastUnservedKwh: number | null;
  baselineGapKw: number | null;
  lastGapKw: number | null;
};

