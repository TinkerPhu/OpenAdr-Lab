import { Alert, Chip, Stack, Typography } from "@mui/material";
import { useWeather } from "../api/hooks";
import { WeatherRawPanel } from "../components/weather/WeatherRawPanel";
import { WeatherDerivedPanel } from "../components/weather/WeatherDerivedPanel";
import { ForecastSourcePanel } from "../components/weather/ForecastSourcePanel";
import { LocationGuardAlert, PvModelPanel } from "../components/weather/PvModelPanel";

export function WeatherPage() {
  const { data, isLoading } = useWeather();

  return (
    <div data-testid="weather-page">
      <Stack direction="row" spacing={2} alignItems="center" sx={{ mb: 2 }}>
        <Typography variant="h5">Weather</Typography>
        {!isLoading && data && (
          <Chip
            size="small"
            data-testid="weather-source-alive"
            label={data.source_alive ? "Source: Live" : "Source: Offline"}
            color={data.source_alive ? "success" : "default"}
          />
        )}
        {!isLoading && data?.forecast_pin.pinned && data.forecast_pin.until && (
          <Chip
            size="small"
            color="info"
            data-testid="weather-forecast-pin"
            label={`Pinned by the fleet until ${new Date(data.forecast_pin.until).toLocaleTimeString()}`}
            title="An experiment holds the weather forecast and the forecaster's series still: the planner and the simulator use the ones held when the pin began."
          />
        )}
      </Stack>

      {isLoading && <Typography color="text.secondary">Loading…</Typography>}

      {!isLoading && data && Object.keys(data.forecast_sources).length > 0 && (
        <div style={{ marginBottom: 16 }}>
          <ForecastSourcePanel sources={data.forecast_sources} />
        </div>
      )}

      {!isLoading && (!data || data.status === "no_forecast") && (
        <Alert severity="info" data-testid="weather-no-forecast">
          No weather feed configured for this VEN — nothing has been received yet.
        </Alert>
      )}

      {!isLoading && data && data.status !== "no_forecast" && data.raw && (
        <Stack spacing={2}>
          {data.status === "stale" && (
            <Alert severity="warning" data-testid="weather-stale-alert">
              The last received forecast is stale — showing it anyway, but it may not reflect
              current conditions.
            </Alert>
          )}
          <WeatherRawPanel forecast={data.raw} />
          {data.location_guard && <LocationGuardAlert guard={data.location_guard} />}
          {Object.entries(data.pv_model).map(
            ([assetId, card]) => card && <PvModelPanel key={assetId} assetId={assetId} card={card} />,
          )}
          {Object.keys(data.derived).length > 0 ? (
            Object.entries(data.derived).map(([assetId, slots]) => (
              <WeatherDerivedPanel
                key={assetId}
                assetId={assetId}
                slots={slots ?? []}
                snowCoveredNow={data.pv_snow_covered_now}
              />
            ))
          ) : (
            <Alert severity="info" data-testid="weather-derived-unavailable">
              No PV array with a <code>weather:</code> block in this VEN's profile — derived PV
              forecast unavailable.
            </Alert>
          )}
        </Stack>
      )}
    </div>
  );
}
