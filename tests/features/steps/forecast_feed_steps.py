"""Step definitions for ven_forecast_feed.feature: test-ven-forecast-feed consuming the forecast topics of
its own site `forecast-feed`. The messages are copies of what the real test-forecaster published for
VEN-1's site (the steps of forecast_publication_steps.py put them in `context.pv_forecast` and
`context.base_load_forecast`), changed only where a scenario says so.
Contract: docs/architecture/forecast_publication.md.
"""

import copy
from datetime import datetime, timedelta, timezone

import requests
from behave import then, when

from features.helpers import api_client, mqtt
from features.helpers.wait import poll_until

FEED_SITE = "forecast-feed"
ROOT = "openadr-lab"
TOPIC_BY_KEY = {
    "pv/pv": f"{ROOT}/forecast/{FEED_SITE}/pv/pv/power_kw",
    "base_load": f"{ROOT}/forecast/{FEED_SITE}/base_load/power_kw",
}


def _publish_for_feed(context, key: str, body: dict) -> None:
    """Retain `body` on the feed site's topic for series `key`; delete it again after the scenario, so a
    restarted feed VEN does not find a scenario's message."""
    topic = TOPIC_BY_KEY[key]
    mqtt.publish(topic, body)
    context.add_cleanup(mqtt.publish, topic, b"")


def _source(key: str):
    """The feed VEN's `forecast_sources[key]` from GET /weather."""
    r = requests.get(
        f"{api_client.VEN_FORECAST_FEED_TEST_BASE_URL}/weather", timeout=api_client.HTTP_TIMEOUT
    )
    r.raise_for_status()
    return r.json()["forecast_sources"][key]


def _wait_for_source(key: str, accept, description: str):
    return poll_until(
        lambda: _source(key), accept, timeout=30, interval=1, description=description
    )


def _iso(t: datetime) -> str:
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def _relay(context, key: str, body: dict) -> None:
    """Publish the forecaster's own message for the feed site and remember which model it names."""
    _publish_for_feed(context, key, body)
    context.relayed_model = {**getattr(context, "relayed_model", {}), key: body["model_version"]}


@when("that PV forecast is published for the forecast-feed VEN's site")
def step_relay_pv(context):
    _relay(context, "pv/pv", context.pv_forecast)


@when("that base-load forecast is published for the forecast-feed VEN's site")
def step_relay_base_load(context):
    _relay(context, "base_load", context.base_load_forecast)


@when('a copy of that PV forecast without its "{field}" is published for the forecast-feed VEN\'s site')
def step_relay_pv_without_field(context, field):
    body = copy.deepcopy(context.pv_forecast)
    del body[field]
    _publish_for_feed(context, "pv/pv", body)


@when("a copy of that PV forecast that expired {minutes:g} minutes ago is published for the forecast-feed VEN's site")
def step_relay_expired_pv(context, minutes):
    body = copy.deepcopy(context.pv_forecast)
    now = datetime.now(timezone.utc)
    valid_until = now - timedelta(minutes=minutes)
    # Keep the producer's freshness limit, so only the time has moved and the payload stays valid.
    limit = datetime.fromisoformat(body["valid_until"].replace("Z", "+00:00")) - datetime.fromisoformat(
        body["generated_at"].replace("Z", "+00:00")
    )
    body["generated_at"] = _iso(valid_until - limit)
    body["valid_until"] = _iso(valid_until)
    body["model_version"] = f'{body["model_version"]}-expired-copy'
    _publish_for_feed(context, "pv/pv", body)
    context.expired_model = body["model_version"]


@then('the forecast-feed VEN plans its "{key}" series on the forecaster\'s forecast')
def step_planned_on_forecaster(context, key):
    model = context.relayed_model[key]
    view = _wait_for_source(
        key,
        lambda v: v["source"] == "forecaster" and v["model_version"] == model,
        f"{key} planned on the forecaster's {model}",
    )
    assert view["age_s"] is not None, view


@then('the forecast-feed VEN shows its "{key}" message refused, naming "{field}"')
def step_refused(context, key, field):
    view = _wait_for_source(
        key, lambda v: v["rejected_reason"] is not None, f"a rejection of the {key} message"
    )
    assert field in view["rejected_reason"], view
    assert view["rejected_at"], view


@then('the forecast-feed VEN plans its "{key}" series on its own computation, naming the expired model')
def step_planned_in_process(context, key):
    view = _wait_for_source(
        key,
        lambda v: v["model_version"] == context.expired_model,
        f"{key} showing the expired {context.expired_model}",
    )
    assert view["source"] == "in_process", view
    assert view["rejected_reason"] is None, view
