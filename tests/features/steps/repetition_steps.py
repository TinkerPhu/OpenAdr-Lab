"""Steps for a repeating event that receivers stop early (lab_core::event_timing::repetition_cut_at).

Receivers unroll a repetition for at most 2000 intervals, counted from the repetition holding the
instant they read from (their now; GB-79), so a "P9999Y" tariff started long ago still applies, and
a window reaching past those 2000 intervals is told where the receivers stop.
"""

from datetime import datetime, timedelta, timezone

from behave import then, when
from features.helpers.api_client import bff_get, bff_post
from features.steps.fleet_steering_steps import ISO, _delete_event, _event_body


def _this_hour():
    return datetime.now(timezone.utc).replace(minute=0, second=0, microsecond=0)


@when("I publish an hourly tariff that began {hours:d} hours ago and repeats for 9999 years, to no VEN")
def step_publish_run_out_tariff(context, hours):
    start = _this_hour() - timedelta(hours=hours)
    body = _event_body(
        context.saved_program_id, "bdd-run-out", ["bdd-nobody"], "PRICE", "KWH", "EUR", [(start.strftime(ISO), 0.5)]
    )
    body["duration"] = "P9999Y"
    r = bff_post("/api/events", json=body)
    assert r.status_code == 200, r.text
    context.run_out_event = r.json()
    context.run_out_start = start
    context.add_cleanup(_delete_event, context, context.run_out_event["id"])


def _repetitions_ended(context, hours):
    """The fleet signals' repetitionsEnded entries for the published tariff, over the next `hours`."""
    now = datetime.now(timezone.utc)
    body = bff_get(
        "/api/fleet/signals",
        params={"from": now.isoformat(), "to": (now + timedelta(hours=hours)).isoformat()},
    ).json()
    return [r for r in body.get("repetitionsEnded", []) if r["eventID"] == context.run_out_event["id"]]


@then("the fleet signals over the next {hours:d} hours say receivers reach that tariff for {intervals:d} intervals from the current one")
def step_fleet_signals_name_reach(context, hours, intervals):
    ended = _repetitions_ended(context, hours)
    assert len(ended) == 1, ended
    expected = _this_hour() + timedelta(hours=intervals)
    got = datetime.fromisoformat(ended[0]["endedAt"].replace("Z", "+00:00"))
    assert got == expected, (got, expected)
    assert ended[0]["payloadTypes"] == ["PRICE"], ended[0]


@then("the fleet signals over the next hour do not name that tariff")
def step_fleet_signals_do_not_name(context):
    ended = _repetitions_ended(context, 1)
    assert ended == [], ended
