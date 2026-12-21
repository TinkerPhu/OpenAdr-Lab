import { Paper, Stack, Typography } from "@mui/material";
import { useCapacityCurves } from "../api/hooks";
import { PageHeading } from "@lab/ui/PageHeading";
import { CapacityForecastChart } from "../components/controller/charts/CapacityForecastChart";

/** BL-flexibility-capacity-forecast: Diagnostics page for the
 * sustained-commitment power/duration/energy capacity curves — a distinct
 * signal from the instantaneous "Site Headroom" chart on the Dashboard, see
 * `openspec/changes/flexibility-capacity-forecast/design.md`. */
export function CapacityForecastPage() {
  const { data: curves = null, dataUpdatedAt } = useCapacityCurves();

  return (
    <Stack spacing={2}>
      <PageHeading title="Capacity Forecast" id="capacity-forecast" dataUpdatedAt={dataUpdatedAt} refresh="auto-refresh 10s">
        <Typography variant="body2" color="text.secondary" sx={{ mt: 1 }}>
          If the site committed now to sustained maximum import (or export), how does the
          achievable power step down over elapsed time, and how much energy is behind it — distinct
          from the instantaneous Site Headroom chart on the Dashboard, which only describes the
          current instant.
        </Typography>
      </PageHeading>

      <Paper sx={{ p: 2 }}>
        <CapacityForecastChart curves={curves} height={320} />
      </Paper>
    </Stack>
  );
}
