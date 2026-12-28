import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { BrowserRouter } from "react-router-dom";
import { describe, it, expect, vi } from "vitest";
import { WeatherPage } from "../pages/Weather";
import { useWeather } from "../api/hooks";
import type {
  PvModelCard,
  WeatherForecast,
  WeatherPvForecastSlot,
  WeatherResponse,
} from "../api/types";

vi.mock("../api/hooks", () => ({
  useWeather: vi.fn(),
}));

const mockRawForecast: WeatherForecast = {
  source_id: "srf_meteo",
  location: { latitude_deg: 46.9480, longitude_deg: 7.4474 },
  fetched_at: "2026-07-19T05:54:48Z",
  samples: [
    {
      valid_at: "2026-07-19T06:00:00Z",
      age_h: 1,
      temperature_c: 16.0,
      ghi_w_m2: 97.0,
      wind_speed_kmh: 4.0,
      rain_prob_pct: 14.0,
      new_snowfall_cm: null,
      sky_condition: "partly_cloudy",
      irradiance_variability: 0.6,
    },
  ],
};

const mockDerivedSlots: WeatherPvForecastSlot[] = [
  {
    valid_at: "2026-07-19T06:00:00Z",
    forecast_ac_kw: 0.42,
    snow_covered: false,
    snow_free_ac_kw: 0.42,
    snow_possible: false,
  },
];

/** A fitted card: two constants left to their defaults, a horizon of 72 bands. */
const mockCard: PvModelCard = {
  model_version: "pv-2026-12-27",
  defaulted: ["albedo", "direct_share.other"],
  params: {
    rated_kwp: 14.1,
    geometry: { tilt_deg: 19.75, azimuth_deg: 265.73 },
    performance_ratio: 0.783,
    temp_coeff_pct_per_c: -0.42,
    ac_limit_kw: null,
    snow: { snowfall_trigger_cm: 0.2, clear_threshold_c: 1.5, covered_output_fraction: 0 },
    model: {
      sky_diffuse_factor: 0.8,
      albedo: 0.2,
      kt_mid: 0.4975,
      kt_width: 0.0871,
      direct_share: {
        clear: 1,
        mostly_clear: 0.97,
        partly_cloudy: 0.77,
        overcast: 0.22,
        rain: 0,
        other: 0.8,
      },
    },
    horizon: {
      bands: Array.from({ length: 72 }, (_, i) => ({ low_deg: i % 10, high_deg: (i % 10) + 3 })),
      near_obstacles: {
        from_azimuth_deg: 60,
        to_azimuth_deg: 200,
        transmittance_summer: 0.364,
        transmittance_winter: 0.195,
      },
    },
  },
};

const NOT_PINNED: WeatherResponse["forecast_pin"] = {
  pinned: false,
  since: null,
  until: null,
  weather_issued_at: null,
};

/** A loaded `useWeather` result whose data is exactly the wire type (not pinned unless given). */
function weatherResult(
  data: Omit<WeatherResponse, "forecast_pin"> & Partial<Pick<WeatherResponse, "forecast_pin">>,
): ReturnType<typeof useWeather> {
  return {
    data: { forecast_pin: NOT_PINNED, ...data },
    isLoading: false,
  } as ReturnType<typeof useWeather>;
}

function renderWeather() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={queryClient}>
      <BrowserRouter>
        <WeatherPage />
      </BrowserRouter>
    </QueryClientProvider>,
  );
}

