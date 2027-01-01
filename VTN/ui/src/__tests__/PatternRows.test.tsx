import { fireEvent, render, screen } from "@testing-library/react";
import { useEffect, useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PatternRows, type SelectMode } from "../components/PatternRows";
import { dayPattern, slicesOfRows, withSlices, type Slices } from "../utils/dayPattern";
import { buildSignalRegistry } from "../utils/signalRegistry";
import { validateDraft, type SignalDraft } from "../utils/signalDraft";

const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const NOW = Date.parse("2026-12-31T14:20:00Z");
const start = () => dayPattern(["PRICE", "EXPORT_PRICE"], NOW, 60, () => 0.2);

/** The rows as the page holds them: the draft and the selection are the caller's state. */
function Harness({ initial = start(), seen }: { initial?: SignalDraft; seen: { draft?: SignalDraft; slices?: Slices } }) {
  const [draft, setDraft] = useState(initial);
  const [slices, setSlices] = useState<Slices>(new Set());
  // Reported after each render, so a test reads the caller's state as it stands.
  useEffect(() => {
    Object.assign(seen, { draft, slices });
  }, [seen, draft, slices]);
  return (
    <PatternRows
      draft={draft}
      entries={REGISTRY}
      issues={validateDraft(draft, REGISTRY)}
      onChange={setDraft}
      selection={slices}
      onSelect={(add: number[], mode: SelectMode) => setSlices((s) => withSlices(s, add, mode))}
      idPrefix="t"
    />
  );
}
const cell = (type: string, i: number) => screen.getByTestId(`t-cell-${type}-${i}`) as HTMLInputElement;
describe("PatternRows", () => {
  afterEach(() => vi.restoreAllMocks());

  /** The strip is 400 px wide from x = 0; column c sits at c × 100 px, 56 px wide. Returns a
   *  cleanup for the stubbed scrolling. */
  function stubStrip() {
    const scrollIntoView = vi.fn();
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", { configurable: true, value: scrollIntoView });
    const left = new Map<HTMLElement, number>();
    Object.defineProperty(HTMLElement.prototype, "scrollLeft", {
      configurable: true,
      get(this: HTMLElement) {
        return left.get(this) ?? 0;
      },
      set(this: HTMLElement, v: number) {
        left.set(this, v);
      },
    });
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const id = this.dataset.testid ?? "";
      const col = /^t-col-(\d+)$/.exec(id);
      const [x, w] = id === "t-rows" ? [0, 400] : col ? [Number(col[1]) * 100, 56] : [0, 0];
      return { left: x, width: w, right: x + w, top: 0, bottom: 0, height: 0, x, y: 0, toJSON: () => ({}) } as DOMRect;
    });
    return {
      scrollIntoView,
      restore: () => {
        delete (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView;
        delete (HTMLElement.prototype as { scrollLeft?: unknown }).scrollLeft;
      },
    };
  }
  const rows = (draft: SignalDraft, selection: Slices, revealRow?: number) => (
    <PatternRows
      draft={draft}
      entries={REGISTRY}
      issues={[]}
      onChange={() => {}}
      selection={selection}
      onSelect={() => {}}
      idPrefix="t"
      revealRow={revealRow}
    />
  );
  it("PatternRows_reveals_a_row_by_scrolling_only_the_strip_not_the_page", () => {
    // A handle pressed on the chart reveals its row. Scrolling the page would move the chart
    // under the pointer in the middle of the drag.
    const strip = stubStrip();
    render(rows(start(), new Set(), 10));
    expect(strip.scrollIntoView).not.toHaveBeenCalled();
    // The column's centre (1028) is brought to the strip's centre (200).
    expect(screen.getByTestId("t-rows").scrollLeft).toBe(828);
    strip.restore();
  });
  it("PatternRows_brings_a_selection_made_elsewhere_into_view_and_leaves_a_visible_one", () => {
    // A slice selected on a chart lands in the rows out of sight unless the strip follows it.
    const strip = stubStrip();
    const draft = start();
    const { rerender } = render(rows(draft, new Set(slicesOfRows(draft, [2]))));
    // Column 2 (200..256 px) is inside the 400 px strip: nothing moves.
    expect(screen.getByTestId("t-rows").scrollLeft).toBe(0);
    rerender(rows(draft, new Set(slicesOfRows(draft, [10, 11]))));
    // The first selected column's centre (1028) is brought to the strip's centre (200).
    expect(screen.getByTestId("t-rows").scrollLeft).toBe(828);
    expect(strip.scrollIntoView).not.toHaveBeenCalled();
    strip.restore();
  });
  it("PatternRows_shows_the_day_from_now_once_with_a_row_per_signal", () => {
    render(<Harness seen={{}} />);
    expect(screen.getByTestId("t-col-0")).toHaveTextContent(new Date("2026-12-31T14:00:00Z").getHours().toString().padStart(2, "0"));
    expect(screen.getByTestId("t-col-23")).toBeInTheDocument();
    expect(screen.queryByTestId("t-col-24")).toBeNull();
    expect(cell("EXPORT_PRICE", 5).value).toBe("0.2");
  });

  it("PatternRows_selects_by_click_shift_and_ctrl_and_enter_fills_the_selection", () => {
    const seen: { draft?: SignalDraft; slices?: Slices } = {};
    render(<Harness seen={seen} />);
    fireEvent.click(screen.getByTestId("t-col-2"));
    fireEvent.click(screen.getByTestId("t-col-4"), { shiftKey: true });
    fireEvent.click(screen.getByTestId("t-col-8"), { ctrlKey: true });
    expect(seen.slices?.size).toBe(4 * 4);
    fireEvent.change(cell("PRICE", 3), { target: { value: "0.35" } });
    fireEvent.keyDown(cell("PRICE", 3), { key: "Enter" });
    const prices = seen.draft!.intervals.map((r) => r.values.PRICE);
    expect([prices[2], prices[3], prices[4], prices[8]]).toEqual([0.35, 0.35, 0.35, 0.35]);
    expect(prices[5]).toBe(0.2);
    expect(seen.draft!.intervals[3].values.EXPORT_PRICE).toBe(0.2);
  });

  it("PatternRows_keeps_the_edited_cell_selected_and_esc_clears", () => {
    const seen: { draft?: SignalDraft; slices?: Slices } = {};
    render(<Harness seen={seen} />);
    fireEvent.change(cell("PRICE", 6), { target: { value: "0.1" } });
    expect(seen.slices?.size).toBe(4);
    fireEvent.keyDown(cell("PRICE", 6), { key: "ArrowRight", shiftKey: true });
    expect(seen.slices?.size).toBe(8);
    fireEvent.keyDown(cell("PRICE", 7), { key: "Escape" });
    expect(seen.slices?.size).toBe(0);
  });

  it("PatternRows_marks_a_cell_with_a_problem_and_says_why", () => {
    const empty = dayPattern(["PRICE", "EXPORT_PRICE"], NOW, 60, (t) => (t === "PRICE" ? null : 0.1));
    render(<Harness initial={empty} seen={{}} />);
    expect(cell("PRICE", 0)).toHaveAttribute("aria-invalid", "true");
    expect(cell("EXPORT_PRICE", 0)).not.toHaveAttribute("aria-invalid");
    expect(screen.getAllByTestId("t-cell-invalid")).toHaveLength(24);
  });

  it("PatternRows_pastes_a_copied_row_along_the_intervals", () => {
    const seen: { draft?: SignalDraft; slices?: Slices } = {};
    render(<Harness seen={seen} />);
    fireEvent.paste(cell("PRICE", 22), { clipboardData: { getData: () => "0.5\t0.6\t0.7" } });
    expect(seen.draft!.intervals[22].values.PRICE).toBe(0.5);
    expect(seen.draft!.intervals[23].values.PRICE).toBe(0.6);
    expect(seen.draft!.intervals).toHaveLength(24);
  });
});
