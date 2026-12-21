import { useMemo, useState } from "react";
import { FormControlLabel, Stack, Switch, Typography } from "@mui/material";
import { useMetrics } from "../api/hooks";
import { parsePrometheusText } from "@lab/ui/prometheus";
import { MetricTable, NoMetrics, metricsByName } from "@lab/ui/MetricTable";
import { PageHeading } from "@lab/ui/PageHeading";

// WP-T7 (docs/history/project_journal.md, search "WP-T"): human labels/grouping for the
// metrics this VEN actually emits (grep-confirmed — VEN/src only calls
// `counter!` for these three names; there is no generic "tasks" or "HTTP"
// category emitted today, despite the plan doc's original sketch naming
// them speculatively). Any metric not listed here (including anything a
// future WP adds) falls back to the "Other" group under its raw name —
// grouping degrades gracefully instead of hiding unrecognized metrics.
const METRIC_META: Record<string, { group: string; label: string }> = {
  poll_success_total: { group: "VTN Polling", label: "Poll successes" },
  poll_error_total: { group: "VTN Polling", label: "Poll failures" },
  reports_sent_total: { group: "Reports", label: "Reports sent" },
};

const GROUP_ORDER = ["VTN Polling", "Reports", "Other"];

function metaFor(name: string): { group: string; label: string } {
  return METRIC_META[name] ?? { group: "Other", label: name };
}

export function MetricsPage() {
  const { data: raw = "", dataUpdatedAt } = useMetrics();
  const [rawView, setRawView] = useState(false);

  const byName = useMemo(() => metricsByName(parsePrometheusText(raw)), [raw]);

  const grouped = useMemo(() => {
    const byGroup = new Map<string, string[]>();
    for (const name of byName.keys()) {
      const { group } = metaFor(name);
      const names = byGroup.get(group) ?? [];
      names.push(name);
      byGroup.set(group, names);
    }
    return GROUP_ORDER.filter((g) => byGroup.has(g)).map((g) => ({
      group: g,
      names: (byGroup.get(g) ?? []).sort(),
    }));
  }, [byName]);

  return (
    <Stack spacing={2}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <PageHeading title="Metrics" id="metrics" dataUpdatedAt={dataUpdatedAt} refresh="auto-refresh 10s" />
        <FormControlLabel
          control={
            <Switch
              data-testid="metrics-raw-toggle"
              checked={rawView}
              onChange={(e) => setRawView(e.target.checked)}
            />
          }
          label="Raw view"
        />
      </Stack>

      {byName.size === 0 && <NoMetrics />}

      {byName.size > 0 && rawView && (
        <Stack spacing={2} data-testid="metrics-raw-view">
          {Array.from(byName.keys())
            .sort()
            .map((name) => (
              <MetricTable key={name} name={name} rows={byName.get(name) ?? []} />
            ))}
        </Stack>
      )}

      {byName.size > 0 && !rawView && (
        <Stack spacing={3} data-testid="metrics-grouped-view">
          {grouped.map(({ group, names }) => (
            <Stack key={group} spacing={1}>
              <Typography variant="h6" data-testid={`metrics-group-${group}`}>
                {group}
              </Typography>
              <Stack spacing={2}>
                {names.map((name) => (
                  <MetricTable
                    key={name}
                    name={name}
                    label={metaFor(name).label}
                    rows={byName.get(name) ?? []}
                  />
                ))}
              </Stack>
            </Stack>
          ))}
        </Stack>
      )}
    </Stack>
  );
}
