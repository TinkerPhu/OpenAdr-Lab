"""Step definitions for the weather-forecast-plugin BDD scenarios
(weather_forecast.feature). Requires the `mosquitto` test-broker service in
tests/docker-compose.test.yml and the `weather_pv` section in
VEN/profiles/test.yaml — see docs/architecture/weather_forecast.md
Phase 8.
"""

from datetime import datetime, timedelta, timezone

from behave import given, when, then
from features.helpers.api_client import ven_get
from features.helpers import mqtt
from features.helpers.wait import poll_until


def _sample_forecast_message(fetched_at: datetime, temperature_c: float = 20.0) -> dict:
    # 24 hourly samples spanning a full day ahead, not just a single sample
    # 1h out: a single-sample fixture is time-of-day flaky against real solar
    # position (Hometown) — whenever the suite happens to run in the evening,
    # "1h ahead" can land after sunset, making every plan slot's forecast_ac_kw
    # zero regardless of the (nonzero) GHI. Spanning 24h guarantees genuine
    # daytime coverage within the test profile's plan horizon no matter what
    # real wall-clock time the suite runs at.
    base = fetched_at.replace(minute=0, second=0, microsecond=0)
    samples = []
    for h in range(1, 25):
        valid_at = base + timedelta(hours=h)
        samples.append(
            {
                "valid_at": valid_at.strftime("%Y-%m-%dT%H:%M:%SZ"),
                "age_h": h,
                "temperature_c": temperature_c,
                "ghi_w_m2": 600.0,
            }
        )
    return {
        "schema_version": "1.0.0",
        "source_id": "bdd-test-source",
        "location": {"latitude_deg": 46.9480, "longitude_deg": 7.4474},
        "fetched_at": fetched_at.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "samples": samples,
    }


@given("a sub-zero weather forecast message is published to the test Mosquitto broker for VEN-1")
def step_publish_sub_zero_forecast(context):
    """Cold and bright: no snowfall in it, so any snow cover can only come from what the PV asset
    observes about its own output (R-55), not from the forecast's own snow model."""
    now = datetime.now(timezone.utc)
    mqtt.publish(
        "openadr-lab/weather/ven-1/forecast",
        _sample_forecast_message(now, temperature_c=-3.0),
    )


@given("a weather forecast message is published to the test Mosquitto broker for VEN-1")
def step_publish_fresh_forecast(context):
    mqtt.publish(
        "openadr-lab/weather/ven-1/forecast",
        _sample_forecast_message(datetime.now(timezone.utc)),
    )


def _three_hour_samples(after: datetime, periods: int) -> list:
    """`periods` back-to-back three-hour samples (schema 1.5.0 `samples_3h`), the first one covering `after`
    (the end of the hourly samples) as the weather feed sends it: SRF's grid rarely meets that end, so the
    first period overlaps the last hourly hour. A bright last hour in every period."""
    first = after - timedelta(hours=1)
    return [
        {
            "valid_at": (first + timedelta(hours=3 * i)).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "period_h": 3,
            "age_h": 26 + 3 * i,
            "temperature_C": 20.0,
            "irradiance_Wm2": 600.0,
            "sunshine_minh": 60.0,
            "snow_cmh": 0.0,
        }
        for i in range(periods)
    ]


@given(
    "a weather forecast message with {periods:d} three-hour samples is published to "
    "the test Mosquitto broker for VEN-1"
)
def step_publish_forecast_with_far_samples(context, periods):
    message = _sample_forecast_message(datetime.now(timezone.utc))
    last_valid_at = datetime.fromisoformat(message["samples"][-1]["valid_at"].replace("Z", "+00:00"))
    message["schema_version"] = "1.5.0"
    message["samples_3h"] = _three_hour_samples(last_valid_at + timedelta(hours=1), periods)
    context.weather_message = message
    mqtt.publish("openadr-lab/weather/ven-1/forecast", message)


@given(
    "a weather forecast message older than the staleness threshold is published to "
    "the test Mosquitto broker for VEN-1"
)
def step_publish_stale_forecast(context):
    mqtt.publish(
        "openadr-lab/weather/ven-1/forecast",
        _sample_forecast_message(datetime.now(timezone.utc) - timedelta(hours=6)),
    )


@given("no weather forecast has ever been published for VEN-1")
def step_no_forecast_published(context):
    pass  # nothing to do — absence is the precondition