describe("WeatherPage", () => {
  it("shows a no-forecast empty state when no weather feed is configured", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "no_forecast",
        is_fresh: false,
        source_alive: false,
        raw: null,
        derived: {},
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-no-forecast")).toBeVisible();
    expect(screen.queryByTestId("weather-raw-panel")).not.toBeInTheDocument();
  });

  it("shows raw and derived panels when both are available and fresh", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-raw-panel")).toBeVisible();
    expect(screen.getByTestId("weather-derived-panel")).toBeVisible();
    expect(screen.queryByTestId("weather-stale-alert")).not.toBeInTheDocument();
    expect(screen.queryByTestId("weather-pv-snow-now")).not.toBeInTheDocument();
  });

  it("says so when the PV asset concludes its panels are covered with snow right now", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: [{ ...mockDerivedSlots[0], snow_covered: true, forecast_ac_kw: 0 }] },
        pv_snow_covered_now: true,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-pv-snow-now")).toHaveTextContent(/snow/i);
  });

  it("shows a stale warning without hiding the raw forecast", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "stale",
        is_fresh: false,
        source_alive: true,
        raw: mockRawForecast,
        derived: {},
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-stale-alert")).toBeVisible();
    expect(screen.getByTestId("weather-raw-panel")).toBeVisible();
  });

  it("shows a derived-unavailable message when raw is present but no PV config exists", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: {},
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-raw-panel")).toBeVisible();
    expect(screen.getByTestId("weather-derived-unavailable")).toBeVisible();
    expect(screen.queryByTestId("weather-derived-panel")).not.toBeInTheDocument();
  });

  it("shows a live source chip when source_alive is true", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-source-alive")).toHaveTextContent("Source: Live");
  });

  it("shows that the fleet has pinned the forecast inputs, and until when", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
        forecast_pin: {
          pinned: true,
          since: "2026-12-28T09:00:00Z",
          until: "2026-12-28T11:00:00Z",
          weather_issued_at: "2026-12-28T08:10:00Z",
        },
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-forecast-pin")).toHaveTextContent(
      `Pinned by the fleet until ${new Date("2026-12-28T11:00:00Z").toLocaleTimeString()}`,
    );
  });

  it("shows no pin chip while the forecast inputs are live", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.queryByTestId("weather-forecast-pin")).not.toBeInTheDocument();
  });

  it("shows an offline source chip when source_alive is false, independent of forecast freshness", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: false,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("weather-source-alive")).toHaveTextContent("Source: Offline");
  });

  it("shows the forecaster as the source in use, with its model and the age of the newest message", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {
          "pv/pv": {
            source: "forecaster",
            model_version: "pv-2026-12-27",
            age_s: 720,
            valid_until: "2026-07-19T07:30:00Z",
            rejected_reason: null,
            rejected_at: null,
          },
          base_load: {
            source: "in_process",
            model_version: null,
            age_s: null,
            valid_until: null,
            rejected_reason: null,
            rejected_at: null,
          },
        },
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("forecast-source-kind-pv/pv")).toHaveTextContent("Forecaster");
    expect(screen.getByTestId("forecast-source-age-pv/pv")).toHaveTextContent("12 min");
    expect(screen.getByTestId("forecast-source-pv/pv")).toHaveTextContent("pv-2026-12-27");
    expect(screen.getByTestId("forecast-source-kind-base_load")).toHaveTextContent("In-process");
    expect(screen.queryByTestId("forecast-source-rejected-pv/pv")).toBeNull();
  });

  it("shows why the newest forecaster message was refused and that the VEN computes its own", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "no_forecast",
        is_fresh: false,
        source_alive: false,
        raw: null,
        derived: {},
        pv_snow_covered_now: false,
        forecast_sources: {
          "pv/pv": {
            source: "in_process",
            model_version: null,
            age_s: null,
            valid_until: null,
            rejected_reason: "unsupported schema_version: 2.0.0",
            rejected_at: "2026-07-19T06:00:00Z",
          },
        },
        pv_model: {},
        location_guard: null,
      }),
    );
    renderWeather();
    expect(screen.getByTestId("forecast-source-kind-pv/pv")).toHaveTextContent("In-process");
    expect(screen.getByTestId("forecast-source-rejected-pv/pv")).toHaveTextContent(
      "unsupported schema_version: 2.0.0",
    );
  });

  it("shows each array's PV model with its constants, the defaults marked, and the horizon", () => {
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({
        status: "ok",
        is_fresh: true,
        source_alive: true,
        raw: mockRawForecast,
        derived: { pv: mockDerivedSlots },
        pv_snow_covered_now: false,
        forecast_sources: {},
        pv_model: { pv: mockCard },
        location_guard: { state: "within", distance_km: 0.3 },
      }),
    );
    renderWeather();
    expect(screen.getByTestId("pv-model-version-pv")).toHaveTextContent("pv-2026-12-27");
    expect(screen.getByTestId("pv-model-constant-pv-kt_mid")).toHaveTextContent("0.4975");
    expect(screen.getByTestId("pv-model-constant-pv-kt_mid")).not.toHaveTextContent("default");
    expect(screen.getByTestId("pv-model-constant-pv-albedo")).toHaveTextContent("default");
    expect(screen.getByTestId("pv-model-horizon-pv")).toHaveTextContent("72 bands");
    expect(screen.getByTestId("pv-model-horizon-pv")).toHaveTextContent("60–200°");
    expect(screen.getByTestId("pv-location-guard")).toHaveTextContent(
      "Forecast location 0.3 km from the position the PV model was fitted at",
    );
  });

  it("says when the forecast location moved away from the fitted position, or no reference is set", () => {
    const base = {
      status: "ok" as const,
      is_fresh: true,
      source_alive: true,
      raw: mockRawForecast,
      derived: { pv: mockDerivedSlots },
      pv_snow_covered_now: false,
      forecast_sources: {},
      pv_model: { pv: { ...mockCard, params: { ...mockCard.params, horizon: null } } },
    };
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({ ...base, location_guard: { state: "moved", distance_km: 62.4 } }),
    );
    const { unmount } = renderWeather();
    expect(screen.getByTestId("pv-location-guard")).toHaveTextContent(
      "Forecast location moved 62.4 km from the position the PV model was fitted at",
    );
    expect(screen.getByTestId("pv-model-horizon-pv")).toHaveTextContent("Flat horizon");
    unmount();
    vi.mocked(useWeather).mockReturnValue(
      weatherResult({ ...base, location_guard: { state: "no_reference" } }),
    );
    renderWeather();
    expect(screen.getByTestId("pv-location-guard")).toHaveTextContent("No fitted-at position set");
  });
});
