import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AdvisorPanel } from "../components/AdvisorPanel";
import { buildSignalRegistry } from "../utils/signalRegistry";
import type { AdvisorRun, SteeringGap } from "../api/types";

const H = (h: number) => `2026-12-24T${String(h).padStart(2, "0")}:00:00.000Z`;
const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "IMPORT_CAPACITY_LIMIT", units: "KW", currency: null },
]);
const GAP: SteeringGap = { rows: [], meanAbsGapKw: 8, completeRows: 1, steeredVens: 3 };

let runData: { run: AdvisorRun | null; busy: boolean } = { run: null, busy: false };
const post = vi.fn();
const start = vi.fn();
vi.mock("../api/hooks", () => ({
  useSteeringRun: () => ({ data: runData, isError: false }),
  useSteeringRunAction: () => ({ mutate: post, error: null }),
  useStartSteeringRun: () => ({ mutate: start, isPending: false, error: null }),
  useSteeringFlexibility: () => ({
    data: {
      hours: [{ start: H(17), end: H(18), vens: [{ ven: "ven-4", plannedKw: 9, lowestKw: 2, highestKw: 11.04 }] }],
    },
  }),
  useAssumedTariffs: () => ({ data: undefined }),
  useSteeringGap: () => ({
    data: { target: { version: 1, updatedAt: H(9), slots: [{ start: H(17), end: H(18), targetKw: 44 }] } },
  }),
  useFleetSignals: () => ({
    data: {
      from: H(9),
      to: H(23),
      rejectedEvents: 0,
      vens: [
        {
          venName: "ven-4",
          bands: [{ from: H(16), to: H(20), eventID: "ev-tou", eventName: "tou", payloadType: "PRICE", value: 0.3 }],
        },
      ],
    },
  }),
  useEvents: () => ({ data: [{ id: "ev-tou", programID: "prog-1", eventName: "tou", priority: 3, intervals: [{ payloads: [{ type: "PRICE" }] }] }] }),
  useSignalRegistry: () => ({ data: REGISTRY }),
  usePrograms: () => ({ data: [{ id: "prog-1" }] }),
  useFleetPower: () => ({
    data: {
      vens: [
        { venName: "ven-4", forecastPin: { pinned: true, since: H(9), until: H(15), weather_issued_at: H(8) } },
        { venName: "ven-5", forecastPin: { pinned: false, since: null, until: null, weather_issued_at: null } },
      ],
    },
  }),
}));

const hour = (from: number, to: number) => ({
  start: H(17),
  end: H(18),
  gapKw: 8,
  gain: 0.005,
  from: { start: H(17), end: H(18), importEurPerKwh: from, exportEurPerKwh: null },
  to: { start: H(17), end: H(18), importEurPerKwh: to, exportEurPerKwh: null },
  limited: false,
});
function run(over: Partial<AdvisorRun>): AdvisorRun {
  return {
    id: 4,
    createdAt: H(9),
    eventId: "ev-steer",
    vens: ["ven-4"],
    target: [],
    settings: {
      k0EurPerKwhPerKw: 0.005,
      maxStepEurPerKwh: 0.1,
      damping: 0.7,
      priceMinEurPerKwh: -1,
      priceMaxEurPerKwh: 5,
      priceStepEurPerKwh: 0.01,
    },
    thresholdKw: 2,
    roundsAsked: 0,
    state: "suggesting",
    stopReason: null,
    note: null,
    baseline: GAP,
    hours: [H(17)],
    gains: [0.005],
    suggestion: [hour(0.3, 0.34)],
    rounds: [],
    frozen: false,
    strategy: "prices",
    limitEvents: [],
    limits: [],
    limitSuggestion: [],
    ...over,
  };
}

