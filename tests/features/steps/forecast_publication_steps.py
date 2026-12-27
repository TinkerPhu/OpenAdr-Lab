"""Step definitions for forecast_publication.feature: the lab-forecaster container's retained PV
forecasts on the test Mosquitto broker. Requires the `test-forecaster` and `mosquitto` services in
tests/docker-compose.test.yml; the weather input is published by the steps of weather_forecast_steps.py.
Contract: docs/architecture/forecast_publication.md and docs/reference/WIRE_PROFILE.md#v4.
"""

import time
from datetime import datetime, timedelta, timezone

from behave import given, then, when

from features.helpers import mqtt
from features.helpers.wait import poll_until

SITE = "ven-1"
ROOT = "openadr-lab"
STATUS_TOPIC = f"{ROOT}/forecast/{SITE}/status"
TOTAL_TOPIC = f"{ROOT}/forecast/{SITE}/pv/total/power_kw"
FAR_TOPIC = f"{ROOT}/forecast/{SITE}/pv_far/total/power_kw"


def _array_topic(array_id: str) -> str:
    return f"{ROOT}/forecast/{SITE}/pv/{array_id}/power_kw"


def _wait_for(fn, description, timeout=60):
    """Poll until `fn()` returns something other than None."""
    return poll_until(fn, lambda result: result is not None, timeout=timeout, interval=1, description=description)


def _status_in(state: str):
    """The retained status when it is in `state`, else None."""
    status = mqtt.retained(STATUS_TOPIC)
    return status if status and status["state"] == state else None


def _parse_time(text: str) -> datetime:
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def _fresh_retained(topic: str) -> dict:
    """The retained forecast on `topic` once its `generated_at` is newer than this scenario's weather
    message, so a forecast left over from an earlier scenario does not count."""
    started = datetime.now(timezone.utc).timestamp() - 60

    def fresh():
        body = mqtt.retained(topic)
        if body and _parse_time(body["generated_at"]).timestamp() >= started:
            return body
        return None

    return _wait_for(fresh, f"a retained forecast on {topic}")


@then('the lab-forecaster has published a retained PV forecast for the array "{array_id}" of VEN-1\'s site')
def step_pv_forecast_published(context, array_id):
    context.pv_forecast = _fresh_retained(_array_topic(array_id))


@then("the lab-forecaster has published a retained far PV forecast for VEN-1's site")
def step_far_pv_forecast_published(context):
    context.pv_forecast = _fresh_retained(FAR_TOPIC)


@then('that forecast starts at the first three-hour sample in 3-hour steps and names the model "{model}"')
def step_far_forecast_grid_and_model(context, model):
    body = context.pv_forecast
    first = context.weather_message["samples_3h"][0]["valid_at"]
    assert _parse_time(body["start"]) == _parse_time(first), (body["start"], first)
    assert body["step_s"] == 10800, body["step_s"]
    assert body["model_version"] == model, body["model_version"]
    assert any(v > 0 for v in body["values"]), "no daylight in two days of clear sky"


@then("that forecast declares power in kW, positive for generation, natural, as the average over each step")
def step_forecast_declares_contract(context):
    body = context.pv_forecast
    assert body["quantity"] == "power", body
    assert body["unit"] == "kW", body
    assert body["sign"] == "generation_positive", body
    assert body["curtailment"] == "natural", body
    assert body["reading"] == "average_over_step", body
    assert body["schema_version"].split(".")[0] == "1", body
    assert body["producer_id"] == "test-forecaster", body
    assert body["model_version"], body
    assert all(isinstance(v, (int, float)) and v >= 0 for v in body["values"]), body["values"]


@then("that forecast is valid for {minutes:g} minutes and covers {hours:g} hours")
def step_forecast_validity_and_coverage(context, minutes, hours):
    body = context.pv_forecast
    limit_s = (_parse_time(body["valid_until"]) - _parse_time(body["generated_at"])).total_seconds()
    assert limit_s == minutes * 60, f"freshness limit {limit_s}s, expected {minutes} min"
    assert body["coverage_h"] == hours, body["coverage_h"]
    assert len(body["values"]) * body["step_s"] / 3600 == hours, "values do not match coverage_h"


@then('the retained site total equals the PV forecast of the array "{array_id}"')
def step_total_equals_array(context, array_id):
    # One array in the test profile, so the sum of the arrays is that array.
    body = _wait_for(lambda: mqtt.retained(TOTAL_TOPIC), f"a retained {TOTAL_TOPIC}", timeout=30)
    array = mqtt.retained(_array_topic(array_id))
    assert body["values"] == array["values"], "site total differs from the only array"
    assert body["sign"] == "generation_positive" and body["unit"] == "kW", body


