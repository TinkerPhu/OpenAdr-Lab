import { Grid, Paper, Stack, Typography } from "@mui/material";
import { useHealth, usePrograms, useEvents, useVens, useReports } from "../api/hooks";
import { formatAge } from "../utils/relativeTime";
import { CountCard } from "@lab/ui/CountCard";
import { programLabel } from "@lab/ui/oadrLabels";

export function DashboardPage() {
  const health = useHealth();
  const programs = usePrograms();
  const events = useEvents();
  const vens = useVens();
  const reports = useReports();

  const vtnOk = health.data?.vtn?.reachable && health.data?.vtn?.authOk;
  const healthStatus = health.isError ? "offline" : vtnOk ? "ok" : health.data ? "degraded" : "unknown";

  return (
    <Grid container spacing={2}>
      <Grid item xs={12} md={3}>
        <Paper sx={{ p: 2 }} data-testid="dash-health-card">
          <Typography variant="h6">VTN Health</Typography>
          <Typography data-testid="dash-health-value">{healthStatus}</Typography>
          {health.data && (
            <Stack spacing={0.5} mt={1}>
              <Typography variant="body2" data-testid="dash-health-reachable">
                Reachable: {health.data.vtn.reachable ? "yes" : "no"}
              </Typography>
              <Typography variant="body2" data-testid="dash-health-auth">
                Auth: {health.data.vtn.authOk ? "ok" : "failed"}
              </Typography>
              {health.data.recorder.enabled && (
                <Typography variant="body2" data-testid="dash-health-recorder">
                  Recorder: {health.data.recorder.connected ? "connected" : "disconnected"}
                  {!health.data.recorder.connected &&
                    ` (${health.data.recorder.consecutiveFailures} failed attempt${
                      health.data.recorder.consecutiveFailures === 1 ? "" : "s"
                    })`}
                </Typography>
              )}
              {health.data.fleet.enabled && (
                <Typography variant="body2" data-testid="dash-health-fleet">
                  Fleet: {health.data.fleet.connected ? "connected" : "disconnected"},{" "}
                  {health.data.fleet.vensOnline}/{health.data.fleet.vensKnown} VENs live, last
                  message {formatAge(health.data.fleet.lastMessageAt, new Date())}
                </Typography>
              )}
            </Stack>
          )}
        </Paper>
      </Grid>

      <CountCard title="Programs" items={programs.data} nameOf={programLabel} />

      <CountCard title="VENs" items={vens.data} nameOf={(v) => v.venName ?? v.id} />

      <CountCard title="Events" items={events.data} />

      <CountCard title="Reports" items={reports.data} />
    </Grid>
  );
}
