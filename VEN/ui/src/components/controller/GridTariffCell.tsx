import { useMemo, useState } from "react";
import { Box, Paper, Typography } from "@mui/material";
import { CellSideButtons } from "./CellSideButtons";
import {
  CELL_CHART_MIN_WIDTH, CELL_LEFT_SECTION_WIDTH, DEFAULT_WINDOW, EXTENDED_WINDOW, CELL_CHART_HEIGHT_TALL,
  DEFAULT_TICK_INTERVAL_MINUTES, EXTENDED_TICK_INTERVAL_MINUTES,
} from "@lab/ui/chartLayout";
import type { TariffConditions, AssetTimelinePoint } from "./types";
import { TariffEnvelopeChart } from "./charts/TariffEnvelopeChart";
import type { ZoneDef } from "../../api/types";
import { useTariffs, useCapacitySchedule } from "../../api/hooks";
import {
  buildTariffPricePoints, buildCapacityLimitPoints, buildPowerPoints, fillCostRateFromTariffs,
} from "./tariffBuilders";
import { formatFixedOrDash } from "@lab/ui/unitFormat";

interface GridTariffCellProps {
  snapshot: TariffConditions;
  gridTimeline: AssetTimelinePoint[];
  nowMs: number;
  extended: boolean;
  pinned: boolean;
  zones?: ZoneDef[];
  onTogglePin: () => void;
}

export function GridTariffCell({
  snapshot,
  gridTimeline,
  nowMs,
  extended,
  pinned,
  zones,
  onTogglePin,
}: GridTariffCellProps) {
  const [tall, setTall] = useState(false);
  const window = extended ? EXTENDED_WINDOW : DEFAULT_WINDOW;

  const { data: tariffsData = [] } = useTariffs();
  const { data: capacityScheduleData = [] } = useCapacitySchedule();

  const tariffTimePoints = useMemo(() => {
    const pricePoints = buildTariffPricePoints(tariffsData);
    const capacityPoints = buildCapacityLimitPoints(capacityScheduleData);
    const powerPoints = buildPowerPoints(gridTimeline);
    const merged = [...pricePoints, ...capacityPoints, ...powerPoints].sort((a, b) => a.ts - b.ts);
    return fillCostRateFromTariffs(merged, tariffsData);
  }, [gridTimeline, tariffsData, capacityScheduleData]);

  return (
    <Paper
      variant="outlined"
      data-testid="grid-tariff-cell"
      sx={{ display: "flex", flexDirection: "row", mb: 1, borderLeft: "4px solid #37474f" }}
    >
      {/* Left: tariff values */}
      <Box sx={{ minWidth: CELL_LEFT_SECTION_WIDTH, px: 1.5, py: 1, display: "flex", flexDirection: "column", gap: 0.5 }}>
        <Typography variant="body2" fontWeight="bold">
          Tariff &amp; Envelope
        </Typography>
        <Typography variant="caption" color="text.secondary" data-testid="tariff-import-price">
          Import: {formatFixedOrDash(snapshot.importPriceEurKwh, 4)} €/kWh
        </Typography>
        <Typography variant="caption" color="text.secondary" data-testid="tariff-export-price">
          Export: {formatFixedOrDash(snapshot.exportPriceEurKwh, 4)} €/kWh
        </Typography>
        <Typography variant="caption" color="text.secondary" data-testid="tariff-co2">
          CO₂eq: {formatFixedOrDash(snapshot.co2GKwh, 1)} g/kWh
        </Typography>
        <Typography variant="caption" color="text.secondary" data-testid="tariff-total-cost-rate">
          Cost rate: {formatFixedOrDash(snapshot.totalCostRateEurH, 3)} €/h
        </Typography>
      </Box>

      {/* Right: direct VTN signals — tariff + capacity-limit envelope */}
      <Box sx={{ flex: 1, minWidth: CELL_CHART_MIN_WIDTH }}>
        <TariffEnvelopeChart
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
        testIdPrefix="grid-tariff-cell"
        pinned={pinned}
        onTogglePin={onTogglePin}
        tall={tall}
        onToggleTall={() => setTall((v) => !v)}
      />
    </Paper>
  );
}
