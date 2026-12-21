import { useMemo } from "react";
import { Stack } from "@mui/material";
import { useMetrics } from "../api/hooks";
import { parsePrometheusText } from "@lab/ui/prometheus";
import { MetricTable, MetricsHeading, NoMetrics, metricsByName } from "@lab/ui/MetricTable";

export function MetricsPage() {
  const { data: raw = "", dataUpdatedAt } = useMetrics();

  const byName = useMemo(() => metricsByName(parsePrometheusText(raw)), [raw]);

  return (
    <Stack spacing={2}>
      <MetricsHeading dataUpdatedAt={dataUpdatedAt} />

      {byName.size === 0 && <NoMetrics />}

      {Array.from(byName.entries()).map(([name, rows]) => (
        <MetricTable key={name} name={name} rows={rows} />
      ))}
    </Stack>
  );
}
