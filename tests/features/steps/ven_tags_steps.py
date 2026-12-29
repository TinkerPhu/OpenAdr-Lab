"""Steps for VEN tags: groups the operator names VENs into (VTN/bff/src/ven_targets.rs).

A tag is a target the VTN's VEN object carries besides the VEN's own name, set through the BFF's
`PUT /api/vens/:id/tags`. An event targeted at the tag reaches exactly the VENs carrying it,
through the VTN's own target matching, which is what these steps check from both sides: the VTN
as each VEN asks it, and the fleet signals the cockpit draws.
"""

from datetime import datetime, timedelta, timezone

from behave import given, then, when
from features.helpers.api_client import bff_get, bff_post, bff_put, get_token_value, vtn_get
from features.helpers.wait import poll_until
from features.steps.fleet_steering_steps import ISO, _delete_event, _event_body, _next_hour


def _ven_id(ven):
    r = bff_get("/api/vens")
    assert r.status_code == 200, r.text
    match = [v for v in r.json() if v.get("venName") == ven]
    assert match, f"no VEN object named {ven}"
    return match[0]["id"]


def _set_tags(ven_id, tags):
    return bff_put(f"/api/vens/{ven_id}/tags", json={"tags": tags})


def _untag(ven_id):
    r = _set_tags(ven_id, [])
    if r.status_code != 200:
        print(f"[cleanup] untagging VEN {ven_id}: {r.status_code} {r.text[:200]}")


@given('"{ven}" carries the tag "{tag}"')
def step_ven_carries_tag(context, ven, tag):
    ven_id = _ven_id(ven)
    r = _set_tags(ven_id, [tag])
    assert r.status_code == 200, r.text
    assert r.json()["targets"] == [ven, tag], r.json()
    context.add_cleanup(_untag, ven_id)


@then('tagging "{ven}" with the name "{other}" is refused')
def step_tag_with_ven_name_refused(context, ven, other):
    r = _set_tags(_ven_id(ven), [other])
    assert r.status_code == 400, r.text


@when('I publish a tariff of {price:g} EUR/kWh to the tag "{tag}" over the next {hours:d} hours, as the workbench does')
def step_publish_tariff_to_tag(context, price, tag, hours):
    first = _next_hour()
    rows = [((first + timedelta(hours=h)).strftime(ISO), price) for h in range(hours)]
    body = _event_body(context.saved_program_id, "tag-tariff", [tag], "PRICE", "KWH", "EUR", rows)
    r = bff_post("/api/events", json=body)
    assert r.status_code == 200, r.text
    context.tag_event = r.json()
    context.add_cleanup(_delete_event, context, context.tag_event["id"])


@then('the VTN gives "{ven}" that tariff event and not "{other}"')
def step_vtn_gives_tag_event(context, ven, other):
    def seen_by(name):
        r = vtn_get("/events", get_token_value(name, name))
        assert r.status_code == 200, r.text
        return any(e["id"] == context.tag_event["id"] for e in r.json())

    assert seen_by(ven), f"{ven} does not see the event targeted at its tag"
    assert not seen_by(other), f"{other} sees an event targeted at a tag it does not carry"


@then('within {seconds:d} seconds the fleet signals show "{ven}" that tariff and not "{other}"')
def step_fleet_signals_show_tag_tariff(context, seconds, ven, other):
    since = datetime.now(timezone.utc)

    def bands():
        body = bff_get(
            "/api/fleet/signals",
            params={"from": since.isoformat(), "to": (since + timedelta(hours=4)).isoformat()},
        ).json()
        return {
            v["venName"]: [b for b in v["bands"] if b["eventID"] == context.tag_event["id"]]
            for v in body["vens"]
        }

    found = poll_until(
        bands, lambda b: len(b.get(ven, [])) > 0, timeout=seconds, interval=3, description="the tag's band"
    )
    assert found.get(other, []) == [], found