@then('the lab-forecaster\'s status is "{state}" and names its producer and the age of its inputs')
def step_status_names_producer_and_inputs(context, state):
    status = _wait_for(lambda: _status_in(state), f"a retained status in state {state}")
    assert status["producer_id"] == "test-forecaster", status
    assert status["input_age_s"]["weather"] is not None, status
    assert status["snow_state"]["pv"] in ("observed", "unobserved"), status


@then('the lab-forecaster\'s status becomes "{state}"')
def step_status_becomes(context, state):
    _wait_for(lambda: _status_in(state), f"the forecaster status to become {state}")


@then('the retained PV forecast of the array "{array_id}" is not refreshed while the weather stays stale')
def step_forecast_not_refreshed(context, array_id):
    before = mqtt.retained(_array_topic(array_id))["generated_at"]
    time.sleep(12)  # more than two recompute cadences (5 s) of the test container
    after = mqtt.retained(_array_topic(array_id))["generated_at"]
    assert after == before, f"the forecast was refreshed on stale weather: {before} -> {after}"


BASE_LOAD_TOPIC = f"{ROOT}/forecast/{SITE}/base_load/power_kw"


@given("a base-load measurement of {kw:g} kW is published to the test Mosquitto broker for VEN-1")
def step_publish_base_load_measurement(context, kw):
    mqtt.publish(
        f"{ROOT}/measurement/{SITE}/base_load",
        {"power_kw": kw, "ts": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")},
        retain=False,
    )


@then("the lab-forecaster has published a retained base-load forecast for VEN-1's site")
def step_base_load_published(context):
    context.base_load_forecast = _wait_for(
        lambda: mqtt.retained(BASE_LOAD_TOPIC), f"a retained base-load forecast on {BASE_LOAD_TOPIC}"
    )


@then("that base-load forecast declares power in kW, positive for consumption, with no curtailment")
def step_base_load_declares_contract(context):
    body = context.base_load_forecast
    assert body["quantity"] == "power" and body["unit"] == "kW", body
    assert body["sign"] == "consumption_positive", body
    assert body["reading"] == "average_over_step", body
    assert "curtailment" not in body, body
    assert all(isinstance(v, (int, float)) and v >= 0 for v in body["values"]), body["values"]


@then("that base-load forecast covers {hours:g} hours in 1-hour steps and names its model")
def step_base_load_coverage(context, hours):
    body = context.base_load_forecast
    assert body["coverage_h"] == hours and body["step_s"] == 3600, body
    assert len(body["values"]) == hours, len(body["values"])
    assert body["model_version"].startswith("base-load-"), body["model_version"]


TRANSFORM_REQUEST_TOPIC = f"{ROOT}/forecast/{SITE}/pv_transform/request"
TRANSFORM_REPLY_TOPIC = f"{ROOT}/forecast/{SITE}/pv_transform/reply/bdd"


@when("a PV transform request for {hours:d} past hours with SRF symbols is published for VEN-1's site")
def step_pv_transform_request(context, hours):
    # Midday hours of yesterday; the last one has no irradiance and must come back with a null kW.
    day = (datetime.now(timezone.utc) - timedelta(days=1)).replace(hour=10, minute=0, second=0, microsecond=0)
    series = [
        {"valid_at": (day + timedelta(hours=i)).strftime("%Y-%m-%dT%H:%M:%SZ"),
         "ghi_w_m2": None if i == hours - 1 else 600.0, "temperature_c": 15.0, "symbol_id": -3,
         "wind_speed_kmh": 5.0, "new_snowfall_cm": 0.0}
        for i in range(hours)
    ]
    request = {"v": 2, "request_id": f"bdd-{time.time_ns()}", "reply_to": TRANSFORM_REPLY_TOPIC,
               "series": series}
    context.transform_request = request
    context.transform_reply = mqtt.request(TRANSFORM_REQUEST_TOPIC, request, TRANSFORM_REPLY_TOPIC)
    assert context.transform_reply is not None, "no reply to the PV transform request"


@then('the reply names the model "{model}" with a constants id and the location guard')
def step_pv_transform_reply_names(context, model):
    reply = context.transform_reply
    assert reply.get("error") is None, reply
    assert reply["v"] == 2, reply
    assert reply["request_id"] == context.transform_request["request_id"], reply
    assert reply["model_version"] == model, reply
    assert len(reply["constants_id"]) == 8, reply
    assert reply["location_guard"]["state"] in ("within", "moved", "no_reference"), reply


@then("the reply has {hours:d} hours, PV in daylight and a null kW for the hour without irradiance")
def step_pv_transform_reply_series(context, hours):
    series = context.transform_reply["series"]
    assert len(series) == hours, series
    assert [s["valid_at"] for s in series] == [h["valid_at"] for h in context.transform_request["series"]]
    assert all(s["kw"] > 0 for s in series[:-1]), series
    assert series[-1]["kw"] is None, series
