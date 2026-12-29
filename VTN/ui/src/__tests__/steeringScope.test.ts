import { describe, expect, it } from "vitest";
import {
  WHOLE_FLEET,
  fleetTags,
  fleetWithTags,
  formatScope,
  parseScope,
  scopeLabel,
  scopeTargets,
  scopeVens,
  taggedVens,
  toggleVen,
  type SteeringScope,
} from "../utils/steeringScope";

const vens = taggedVens([
  { venName: "ven-1", targets: ["ven-1"] },
  { venName: "ven-2", targets: ["ven-2", "feeder-east", "with-ev"] },
  { venName: "ven-3", targets: ["ven-3", "feeder-east"] },
  { venName: "ven-4" },
]);
const east: SteeringScope = { kind: "tag", tag: "feeder-east" };

describe("steeringScope", () => {
  it("fleetTags lists every tag once, sorted, without the VENs' own names", () => {
    expect(fleetTags(vens)).toEqual(["feeder-east", "with-ev"]);
  });

  it("scopeTargets: none for the fleet, the tag for a tag, the names for ticked VENs", () => {
    expect(scopeTargets(WHOLE_FLEET)).toEqual([]);
    expect(scopeTargets(east)).toEqual(["feeder-east"]);
    expect(scopeTargets({ kind: "vens", vens: ["ven-1"] })).toEqual(["ven-1"]);
  });

  it("scopeVens of a tag are the VENs carrying it; the fleet is the empty list", () => {
    expect(scopeVens(east, vens)).toEqual(["ven-2", "ven-3"]);
    expect(scopeVens(WHOLE_FLEET, vens)).toEqual([]);
  });

  it("toggleVen from a tag ticks the tag's VENs and changes one; unticking the last is the fleet", () => {
    expect(toggleVen(east, "ven-1", vens)).toEqual({ kind: "vens", vens: ["ven-2", "ven-3", "ven-1"] });
    expect(toggleVen({ kind: "vens", vens: ["ven-1"] }, "ven-1", vens)).toEqual(WHOLE_FLEET);
  });

  it("scopeLabel says who is reached", () => {
    expect(scopeLabel(WHOLE_FLEET, vens)).toBe("Whole fleet: all 4 VENs");
    expect(scopeLabel(east, vens)).toBe("Tag feeder-east: 2 VENs");
    expect(scopeLabel({ kind: "vens", vens: ["ven-1"] }, vens)).toBe("1 of 4 VENs");
  });

  it("formatScope and parseScope round-trip, and an unreadable value is the fleet", () => {
    for (const s of [WHOLE_FLEET, east, { kind: "vens", vens: ["ven-1", "ven-3"] } as SteeringScope]) {
      expect(parseScope(formatScope(s))).toEqual(s);
    }
    expect(parseScope("tag:")).toEqual(WHOLE_FLEET);
    expect(parseScope(",")).toEqual(WHOLE_FLEET);
  });

  it("fleetWithTags keeps the live feed's VENs and their tags from the VTN", () => {
    expect(fleetWithTags(["ven-3", "ven-9"], [{ venName: "ven-3", targets: ["ven-3", "x"] }])).toEqual([
      { venName: "ven-3", targets: ["ven-3", "x"] },
      { venName: "ven-9", targets: ["ven-9"] },
    ]);
  });

  it("taggedVens gives a VEN without targets its own name", () => {
    expect(vens[3]).toEqual({ venName: "ven-4", targets: ["ven-4"] });
  });
});
