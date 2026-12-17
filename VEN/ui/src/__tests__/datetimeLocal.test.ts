import { afterEach, describe, expect, it, vi } from "vitest";
import { fmtDate, localInputValueInHours } from "../utils/datetimeLocal";

describe("fmtDate", () => {
  it("shows a wire timestamp on a 24-hour clock in every view", () => {
    // 13:05 local time: a 12-hour locale would render "01:05 PM".
    const iso = new Date(2026, 6, 12, 13, 5).toISOString();
    expect(fmtDate(iso)).toContain("13:05");
    expect(fmtDate(iso)).not.toMatch(/PM/i);
  });
});

describe("localInputValueInHours", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("is the datetime-local value the given number of hours from now", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 6, 12, 10, 30));
    expect(localInputValueInHours(4)).toBe("2026-07-12T14:30");
    expect(localInputValueInHours(0)).toBe("2026-07-12T10:30");
  });
});
