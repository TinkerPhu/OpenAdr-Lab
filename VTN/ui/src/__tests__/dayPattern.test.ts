import { describe, expect, it } from "vitest";
import {
  dayPattern,
  patternMinutes,
  patternRowAt,
  patternValueAt,
  rotateToNow,
  rowsInSlices,
  sliceOf,
  sliceRanges,
  slicesOf,
  slicesOfRows,
  withPatternMinutes,
  withSlices,
} from "../utils/dayPattern";

const T = (s: string) => Date.parse(s);
const NOW = T("2026-12-31T14:20:00Z");
/** 0.10 + hour/100 by the UTC hour of the row's start. */
const byHour = (_type: string, atMs: number) => 0.1 + new Date(atMs).getUTCHours() / 100;

describe("dayPattern", () => {
  it("dayPattern_starts_at_the_interval_holding_now_and_runs_one_day_forever", () => {
    const d = dayPattern(["PRICE"], NOW, 60, byHour);
    expect(d.intervals).toHaveLength(24);
    expect(d.intervals[0].start).toBe("2026-12-31T14:00:00.000Z");
    expect(d.intervals[23].end).toBe("2027-01-01T14:00:00.000Z");
    expect(d.intervals[0].values.PRICE).toBeCloseTo(0.24);
    expect(d.recurrence).toEqual({ kind: "forever" });
    const q = dayPattern(["PRICE"], NOW, 15, byHour);
    expect(q.intervals).toHaveLength(96);
    expect(q.intervals[0].start).toBe("2026-12-31T14:15:00.000Z");
    expect(patternMinutes(q)).toBe(15);
  });

  it("patternValueAt_reads_the_row_of_that_time_of_day_on_any_day", () => {
    const d = dayPattern(["PRICE"], NOW, 60, byHour);
    expect(patternValueAt(d, "PRICE", T("2027-01-01T15:30:00Z"))).toBeCloseTo(0.25);
    expect(patternValueAt(d, "PRICE", T("2026-12-31T03:00:00Z"))).toBeCloseTo(0.13);
    expect(patternRowAt(d, T("2027-01-02T14:00:00Z"))).toBe(0);
  });

  it("rotateToNow_moves_the_passed_rows_to_the_end_a_day_later_with_their_values", () => {
    const d = dayPattern(["PRICE"], NOW, 60, byHour);
    expect(rotateToNow(d, NOW + 10 * 60_000)).toBe(d);
    const later = rotateToNow(d, T("2026-12-31T16:05:00Z"));
    expect(later.intervals[0].start).toBe("2026-12-31T16:00:00.000Z");
    expect(later.intervals[0].values.PRICE).toBeCloseTo(0.26);
    expect(later.intervals[23].start).toBe("2027-01-01T15:00:00.000Z");
    expect(later.intervals[23].values.PRICE).toBeCloseTo(0.25);
    // Days later still lands on now, the values on the same times of day.
    const days = rotateToNow(d, T("2027-01-05T02:10:00Z"));
    expect(days.intervals[0].start).toBe("2027-01-05T02:00:00.000Z");
    expect(days.intervals[0].values.PRICE).toBeCloseTo(0.12);
    expect(days.intervals).toHaveLength(24);
  });

  it("withPatternMinutes_splits_an_hour_into_equal_quarters_and_means_quarters_into_an_hour", () => {
    const hourly = dayPattern(["PRICE"], NOW, 60, byHour);
    const quarters = withPatternMinutes(hourly, 15, NOW);
    expect(quarters.intervals).toHaveLength(96);
    expect(quarters.intervals[0].start).toBe("2026-12-31T14:15:00.000Z");
    expect(quarters.intervals[0].values.PRICE).toBeCloseTo(0.24);
    const edited = {
      ...quarters,
      intervals: quarters.intervals.map((r, i) => (i === 3 ? { ...r, values: { PRICE: 0.4 } } : r)),
    };
    // Row 3 is 15:00-15:15: the 15:00 hour is (0.40 + 3 × 0.25) / 4.
    const back = withPatternMinutes(edited, 60, NOW);
    expect(back.intervals).toHaveLength(24);
    expect(back.intervals[1].values.PRICE).toBeCloseTo((0.4 + 3 * 0.25) / 4);
    expect(back.recurrence).toEqual({ kind: "forever" });
  });

  it("withPatternMinutes_leaves_a_row_empty_where_a_quarter_was_empty", () => {
    const d = dayPattern(["PRICE"], NOW, 15, (_t, at) => (at === T("2026-12-31T15:15:00Z") ? null : 0.2));
    expect(withPatternMinutes(d, 60, NOW).intervals[1].values.PRICE).toBeNull();
  });
});

describe("the page's selection of time slices", () => {
  it("slicesOf_names_the_quarters_of_the_day_a_span_covers", () => {
    expect(sliceOf(T("2026-12-31T00:00:00Z"))).toBe(0);
    expect(sliceOf(T("2027-01-01T14:20:00Z"))).toBe(57);
    expect(slicesOf(T("2026-12-31T23:30:00Z"), T("2027-01-01T00:30:00Z"))).toEqual([94, 95, 0, 1]);
  });

  it("an_hour_selects_its_row_or_its_four_quarters_and_rows_select_their_slices", () => {
    const hour = new Set(slicesOf(T("2027-01-01T15:00:00Z"), T("2027-01-01T16:00:00Z")));
    expect(rowsInSlices(dayPattern(["PRICE"], NOW, 60, byHour), hour)).toEqual([1]);
    expect(rowsInSlices(dayPattern(["PRICE"], NOW, 15, byHour), hour)).toEqual([3, 4, 5, 6]);
    expect(slicesOfRows(dayPattern(["PRICE"], NOW, 60, byHour), [1])).toEqual([60, 61, 62, 63]);
  });

  it("withSlices_replaces_adds_and_toggles", () => {
    const one = withSlices(new Set(), [4, 5], "replace");
    expect([...withSlices(one, [8], "add")].sort((a, b) => a - b)).toEqual([4, 5, 8]);
    expect([...withSlices(one, [4, 5], "toggle")]).toEqual([]);
    expect([...withSlices(one, [5, 6], "toggle")].sort((a, b) => a - b)).toEqual([4, 5, 6]);
  });

  it("sliceRanges_shades_the_selected_time_on_both_days_of_the_window", () => {
    const sel = new Set(slicesOf(T("2026-12-31T15:00:00Z"), T("2026-12-31T16:00:00Z")));
    expect(sliceRanges(sel, T("2026-12-31T14:00:00Z"), T("2027-01-02T14:00:00Z"))).toEqual([
      { from: T("2026-12-31T15:00:00Z"), to: T("2026-12-31T16:00:00Z") },
      { from: T("2027-01-01T15:00:00Z"), to: T("2027-01-01T16:00:00Z") },
    ]);
  });
});
