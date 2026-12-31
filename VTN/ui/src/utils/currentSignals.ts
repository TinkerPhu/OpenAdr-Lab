/**
 * What "Load current…" offers: the signals the chosen VENs have in force, one entry per distinct
 * tariff (or limit), each with its VENs. VENs on identical bands are one entry (`tariffGroups`, the
 * one grouping). A VEN the VTN announces nothing to is not left out: it plans with what it assumes
 * (`/api/fleet/planned-signals`), and that is its entry.
 */
import type { FleetSignals, SignalBand } from "../api/types";
import { heldValue, tariffGroups } from "./fleetTariff";
import type { SignalKind } from "./signalKinds";
import { vensLabel } from "./planSignals";

export type InForce = {
  key: string;
  vens: string[];
  /** "Group A · 12 VENs", or the VENs' names. */
  label: string;
  /** Announced by the VTN, or what the VENs plan with where nothing is. */
  source: "announced" | "planned";
  bands: SignalBand[];
  /** What the VENs planned with, for the hours the announcement leaves open. */
  plannedBands: SignalBand[];
};

const scoped = (signals: FleetSignals | undefined, vens: string[]): FleetSignals | undefined =>
  signals && vens.length > 0 ? { ...signals, vens: signals.vens.filter((v) => vens.includes(v.venName)) } : signals;

/** The distinct signals of `kind` in force for `vens` (empty: every VEN), largest group first. */
export function inForceGroups(
  announced: FleetSignals | undefined,
  planned: FleetSignals | undefined,
  vens: string[],
  nowMs: number,
  kind: SignalKind,
): InForce[] {
  const told = tariffGroups(scoped(announced, vens), nowMs, kind);
  const plannedBandsOf = (ven: string) => planned?.vens.find((v) => v.venName === ven)?.bands ?? [];
  const out: InForce[] = told.groups.map((g) => ({
    key: g.key,
    vens: g.vens,
    label: `${g.label}: ${vensLabel(g.vens)}`,
    source: "announced",
    bands: g.bands,
    plannedBands: plannedBandsOf(g.vens[0]),
  }));
  // VENs with nothing announced, or not in the announced signals at all.
  const covered = new Set(out.flatMap((g) => g.vens));
  const rest = (planned?.vens ?? [])
    .map((v) => v.venName)
    .filter((v) => !covered.has(v) && (vens.length === 0 || vens.includes(v)));
  // `scoped` reads an empty list as every VEN; here an empty rest is nobody.
  for (const g of rest.length === 0 ? [] : tariffGroups(scoped(planned, rest), nowMs, kind).groups) {
    out.push({
      key: `planned:${g.key}`,
      vens: g.vens,
      label: `planned with: ${vensLabel(g.vens)}`,
      source: "planned",
      bands: g.bands,
      plannedBands: g.bands,
    });
  }
  return out;
}

/** The value of `type` an entry gives at `atMs`: the announced one, else what the VENs planned with. */
export function inForceValue(g: InForce, type: string, atMs: number, kind: SignalKind): number | null {
  const of = (bands: SignalBand[]) => heldValue(bands.filter((b) => b.payloadType === type), atMs, kind);
  return of(g.bands) ?? of(g.plannedBands);
}

const DAY_MS = 24 * 3_600_000;

/**
 * The value a 24 h pattern takes at `atMs` from an entry: what it gives then, else what it gives at
 * the same time tomorrow. A tariff that begins at the next hour leaves the current hour open today,
 * but a daily pattern holds that time of day too, so the editor opens with no empty row.
 */
export function inForcePatternValue(g: InForce, type: string, atMs: number, kind: SignalKind): number | null {
  return inForceValue(g, type, atMs, kind) ?? inForceValue(g, type, atMs + DAY_MS, kind);
}
