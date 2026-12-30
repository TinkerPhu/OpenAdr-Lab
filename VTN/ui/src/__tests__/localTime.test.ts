import { describe, expect, it } from "vitest";
import {
  localDayKey,
  localHhmm,
  localHourLabel,
  localHourOfDay,
  localStamp,
  localTimeTick,
  localWallClockTicks,
} from "@lab/ui/localTime";
import { roundedTimeTicks } from "@lab/ui/axisDomain";

// The UI tests run in Europe/Zurich (vite.config.ts `test.env.TZ`): UTC+1 in winter, UTC+2 in summer.
const at = (iso: string) => Date.parse(iso);

describe("localTime", () => {
  it("localHhmm_and_localHourLabel_read_the_local_clock_not_utc", () => {
    expect(localHhmm("2026-12-30T20:13:00Z")).toBe("21:13");
    expect(localHourLabel("2026-12-30T22:00:00Z")).toBe("23");
    expect(localHourLabel("2026-12-30T22:30:00Z")).toBe("23:30");
    expect(localHourOfDay("2026-12-30T22:30:00Z")).toBe(23.5);
    expect(localDayKey("2026-12-30T23:00:00Z")).toBe("2026-12-31");
  });

  it("localStamp_names_the_zone_offset_in_force", () => {
    expect(localStamp(at("2026-12-30T20:13:00Z"))).toBe("2026-12-30 21:13 UTC+1");
    expect(localStamp(at("2026-07-01T20:13:00Z"))).toBe("2026-07-01 22:13 UTC+2");
  });

  it("localTimeTick_names_the_day_at_local_midnight_and_the_time_otherwise", () => {
    expect(localTimeTick(at("2026-12-30T23:00:00Z"))).not.toMatch(/^\d\d:\d\d$/);
    expect(localTimeTick(at("2026-12-30T23:00:00Z"))).toContain("31");
    expect(localTimeTick(at("2026-12-31T05:00:00Z"))).toBe("06:00");
  });

  it("localWallClockTicks_ticks_six_hourly_on_local_hours_not_utc_ones", () => {
    const ticks = localWallClockTicks(at("2026-12-30T20:10:00Z"), at("2026-12-31T20:10:00Z"), 360);
    expect(ticks.map(localHhmm)).toEqual(["00:00", "06:00", "12:00", "18:00"]);
    expect(roundedTimeTicks(at("2026-12-30T20:10:00Z"), at("2026-12-31T20:10:00Z"), 360)).toEqual(ticks);
  });

  it("localWallClockTicks_stays_on_round_local_hours_across_a_clock_change", () => {
    // 29 March 2026: clocks go from 02:00 to 03:00 in Zurich.
    const ticks = localWallClockTicks(at("2026-03-28T23:00:00Z"), at("2026-03-29T22:00:00Z"), 360);
    expect(ticks.map(localHhmm)).toEqual(["00:00", "06:00", "12:00", "18:00", "00:00"].slice(0, ticks.length));
    expect(ticks.every((t) => localHhmm(t).endsWith(":00"))).toBe(true);
  });
});
