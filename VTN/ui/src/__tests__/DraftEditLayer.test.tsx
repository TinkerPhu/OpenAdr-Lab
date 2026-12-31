import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, it, expect, vi } from "vitest";
import { DraftEditLayer, type DraftDrag } from "../components/DraftEditLayer";
import type { SignalDraft } from "../utils/signalDraft";
import { dayPattern } from "../utils/dayPattern";
import { buildSignalRegistry } from "../utils/signalRegistry";
import type { SignalBand } from "../api/types";

const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const MIDNIGHT = Date.parse("2026-10-18T00:00:00Z");
const HOUR = 3_600_000;
const DAY = 24 * HOUR;

/** A d3-like linear scale: callable, with `invert`, which is all the layer asks of it. */
function linear(d0: number, d1: number, r0: number, r1: number) {
  const f = (v: number) => r0 + ((v - d0) / (d1 - d0)) * (r1 - r0);
  f.invert = (p: number) => d0 + ((p - r0) / (r1 - r0)) * (d1 - d0);
  return f;
}
// 1 px per minute across 48 h; 0..0.6 EUR/kWh over 300..0 px (500 px per EUR).
const X = linear(MIDNIGHT, MIDNIGHT + 2 * DAY, 0, 2880);
const Y = linear(0, 0.6, 300, 0);
const chartProps = {
  xAxisMap: { 0: { scale: X } },
  yAxisMap: { tariff: { scale: Y } },
  offset: { left: 0, top: 0, width: 2880, height: 300 },
};

function day(): SignalDraft {
  return { ...dayPattern(["PRICE"], MIDNIGHT, 60, () => 0.3, "p"), eventName: "tou" };
}

/** What the BFF preview returns for the day repeated twice. */
function bands(): SignalBand[] {
  return Array.from({ length: 48 }, (_, i) => ({
    from: new Date(MIDNIGHT + i * HOUR).toISOString(),
    to: new Date(MIDNIGHT + (i + 1) * HOUR).toISOString(),
    eventID: "draft",
    eventName: "d",
    payloadType: "PRICE",
    value: 0.3,
  }));
}

function show(over: { draft?: SignalDraft; bands?: SignalBand[] } = {}) {
  const onChange = vi.fn();
  render(
    <svg>
      <DraftEditLayer
        {...chartProps}
        axisId="tariff"
        draft={over.draft ?? day()}
        registry={REGISTRY}
        bands={over.bands ?? bands()}
        onChange={onChange}
      />
    </svg>,
  );
  return onChange;
}

/** The draft the layer most recently reported. */
const lastCall = (mock: ReturnType<typeof vi.fn>): SignalDraft => {
  const calls = mock.mock.calls;
  return calls[calls.length - 1][0];
};

const drag = (testId: string, to: { clientX?: number; clientY?: number }) => {
  const el = screen.getByTestId(testId);
  fireEvent.pointerDown(el, { pointerId: 1, clientX: 0, clientY: 0 });
  fireEvent.pointerMove(el, { pointerId: 1, ...to });
};