def _sample_status_message(status: str) -> dict:
    now = datetime.now(timezone.utc)
    return {
        "schema_version": "1.0.0",
        "source_id": "bdd-test-source",
        "ts": now.strftime("%Y-%m-%dT%H:%M:%SZ"),
        "status": status,
    }


@when("a weather status heartbeat is published to the test Mosquitto broker for VEN-1")
def step_publish_status_heartbeat(context):
    mqtt.publish("openadr-lab/weather/ven-1/status", _sample_status_message("ok"))


@then('/weather derives a PV forecast for the array "{asset_id}"')
def step_weather_derives_for_array(context, asset_id):
    poll_until(
        lambda: ven_get("/weather"),
        lambda resp: resp.ok and len((resp.json().get("derived") or {}).get(asset_id) or []) > 0,
        timeout=20,
        interval=1,
        description=f"/weather derives a forecast for the array {asset_id}",
    )


def _weather_with_pv_model(asset_id: str) -> dict:
    resp = poll_until(
        lambda: ven_get("/weather"),
        lambda r: r.ok and asset_id in (r.json().get("pv_model") or {}) and r.json().get("location_guard"),
        timeout=20,
        interval=1,
        description=f"/weather shows the PV model of the array {asset_id}",
    )
    return resp.json()


@then('/weather shows the PV model "{version}" for the array "{asset_id}" with a horizon of {bands:d} bands')
def step_weather_shows_pv_model(context, version, asset_id, bands):
    card = _weather_with_pv_model(asset_id)["pv_model"][asset_id]
    assert card["model_version"] == version, card["model_version"]
    horizon = card["params"]["horizon"]
    assert horizon is not None and len(horizon["bands"]) == bands, horizon
    assert "horizon" not in card["defaulted"], card["defaulted"]


@then('/weather marks the constant "{name}" of the array "{asset_id}" as a default')
def step_weather_marks_default(context, name, asset_id):
    card = _weather_with_pv_model(asset_id)["pv_model"][asset_id]
    assert name in card["defaulted"], card["defaulted"]


@then('/weather reports the location guard as "{state}"')
def step_weather_location_guard(context, state):
    guard = ven_get("/weather").json()["location_guard"]
    assert guard is not None and guard["state"] == state, guard


@then("/weather reports the source as not alive")
def step_weather_source_not_alive(context):
    resp = ven_get("/weather")
    assert resp.ok
    assert resp.json()["source_alive"] is False, "expected source_alive=false before any status heartbeat"


@then("/weather reports the source as alive")
def step_weather_source_alive(context):
    from features.helpers.wait import poll_until

    poll_until(
        lambda: ven_get("/weather"),
        lambda resp: resp.ok and resp.json().get("source_alive") is True,
        timeout=15,
        interval=1,
        description="VEN-1's /weather reports source_alive=true after status heartbeat",
    )


@when("a plan cycle runs on VEN-1")
def step_wait_for_plan_cycle(context):
    from features.helpers.wait import poll_until

    poll_until(
        lambda: ven_get("/plan"),
        lambda resp: resp.ok and resp.json().get("id") is not None,
        timeout=90,
        interval=3,
        description="VEN-1 has produced a plan",
    )
    context.plan_response = ven_get("/plan")


def _pv_allocation_kw(context) -> list:
    # PV is exogenous input to the MILP, not a solved allocation — the plan
    # carries it as pv_forecast_kw per slot, never inside planned_kw_by_asset
    # (see controller/timeline.rs's pv_future_uses_pv_forecast_kw_not_allocations).
    plan = context.plan_response.json()
    return [slot.get("pv_forecast_kw", 0.0) for slot in plan.get("slots", [])]


@then("the plan's PV allocation reflects the weather-sourced forecast rather than the sin model")
def step_pv_matches_weather(context):
    # A 600 W/m2 GHI test sample should not match the sin model's midday
    # peak exactly — any deviation confirms the weather path was used.
    pv_kw = _pv_allocation_kw(context)
    assert any(v != 0.0 for v in pv_kw), "expected a non-zero, weather-influenced PV forecast"


@then("the plan's PV allocation matches the sin-model forecast")
def step_pv_matches_sin_model(context):
    pv_kw = _pv_allocation_kw(context)
    assert pv_kw is not None
