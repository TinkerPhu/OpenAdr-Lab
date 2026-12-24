import { describe, it, expect } from "vitest";
import { buildSignalRegistry, lookupSignal, UnknownSignalType } from "../utils/signalRegistry";

const WIRE_ROWS = [
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "IMPORT_CAPACITY_LIMIT", units: "KW", currency: null },
  { payloadType: "EXPORT_CAPACITY_LIMIT", units: "KW", currency: null },
  // A type the lab reads on the wire but this editor has no declaration for.
  { payloadType: "GHG", units: "GHG", currency: null },
];

describe("buildSignalRegistry", () => {
  const registry = buildSignalRegistry(WIRE_ROWS);

  it("registers PRICE and EXPORT_PRICE with the unit the BFF declared", () => {
    expect(registry.PRICE).toMatchObject({ units: "KWH", currency: "EUR", step: 0.01 });
    expect(registry.EXPORT_PRICE).toMatchObject({ units: "KWH", currency: "EUR" });
  });

  it("buildSignalRegistry_includes_capacity_limits_with_wire_units", () => {
    expect(registry.IMPORT_CAPACITY_LIMIT).toMatchObject({ units: "KW", unitLabel: "kW", step: 1, min: 0 });
    expect(registry.EXPORT_CAPACITY_LIMIT).toMatchObject({ units: "KW", label: "Export limit" });
  });

  it("does not register a type the editor has no declaration for", () => {
    expect(registry.GHG).toBeUndefined();
  });

  it("does not invent an entry for a type the BFF did not declare", () => {
    expect(buildSignalRegistry([]).PRICE).toBeUndefined();
  });
});

describe("lookupSignal", () => {
  const registry = buildSignalRegistry(WIRE_ROWS);

  it("returns the entry", () => {
    expect(lookupSignal(registry, "PRICE").label).toBe("Import tariff");
  });

  it("names the type it refuses", () => {
    expect(() => lookupSignal(registry, "GHG")).toThrow(UnknownSignalType);
    expect(() => lookupSignal(registry, "GHG")).toThrow(/GHG/);
  });
});
