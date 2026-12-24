import { useMemo } from "react";
import { Link, Route, Routes } from "react-router-dom";
import { Box, Button, Chip } from "@mui/material";
import { BffApi } from "./api/client";
import { useHealth } from "./api/hooks";
import { DashboardPage } from "./pages/Dashboard";
import { ProgramsPage } from "./pages/Programs";
import { EventsPage } from "./pages/Events";
import { VensPage } from "./pages/Vens";
import { FleetPage } from "./pages/Fleet";
import { SignalsPage } from "./pages/Signals";
import { TariffPage } from "./pages/Tariff";
import { SteeringPage } from "./pages/Steering";
import { ReportsPage } from "./pages/Reports";
import { MetricsPage } from "./pages/Metrics";
import { debugLog } from "@lab/ui/debugLog";
import { BffContext } from "./api/bffContext";
import { AppShell } from "@lab/ui/AppShell";

function HealthChip() {
  const { data, isError, isLoading, fetchStatus, error } = useHealth();
  debugLog("[VTN-UI] HealthChip render:", { isLoading, isError, fetchStatus, data, error: error?.message });
  const vtnOk = data?.vtn?.reachable && data?.vtn?.authOk;
  const status = isError ? "offline" : vtnOk ? "ok" : data ? "degraded" : "unknown";
  const color = status === "ok" ? "success" : status === "offline" ? "error" : status === "degraded" ? "warning" : "default";

  return (
    <Chip
      label={`VTN: ${status}`}
      color={color}
      size="small"
      data-testid="health-status"
      role="status"
      aria-label={`Health status: ${status}`}
    />
  );
}

debugLog("[VTN-UI] Module loaded at", new Date().toISOString());

export default function App() {
  debugLog("[VTN-UI] App render");
  const api = useMemo(() => { debugLog("[VTN-UI] BffApi created"); return new BffApi(); }, []);

  const ctx = useMemo(() => ({ api }), [api]);

  return (
    <BffContext.Provider value={ctx}>
      <AppShell
        title="VTN Dashboard"
        toolbar={
          <>
            <Box sx={{ mx: 1 }}>
              <HealthChip />
            </Box>
          </>
        }
        nav={
          <>
            <Button component={Link} to="/" data-testid="nav-dashboard">
              Dashboard
            </Button>
            <Button component={Link} to="/programs" data-testid="nav-programs">
              Programs
            </Button>
            <Button component={Link} to="/events" data-testid="nav-events">
              Events
            </Button>
            <Button component={Link} to="/vens" data-testid="nav-vens">
              VENs
            </Button>
            <Button component={Link} to="/fleet" data-testid="nav-fleet">
              Fleet
            </Button>
            <Button component={Link} to="/signals" data-testid="nav-signals">
              Signals
            </Button>
            <Button component={Link} to="/tariff" data-testid="nav-tariff">
              Tariff
            </Button>
            <Button component={Link} to="/steering" data-testid="nav-steering">
              Steering
            </Button>
            <Button component={Link} to="/reports" data-testid="nav-reports">
              Reports
            </Button>
            <Button component={Link} to="/metrics" data-testid="nav-metrics">
              Metrics
            </Button>
          </>
        }
      >
        <Routes>
          <Route path="/" element={<DashboardPage />} />
          <Route path="/programs" element={<ProgramsPage />} />
          <Route path="/events" element={<EventsPage />} />
          <Route path="/vens" element={<VensPage />} />
          <Route path="/fleet" element={<FleetPage />} />
          <Route path="/signals" element={<SignalsPage />} />
          <Route path="/tariff" element={<TariffPage />} />
          <Route path="/steering" element={<SteeringPage />} />
          <Route path="/reports" element={<ReportsPage />} />
          <Route path="/metrics" element={<MetricsPage />} />
        </Routes>
      </AppShell>
    </BffContext.Provider>
  );
}
