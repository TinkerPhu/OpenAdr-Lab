import { Typography } from "@mui/material";
import { HourStrip } from "./HourStrip";
import type { HourLimits } from "../api/types";

const hhmm = (iso: string) => new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/**
 * The import limits a round publishes (`steering_limits::split`), hour by hour: what the fleet is
 * held to, each VEN's share (with `common`, the one cap every VEN shares), and the excess no VEN
 * had room for. Every number is the BFF's.
 */
export function LimitsTable({ hours, testId, common = false }: { hours: HourLimits[]; testId: string; common?: boolean }) {
  if (hours.length === 0) {
    return (
      <Typography variant="body2" data-testid={`${testId}-none`}>
        No hour is above the target by more than the threshold, so no limit changes.
      </Typography>
    );
  }
  const vens = [...new Set(hours.flatMap((h) => h.limits.map((l) => l.ven)))].sort();
  const kw = (v: number | undefined) => (v === undefined ? "—" : v.toFixed(1));
  return (
    <HourStrip
      testId={testId}
      minCellWidth={52}
      columns={hours.map((h) => ({ start: h.start, testId: `${testId}-${hhmm(h.start)}` }))}
      rows={[
        { label: "Fleet limit kW", cell: (i) => kw(hours[i].fleetLimitKw) },
        ...(common
          ? [{ label: "Every VEN kW", testId: `${testId}-common`, cell: (i: number) => kw(hours[i].limits[0]?.limitKw) }]
          : []),
        ...(common ? [] : vens).map((ven) => ({
          label: `${ven} kW`,
          testId: `${testId}-ven-${ven}`,
          cell: (i: number) => kw(hours[i].limits.find((l) => l.ven === ven)?.limitKw),
        })),
        { label: "No room for kW", testId: `${testId}-no-room`, cell: (i) => (hours[i].shortfallKw > 0 ? kw(hours[i].shortfallKw) : "—") },
      ]}
    />
  );
}
