import { afterEach, describe, expect, it, vi } from "vitest";
import { BffApi } from "../api/client";

describe("BffApi change queries", () => {
  afterEach(() => vi.unstubAllGlobals());

  function asked(): string[] {
    const urls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) => {
        urls.push(url);
        return new Response("{}", { status: 200 });
      }),
    );
    return urls;
  }

  it("signalEffect_asks_for_an_event_by_id_and_for_an_objective_switch_by_its_vens", async () => {
    const urls = asked();
    const api = new BffApi();
    await api.signalEffect({ since: "2027-01-01T10:28:00Z", eventId: "ev-1", vens: [] });
    await api.signalEffect({ since: "2027-01-01T10:28:00Z", vens: ["ven-2", "ven-3"] });
    const [event, switched] = urls.map((u) => new URL(u, "http://bff").searchParams);
    expect(Object.fromEntries(event)).toEqual({ since: "2027-01-01T10:28:00Z", eventID: "ev-1" });
    expect(Object.fromEntries(switched)).toEqual({ since: "2027-01-01T10:28:00Z", vens: "ven-2,ven-3" });
  });

  it("fleetPlan_asks_for_the_same_change_the_same_way", async () => {
    const urls = asked();
    await new BffApi().fleetPlan(undefined, { since: "2027-01-01T10:28:00Z", vens: ["ven-2"] });
    expect(Object.fromEntries(new URL(urls[0], "http://bff").searchParams)).toEqual({
      since: "2027-01-01T10:28:00Z",
      vens: "ven-2",
    });
  });
});