describe("AdvisorPanel", () => {
  beforeEach(() => {
    post.mockClear();
    start.mockClear();
    runData = { run: null, busy: false };
  });

  it("AdvisorPanel_lists_what_Start_needs_and_which_of_it_is_there", () => {
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    expect(screen.getByTestId("advisor-check-target")).toHaveTextContent("✓ A target is saved (1 hours).");
    expect(screen.getByTestId("advisor-check-tariff")).toHaveTextContent("✓ Tariff: starts from");
    expect(screen.queryByTestId("advisor-check-limits")).toBeNull();
  });

  it("starts a run on the steered VENs' tariff, with the editor's price range", () => {
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    expect(screen.getByTestId("advisor-starts-from")).toHaveTextContent("ven-4");
    fireEvent.click(screen.getByTestId("advisor-start"));
    const { event, start: req } = start.mock.calls[0][0];
    expect(event.targets).toEqual(["ven-4"]);
    expect(event.priority).toBe(2);
    expect(event.intervals[0].payloads[0]).toEqual({ type: "PRICE", values: [0.3] });
    expect(req.settings).toMatchObject({ priceMinEurPerKwh: -1, priceMaxEurPerKwh: 5, priceStepEurPerKwh: 0.01 });
    expect(req.thresholdKw).toBe(2);
    expect(req.freeze).toBe(true);
  });

  it("starts a run with live forecasts when freeze is unticked", () => {
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    fireEvent.click(screen.getByTestId("advisor-freeze"));
    fireEvent.click(screen.getByTestId("advisor-start"));
    expect(start.mock.calls[0][0].start.freeze).toBe(false);
  });

  it("starts a limits run with one limit event per VEN at the most it could import", () => {
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    fireEvent.change(screen.getByTestId("advisor-strategy"), { target: { value: "limits" } });
    expect(screen.getByTestId("advisor-starts-from")).toHaveTextContent("import-limit event");
    fireEvent.click(screen.getByTestId("advisor-start"));
    const { limitEvents, start: req } = start.mock.calls[0][0];
    expect(req.strategy).toBe("limits");
    expect(limitEvents).toHaveLength(1);
    expect(limitEvents[0].ven).toBe("ven-4");
    expect(limitEvents[0].event.targets).toEqual(["ven-4"]);
    expect(limitEvents[0].event.payloadDescriptors).toEqual([{ payloadType: "IMPORT_CAPACITY_LIMIT", units: "KW" }]);
    expect(limitEvents[0].event.intervals[0].payloads[0]).toEqual({ type: "IMPORT_CAPACITY_LIMIT", values: [11.1] });
  });

  it("a prices run publishes no limit events", () => {
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    fireEvent.click(screen.getByTestId("advisor-start"));
    expect(start.mock.calls[0][0].limitEvents).toEqual([]);
    expect(start.mock.calls[0][0].start.strategy).toBe("prices");
  });

  it("a limits run shows the limits it will publish and each round's unserved energy", () => {
    const limits = [
      { start: H(17), end: H(18), fleetLimitKw: 30, limits: [{ ven: "ven-4", limitKw: 30 }], shortfallKw: 2 },
    ];
    runData = {
      run: run({
        strategy: "limits",
        limitEvents: [{ ven: "ven-4", eventId: "ev-limit" }],
        limitSuggestion: limits,
        rounds: [
          {
            n: 1,
            publishedAt: H(10),
            changes: [],
            replan: { replanned: 1, total: 1, settled: true, pending: [], label: "1 of 1 VENs replanned" },
            partial: false,
            measuredAt: H(10),
            gap: { ...GAP, meanAbsGapKw: 1.5 },
            limits,
            unservedKwh: 1.5,
          },
        ],
      }),
      busy: false,
    };
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(10))} />);
    expect(screen.getByTestId("advisor-run-strategy")).toHaveTextContent("Import limits");
    expect(screen.getByTestId("advisor-limit-suggestion-ven-ven-4")).toHaveTextContent("ven-4 kW30.0");
    expect(screen.getByTestId("advisor-limit-suggestion-no-room")).toHaveTextContent("2.0");
    expect(screen.queryByTestId("advisor-suggestion")).toBeNull();
    expect(screen.getByTestId("advisor-round-1-unserved")).toHaveTextContent("1.5 kWh");
    expect(screen.getByTestId("advisor-undo")).toHaveTextContent("delete its events");
  });

  it("says how many of a frozen run's VENs report their forecasts pinned", () => {
    runData = { run: run({ frozen: true }), busy: false };
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    expect(screen.getByTestId("advisor-frozen")).toHaveTextContent("Forecasts frozen: 1 of 1 VENs pinned");
  });

  it("shows the suggestion hour by hour, and accepts it or runs N rounds", () => {
    runData = { run: run({}), busy: false };
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    expect(screen.getByTestId("advisor-suggestion")).toHaveTextContent("0.30 → 0.34");
    fireEvent.click(screen.getByTestId("advisor-accept"));
    fireEvent.click(screen.getByTestId("advisor-auto"));
    expect(post.mock.calls).toEqual([[{ path: "/current/accept", body: undefined }], [{ path: "/current/auto", body: { rounds: 3 } }]]);
    expect(screen.queryByTestId("advisor-start")).toBeNull();
  });

  it("while a round waits it offers only stop and undo, and says how far the replans are", () => {
    runData = {
      run: run({
        state: "waiting",
        rounds: [
          {
            n: 1,
            publishedAt: H(10),
            changes: [hour(0.3, 0.34)],
            replan: { replanned: 2, total: 3, settled: false, pending: ["ven-6"], label: "2 of 3 VENs replanned" },
            partial: false,
            measuredAt: null,
            gap: null,
            limits: [],
            unservedKwh: null,
          },
        ],
      }),
      busy: true,
    };
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(10))} />);
    expect(screen.getByTestId("advisor-waiting")).toHaveTextContent("2 of 3 VENs replanned");
    expect(screen.queryByTestId("advisor-accept")).toBeNull();
    fireEvent.click(screen.getByTestId("advisor-stop"));
    fireEvent.click(screen.getByTestId("advisor-undo"));
    expect(post.mock.calls.map((c) => c[0].path)).toEqual(["/current/stop", "/current/undo"]);
  });

  it("a finished run says why it stopped, shows the gap trend and still offers undo", () => {
    runData = {
      run: run({
        state: "done",
        stopReason: "target_reached",
        suggestion: [],
        rounds: [
          {
            n: 1,
            publishedAt: H(10),
            changes: [hour(0.3, 0.34)],
            replan: { replanned: 3, total: 3, settled: true, pending: [], label: "3 of 3 VENs replanned" },
            partial: true,
            measuredAt: H(10),
            gap: { ...GAP, meanAbsGapKw: 1.5 },
            limits: [],
            unservedKwh: null,
          },
        ],
      }),
      busy: false,
    };
    render(<AdvisorPanel vens={["ven-4"]} nowMs={Date.parse(H(11))} />);
    expect(screen.getByTestId("advisor-stop-reason")).toHaveTextContent("target reached");
    expect(screen.getByTestId("advisor-trend")).toHaveTextContent("8.0 kW → 1.5 kW");
    expect(screen.getByTestId("advisor-round-1")).toHaveTextContent("partial");
    expect(screen.getByTestId("advisor-undo")).toBeInTheDocument();
    expect(screen.getByTestId("advisor-start")).toBeInTheDocument();
  });

  it("an undone run offers no undo", () => {
    runData = { run: run({ state: "undone", suggestion: [] }), busy: false };
    render(<AdvisorPanel vens={[]} nowMs={Date.parse(H(11))} />);
    expect(screen.queryByTestId("advisor-undo")).toBeNull();
  });
});