describe("DraftEditLayer", () => {
  it("draws one value handle per previewed band", () => {
    show();
    expect(screen.getAllByTestId(/^handle-value-/)).toHaveLength(48);
  });

  it("dragging a handle sets that row's value, snapped to the registry step", () => {
    const onChange = show();
    drag("handle-value-17", { clientY: 300 - 0.3047 * 500 });
    const out: SignalDraft = lastCall(onChange);
    expect(out.intervals[17].values.PRICE).toBe(0.3);
    drag("handle-value-17", { clientY: 300 - 0.4 * 500 });
    expect((lastCall(onChange) as SignalDraft).intervals[17].values.PRICE).toBe(0.4);
  });

  it("a drag on the second repetition edits the pattern row, not a copy", () => {
    const onChange = show();
    drag("handle-value-41", { clientY: 300 - 0.45 * 500 });
    const out: SignalDraft = lastCall(onChange);
    expect(out.intervals).toHaveLength(24);
    expect(out.intervals[17].values.PRICE).toBe(0.45);
    expect(out.intervals[16].values.PRICE).toBe(0.3);
  });

  it("clamps to the signal's range", () => {
    const onChange = show();
    drag("handle-value-3", { clientY: -5000 });
    expect((lastCall(onChange) as SignalDraft).intervals[3].values.PRICE).toBe(
      REGISTRY.PRICE.max,
    );
  });

  it("shows the value being set while dragging, and not afterwards", () => {
    show();
    expect(screen.queryByTestId("drag-readout")).toBeNull();
    drag("handle-value-5", { clientY: 300 - 0.42 * 500 });
    expect(screen.getByTestId("drag-readout")).toHaveTextContent("0.42");
    expect(screen.getByTestId("drag-readout")).toHaveTextContent("EUR/kWh");
    fireEvent.pointerUp(screen.getByTestId("handle-value-5"), { pointerId: 1 });
    expect(screen.queryByTestId("drag-readout")).toBeNull();
  });

  it("DraftEditLayer_keeps_a_drag_going_when_the_chart_rebuilds_the_layer", () => {
    // recharts names a <Customized> layer by its position among the chart's children, so a
    // selection band or a series added in front of it rebuilds the layer in the middle of a drag.
    const onChange = vi.fn();
    function Chart({ build }: { build: number }) {
      const [drag, setDrag] = useState<DraftDrag | null>(null);
      return (
        <svg>
          <DraftEditLayer
            key={build}
            {...chartProps}
            axisId="tariff"
            draft={day()}
            registry={REGISTRY}
            bands={bands()}
            onChange={onChange}
            drag={drag}
            onDrag={setDrag}
          />
        </svg>
      );
    }
    const { rerender } = render(<Chart build={1} />);
    fireEvent.pointerDown(screen.getByTestId("handle-value-5"), { pointerId: 1, clientX: 0, clientY: 0 });
    rerender(<Chart build={2} />);
    fireEvent.pointerMove(window, { pointerId: 1, clientY: 300 - 0.42 * 500 });
    expect(screen.getByTestId("drag-readout")).toHaveTextContent("0.42");
    expect(lastCall(onChange).intervals[5].values.PRICE).toBeCloseTo(0.42, 9);
    fireEvent.pointerUp(window, { pointerId: 1 });
    expect(screen.queryByTestId("drag-readout")).toBeNull();
  });

  it("DraftEditLayer_names_the_pattern_row_a_handle_was_pressed_on", () => {
    const onRowTouched = vi.fn();
    render(
      <svg>
        <DraftEditLayer
          {...chartProps}
          axisId="tariff"
          draft={day()}
          registry={REGISTRY}
          bands={bands()}
          onChange={vi.fn()}
          onRowTouched={onRowTouched}
        />
      </svg>,
    );
    fireEvent.pointerDown(screen.getByTestId("handle-value-29"), { pointerId: 1, shiftKey: true });
    expect(onRowTouched).toHaveBeenCalledWith(5, "add");
    expect(screen.queryByTestId(/^handle-edge-/)).toBeNull();
  });

  it("DraftEditLayer_names_the_signal_of_each_handle", () => {
    const b = bands();
    b[1] = { ...b[1], payloadType: "EXPORT_PRICE", value: 0.1 };
    show({ draft: { ...day(), types: ["PRICE", "EXPORT_PRICE"] }, bands: b });
    expect(screen.getByTestId("handle-value-0")).toHaveAttribute("data-payload-type", "PRICE");
    expect(screen.getByTestId("handle-value-1")).toHaveAttribute("data-payload-type", "EXPORT_PRICE");
  });

  it("has no handle for a band whose value was not readable", () => {
    const b = bands();
    b[2] = { ...b[2], value: null };
    show({ bands: b });
    expect(screen.queryByTestId("handle-value-2")).toBeNull();
    expect(screen.getAllByTestId(/^handle-value-/)).toHaveLength(47);
  });

  it("has no handle for a band of a signal the draft does not carry", () => {
    const b = bands().map((x) => ({ ...x, payloadType: "EXPORT_PRICE" }));
    show({ bands: b });
    expect(screen.queryAllByTestId(/^handle-value-/)).toHaveLength(0);
  });
});
