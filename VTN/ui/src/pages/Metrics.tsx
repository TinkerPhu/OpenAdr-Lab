import { useMemo } from "react";
import { Stack } from "@mui/material";
import { useMetrics } from "../api/hooks";
import { parsePrometheusText } from "@lab/ui/prometheus";
import { MetricTable, NoMetrics, metricsByName } from "@lab/ui/MetricTable";
import { PageHeading } from "@lab/ui/PageHeading";

export function MetricsPage() {
  const { data: raw = "", dataUpdatedAt } = useMetrics();

  const byName = useMemo(() => metricsByName(parsePrometheusText(raw)), [raw]);

  return (
    <Stack spacing={2}>
      <PageHeading title="Metrics" id="metrics" dataUpdatedAt={dataUpdatedAt} refresh="auto-refresh 10s" />

      {byName.size === 0 && <NoMetrics />}

      {Array.from(byName.entries()).map(([name, rows]) => (
        <MetricTable key={name} name={name} rows={rows} />
      ))}
    </Stack>
  );
}
