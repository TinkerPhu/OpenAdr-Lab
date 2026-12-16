import { useMemo, useState } from "react";
import { Box, Paper, Typography } from "@mui/material";
import { CellSideButtons } from "./CellSideButtons";
import {
  CELL_CHART_MIN_WIDTH, CELL_LEFT_SECTION_WIDTH, DEFAULT_WINDOW, EXTENDED_WINDOW, CELL_CHART_HEIGHT_TALL,
  DEFAULT_TICK_INTERVAL_MINUTES, EXTENDED_TICK_INTERVAL_MINUTES,
} from "@lab/ui/chartLayout";
import type { TariffConditions, AssetTimelinePoint } from "./types";
import { GridRatesChart } from "./charts/GridRatesChart";
import type { ZoneDef } from "../../api/types";
import { useTariffs } from "../../api/hooks";
import { buildTariffPricePoints, buildPowerPoints, fillCostRateFromTariffs } from "./tariffBuilders";
import { formatFixedOrDash } from "@lab/ui/unitFormat";

interface GridRatesCellProps {
  snapshot: TariffConditions;
  gridTimeline: AssetTimelinePoint[];
  nowMs: number;
  extended: boolean;
  pinned: boolean;
  zones?: ZoneDef[];
  onTogglePin: () => void;
}

/**
 * Derived signals — cost rate and CO₂ rate, both computed by the VEN as
 * (tariff × grid power). Split out from the combined tariff/rates cell so direct
 * VTN signals (GridTariffCell: tariff + capacity-limit envelope) and VEN-derived
 * ones don't share a diagram — see GridRatesChart's doc comment.
 */
export function GridRatesCell({
  snapshot,
  gridTimeline,
  nowMs,
  extended,
  pinned,
  zones,
  onTogglePin,
}: GridRatesCellProps) {
  const [tall, setTall] = useState(false);
  const window = extended ? EXTENDED_WINDOW : DEFAULT_WINDOW;

  const { data: tariffsData = [] } = useTariffs();

  const tariffTimePoints = useMemo(() => {
    const pricePoints = buildTariffPricePoints(tariffsData);
    const powerPoints = buildPowerPoints(gridTimeline);
    const merged = [...pricePoints, ...powerPoints].sort((a, b) => a.ts - b.ts);
    return fillCostRateFromTariffs(merged, tariffsData);
  }, [gridTimeline, tariffsData]);

  return (
    <Paper
      variant="outlined"
      data-testid="grid-rates-cell"
      sx={{ display: "flex", flexDirection: "row", mb: 1, borderLeft: "4px solid #4e342e" }}
    >
      {/* Left: rate values */}
      <Box sx={{ minWidth: CELL_LEFT_SECTION_WIDTH, px: 1.5, py: 1, display: "flex", flexDirection: "column", gap: 0.5 }}>
        <Typography variant="body2" fontWeight="bold">
          Grid Rates
        </Typography>
        <Typography variant="caption" color="text.secondary" data-testid="rates-total-cost-rate">
          Cost rate: {formatFixedOrDash(snapshot.totalCostRateEurH, 3)} €/h
        </Typography>
        <Typography variant="caption" color="text.secondary" data-testid="rates-total-co2-rate">
          CO₂ rate: {formatFixedOrDash(snapshot.totalCo2RateGH, 1)} g/h
        </Typography>
      </Box>

      {/* Right: derived signals — cost rate + CO2 rate */}
      <Box sx={{ flex: 1, minWidth: CELL_CHART_MIN_WIDTH }}>
        <GridRatesChart
          data={tariffTimePoints}
          nowMs={nowMs}
          hoursBack={window.hoursBack}
          hoursForward={window.hoursForward}
          height={tall ? CELL_CHART_HEIGHT_TALL : undefined}
          zones={zones}
          xAxisTickIntervalMinutes={extended ? EXTENDED_TICK_INTERVAL_MINUTES : DEFAULT_TICK_INTERVAL_MINUTES}
        />
      </Box>

      <CellSideButtons
        testIdPrefix="grid-rates-cell"
        pinned={pinned}
        onTogglePin={onTogglePin}
        tall={tall}
        onToggleTall={() => setTall((v) => !v)}
      />
    </Paper>
  );
}
