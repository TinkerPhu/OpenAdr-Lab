/** How OpenADR objects are named on screen (lab-ui oadrLabels, R-155). */
import { describe, it, expect } from "vitest";
import { eventLabel, programLabel, programNames } from "@lab/ui/oadrLabels";

describe("programLabel", () => {
  it("programLabel_uses_the_name_and_falls_back_to_the_id", () => {
    expect(programLabel({ id: "p1", programName: "Peak Shaving" })).toBe("Peak Shaving");
    expect(programLabel({ id: "p2", programName: null })).toBe("p2");
    expect(programLabel({ id: "p3" })).toBe("p3");
  });
});

describe("programNames", () => {
  it("programNames_maps_each_id_to_its_label", () => {
    const names = programNames([{ id: "p1", programName: "Peak Shaving" }, { id: "p2" }]);
    expect(names.get("p1")).toBe("Peak Shaving");
    expect(names.get("p2")).toBe("p2");
    expect(names.size).toBe(2);
  });
});

describe("eventLabel", () => {
  it("eventLabel_uses_the_name_and_falls_back_to_the_id", () => {
    expect(eventLabel({ id: "e1", eventName: "Evening peak" })).toBe("Evening peak");
    expect(eventLabel({ id: "e2", eventName: null })).toBe("e2");
  });
});
