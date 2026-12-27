import {
  Alert,
  Box,
  Chip,
  Paper,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableRow,
  Typography,
} from "@mui/material";
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { LocationGuard, PvForecastParams, PvModelCard } from "../../api/types";
import { CELL_CHART_HEIGHT } from "@lab/ui/chartLayout";
import { niceAxis, tickFormatterForStep } from "@lab/ui/axisDomain";

/** The constants the card lists, by their profile (`weather:` block) names: the same names the
 * `defaulted` list uses, so a row is marked "default" exactly when the profile leaves it out. */
const CONSTANTS: { name: string; label: string; value: (p: PvForecastParams) => number | null }[] = [
  { name: "rated_kwp", label: "Rated power (kWp)", value: (p) => p.rated_kwp },
  { name: "tilt_deg", label: "Tilt (°)", value: (p) => p.geometry.tilt_deg },
  { name: "azimuth_deg", label: "Azimuth (°)", value: (p) => p.geometry.azimuth_deg },
  { name: "performance_ratio", label: "Performance ratio", value: (p) => p.performance_ratio },
  { name: "temp_coeff_pct_per_c", label: "Temperature coefficient (%/°C)", value: (p) => p.temp_coeff_pct_per_c },
  { name: "ac_limit_kw", label: "AC limit (kW)", value: (p) => p.ac_limit_kw },
  { name: "sky_diffuse_factor", label: "Sky diffuse factor", value: (p) => p.model.sky_diffuse_factor },
  { name: "albedo", label: "Ground albedo", value: (p) => p.model.albedo },
  { name: "kt_mid", label: "Direct share: clear-sky index midpoint", value: (p) => p.model.kt_mid },
  { name: "kt_width", label: "Direct share: clear-sky index width", value: (p) => p.model.kt_width },
  ...(["clear", "mostly_clear", "partly_cloudy", "overcast", "rain", "other"] as const).map((sky) => ({
    name: `direct_share.${sky}`,
    label: `Direct share: ${sky.replace("_", " ")}`,
    value: (p: PvForecastParams) => p.model.direct_share[sky],
  })),
  { name: "snowfall_trigger_cm", label: "Snowfall that covers (cm)", value: (p) => p.snow.snowfall_trigger_cm },
  { name: "clear_threshold_c", label: "Melt threshold (°C)", value: (p) => p.snow.clear_threshold_c },
];

/** One PV array's model: version, every constant in force (defaults marked), and its terrain
 * horizon as the lowest and highest obstacle elevation per 5° of azimuth. */
export function PvModelPanel({ assetId, card }: { assetId: string; card: PvModelCard }) {
  const defaulted = new Set(card.defaulted);
  return (
    <Paper variant="outlined" sx={{ p: 2 }} data-testid="pv-model-panel" data-asset-id={assetId}>
      <Stack direction="row" spacing={1} alignItems="center" sx={{ mb: 1 }}>
        <Typography variant="subtitle1">PV model · {assetId}</Typography>
        <Chip size="small" label={card.model_version} data-testid={`pv-model-version-${assetId}`} />
      </Stack>
      <Stack direction={{ xs: "column", md: "row" }} spacing={2}>
        <Table size="small" sx={{ maxWidth: 520 }}>
          <TableBody>
            {CONSTANTS.map((c) => {
              const v = c.value(card.params);
              return (
                <TableRow key={c.name} data-testid={`pv-model-constant-${assetId}-${c.name}`}>
                  <TableCell>{c.label}</TableCell>
                  <TableCell align="right">{v === null ? "none" : String(v)}</TableCell>
                  <TableCell>
                    {defaulted.has(c.name) && <Chip size="small" variant="outlined" label="default" />}
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
        <Box sx={{ flex: 1, minWidth: 0 }} data-testid={`pv-model-horizon-${assetId}`}>
          <HorizonView params={card.params} />
        </Box>
      </Stack>
    </Paper>
  );
}

function HorizonView({ params }: { params: PvForecastParams }) {
  const h = params.horizon;
  if (!h) {
    return (
      <Typography variant="body2" color="text.secondary">
        Flat horizon (default): no terrain or obstacles shade the array.
      </Typography>
    );
  }
  const step = 360 / h.bands.length;
  const data = h.bands.map((b, i) => ({ azimuthDeg: i * step, lowDeg: b.low_deg, highDeg: b.high_deg }));
  const axis = niceAxis([0, Math.max(...data.map((d) => d.highDeg), 1)]);
  const near = h.near_obstacles;
  return (
    <>
      <Typography variant="body2" color="text.secondary">
        Terrain horizon, {h.bands.length} bands of {step}° from north: the sun shades the array fully
        below the lower line and not at all above the upper one.
        {near &&
          ` Near obstacles ${near.from_azimuth_deg}–${near.to_azimuth_deg}° let ${Math.round(
            near.transmittance_summer * 100,
          )} % of the direct light through in summer, ${Math.round(near.transmittance_winter * 100)} % in winter.`}
      </Typography>
      <ResponsiveContainer width="100%" height={CELL_CHART_HEIGHT}>
        <LineChart data={data} margin={{ top: 4, right: 12, left: 0, bottom: 0 }}>
          <CartesianGrid strokeDasharray="3 3" opacity={0.3} />
          <XAxis dataKey="azimuthDeg" type="number" domain={[0, 360]} ticks={[0, 90, 180, 270, 360]} unit="°" tick={{ fontSize: 11 }} />
          <YAxis domain={axis.domain} ticks={axis.ticks} tickFormatter={tickFormatterForStep(axis.step)} unit="°" tick={{ fontSize: 11 }} width={48} />
          <Tooltip labelFormatter={(az: number) => `Azimuth ${az}°`} />
          <Line type="stepAfter" dataKey="lowDeg" name="lowest obstacle" stroke="#795548" dot={false} isAnimationActive={false} />
          <Line type="stepAfter" dataKey="highDeg" name="highest obstacle" stroke="#FF9800" dot={false} isAnimationActive={false} />
        </LineChart>
      </ResponsiveContainer>
    </>
  );
}

/** How the forecast's location relates to the position the PV constants were fitted at. */
export function LocationGuardAlert({ guard }: { guard: LocationGuard }) {
  const view =
    guard.state === "no_reference"
      ? {
          severity: "info" as const,
          text: "No fitted-at position set on this host (PV_FIT_REFERENCE_LAT_DEG / _LON_DEG): the location guard is off.",
        }
      : guard.state === "within"
        ? {
            severity: "success" as const,
            text: `Forecast location ${guard.distance_km.toFixed(1)} km from the position the PV model was fitted at.`,
          }
        : {
            severity: "warning" as const,
            text: `Forecast location moved ${guard.distance_km.toFixed(1)} km from the position the PV model was fitted at: the constants may not fit this site. Refit, or check the weather feed's location.`,
          };
  return (
    <Alert severity={view.severity} data-testid="pv-location-guard">
      {view.text}
    </Alert>
  );
}
