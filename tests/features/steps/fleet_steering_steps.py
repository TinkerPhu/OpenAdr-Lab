"""Step definitions for the Steering page (fleet_steering.feature).

Every request is the one the VTN UI sends: objectives through `PUT /api/fleet/objective`, events
through the BFF's `POST /api/events` with the body `toEventInput` builds (payload descriptors from
the registry, hourly intervals, the VEN targets). Each scenario leaves no event behind.
"""

from datetime import datetime, timedelta, timezone

from behave import then, when
from features.helpers.api_client import bff_delete, bff_get, bff_post, bff_put, vtn_delete
from features.helpers.wait import poll_until
from features.steps.fleet_objective_steps import _commanded

ISO = "%Y-%m-%dT%H:%M:%S.000Z"


def _next_hour():
    return (datetime.now(timezone.utc) + timedelta(hours=1)).replace(minute=0, second=0, microsecond=0)


def _event_body(program_id, name, vens, payload_type, units, currency, rows):
    """What `toEventInput` posts for a non-repeating hourly draft."""
    descriptor = {"payloadType": payload_type, "units": units}
    if currency:
        descriptor["currency"] = currency
    return {
        "programID": program_id,
        "eventName": name,
        "priority": 0,
        "duration": None,
        "intervalPeriod": {"start": rows[0][0]},
        "targets": vens,
        "payloadDescriptors": [descriptor],
        "intervals": [
            {
                "id": i,
                "intervalPeriod": {"start": start, "duration": "PT1H"},
                "payloads": [{"type": payload_type, "values": [value]}],
            }
            for i, (start, value) in enumerate(rows)
        ],
    }


def _delete_event(context, event_id):
    r = vtn_delete(f"/events/{event_id}", context.vtn_token)
    if r.status_code not in (200, 204, 404):
        print(f"[cleanup] deleting event {event_id}: {r.status_code} {r.text[:200]}")


@when('the fleet switches the group "{vens}" to "{objective}"')
def step_group_switch(context, vens, objective):
    listed = [v.strip() for v in vens.split(",")]
    context.response = bff_put("/api/fleet/objective", json={"objective": objective, "vens": listed})
    assert context.response.status_code == 202, context.response.text
    for ven in context.response.json()["vens"]:
        _commanded(context, ven)


@then('the fleet switch goes only to "{vens}"')
def step_group_switch_targets(context, vens):
    assert context.response.json()["vens"] == [v.strip() for v in vens.split(",")], context.response.text


@when('I publish a {kw:g} kW import limit for "{ven}" over the next hour through the BFF')
def step_publish_limit(context, kw, ven):
    context.limit_start = _next_hour()
    start = context.limit_start.strftime(ISO)
    body = _event_body(
        context.saved_program_id, "steering-limit", [ven], "IMPORT_CAPACITY_LIMIT", "KW", None, [(start, kw)]
    )
    r = bff_post("/api/events", json=body)
    assert r.status_code == 200, r.text
    context.limit_event_id = r.json()["id"]
    context.add_cleanup(_delete_event, context, context.limit_event_id)


@then('within {seconds:d} seconds the fleet signals show "{ven}" an import limit of {kw:g} kW declared by the event')
def step_limit_in_signals(context, seconds, ven, kw):
    since = datetime.now(timezone.utc) - timedelta(minutes=5)

    def bands():
        body = bff_get("/api/fleet/signals", params={"from": since.isoformat(), "to": (since + timedelta(hours=3)).isoformat()}).json()
        mine = next((v for v in body["vens"] if v["venName"] == ven), {"bands": []})
        return [b for b in mine["bands"] if b["eventID"] == context.limit_event_id]

    found = poll_until(bands, lambda b: len(b) > 0, timeout=seconds, interval=3, description="the limit band")
    assert found[0]["payloadType"] == "IMPORT_CAPACITY_LIMIT", found
    assert found[0]["value"] == kw, found
    assert found[0]["unitsDeclaredBy"] == "EVENT", found


@when('I publish a tariff of {price:g} EUR/kWh for "{ven}" over the next {hours:d} hours through the BFF')
def step_publish_tariff(context, price, ven, hours):
    first = _next_hour()
    rows = [((first + timedelta(hours=h)).strftime(ISO), price) for h in range(hours)]
    body = _event_body(context.saved_program_id, "steering-effect", [ven], "PRICE", "KWH", "EUR", rows)
    r = bff_post("/api/events", json=body)
    assert r.status_code == 200, r.text
    context.effect_event = r.json()
    context.add_cleanup(_delete_event, context, context.effect_event["id"])


def _effect(context):
    ev = context.effect_event
    r = bff_get("/api/steering/effect", params={"eventID": ev["id"], "since": ev["createdDateTime"]})
    assert r.status_code == 200, r.text
    return r.json()


@then('within {seconds:d} seconds the signal\'s effect shows "{ven}" replanned against its plan from before')
def step_effect_replanned(context, seconds, ven):
    def mine():
        return next((v for v in _effect(context)["vens"] if v["ven"] == ven), None)

    found = poll_until(
        mine,
        lambda v: v is not None and v["replanned"] and v["beforePlanId"] and len(v["hours"]) > 0,
        timeout=seconds,
        interval=5,
        description=f"{ven} replanned on the tariff",
    )
    assert [v["ven"] for v in _effect(context)["vens"]] == [ven], "only the targeted VEN is compared"
    assert found["beforePlanId"] != found["afterPlanId"], found


@then("the signal's effect counts {hours:d} VEN-hours touched and no envelope")
def step_effect_freedom(context, hours):
    freedom = _effect(context)["freedom"]
    assert freedom["venHoursTouched"] == hours, freedom
    assert freedom["envelopeCutKwh"] is None, freedom


def _planned_at(ven, payload_type, at):
    """The bands of `payload_type` the VEN's plan in force assumed at the instant `at`
    (`/api/fleet/planned-signals`, asked from now: the plan's first slot may have begun a little
    before now, and its band is clipped to `from`)."""
    now = datetime.now(timezone.utc)
    r = bff_get(
        "/api/fleet/planned-signals",
        params={"from": now.strftime(ISO), "to": (now + timedelta(hours=48)).strftime(ISO)},
    )
    assert r.status_code == 200, r.text
    mine = next((v for v in r.json()["vens"] if v["venName"] == ven), None)
    if mine is None:
        return []

    def t(iso):
        return datetime.fromisoformat(iso.replace("Z", "+00:00"))

    return [b for b in mine["bands"] if b["payloadType"] == payload_type and t(b["from"]) <= at < t(b["to"])]


@then('the fleet\'s assumed tariffs give "{ven}" an import price from now on')
def step_assumed_tariff(context, ven):
    covering = _planned_at(ven, "PRICE", datetime.now(timezone.utc) + timedelta(minutes=10))
    assert covering, f"no planned PRICE band for {ven} now"
    assert all(b["eventName"] == "assumed by the VEN" and isinstance(b["value"], (int, float)) for b in covering), covering


@then('within {seconds:d} seconds the planned signals give "{ven}" the import limit of {kw:g} kW it planned with')
def step_planned_limit(context, ven, seconds, kw):
    # The VEN's plan carries each slot's import cap; a capacity limit event replaces the
    # physical cap there, so the plan made after the publish holds the published value
    # inside the event's hour.
    inside = context.limit_start + timedelta(minutes=10)
    poll_until(
        lambda: _planned_at(ven, "IMPORT_CAPACITY_LIMIT", inside),
        lambda bands: bool(bands) and all(abs(b["value"] - kw) < 1e-9 for b in bands),
        timeout=seconds,
        interval=5,
        description=f"{ven}'s plan holds the {kw:g} kW import limit",
    )


# -- the Steering editor: publish replaces, drafts and published patterns kept by the BFF --


def _daily_pattern(price):
    """The editor's draft and event for a 24 h PRICE pattern from the current hour, repeating forever."""
    start = datetime.now(timezone.utc).replace(minute=0, second=0, microsecond=0)
    rows = [(start + timedelta(hours=h)).strftime(ISO) for h in range(24)]
    draft = {
        "programID": "",
        "eventName": "",
        "targets": [],
        "types": ["PRICE"],
        "recurrence": {"kind": "forever"},
        "intervals": [
            {"start": r, "end": (start + timedelta(hours=h + 1)).strftime(ISO), "values": {"PRICE": price}}
            for h, r in enumerate(rows)
        ],
    }
    return rows, draft


@when('the Steering editor publishes a daily tariff of {price:g} EUR/kWh to "{ven}"')
def step_editor_publish(context, price, ven):
    rows, draft = _daily_pattern(price)
    event = _event_body(context.saved_program_id, "bdd steering publish", [ven], "PRICE", "KWH", "EUR", [(r, price) for r in rows])
    event["duration"] = "P9999Y"
    r = bff_post(
        "/api/steering/publish",
        json={"event": event, "payloadTypes": ["PRICE", "EXPORT_PRICE"], "vens": [ven], "kind": "tariff", "audience": ven, "draft": draft},
    )
    assert r.status_code == 200, r.text
    context.steering_publish = r.json()
    context.add_cleanup(_delete_event, context, context.steering_publish["event"]["id"])


@then('the publish removed the earlier tariff for "{ven}" and kept the limit')
def step_publish_replaced(context, ven):
    done = context.steering_publish
    removed = [e["eventID"] for e in done["removed"]]
    assert context.effect_event["id"] in removed, done
    assert context.limit_event_id not in removed, done
    assert done["notRemoved"] == [], done
    held = {e["id"] for e in bff_get("/api/events").json()}
    assert context.effect_event["id"] not in held, "the replaced tariff is still on the VTN"
    assert context.limit_event_id in held, "a limit is another kind: the tariff publish must keep it"
    assert done["event"]["id"] in held


@then('the published tariffs list that publish first, for "{ven}"')
def step_published_first(context, ven):
    r = bff_get("/api/steering/published", params={"kind": "tariff"})
    assert r.status_code == 200, r.text
    newest = r.json()["published"][0]
    assert newest["eventID"] == context.steering_publish["event"]["id"], newest
    assert newest["audience"] == ven, newest
    assert len(newest["draft"]["intervals"]) == 24, newest


def _newest_published():
    r = bff_get("/api/steering/published", params={"kind": "tariff"})
    assert r.status_code == 200, r.text
    return r.json()["published"][0]


@when('I save that published tariff as a draft named "{name}"')
def step_save_published(context, name):
    newest = _newest_published()
    assert newest["eventID"] == context.steering_publish["event"]["id"], newest
    # What the page sends for Save as on a pattern loaded from its tile, unedited.
    r = bff_put(
        "/api/steering/drafts",
        json={"kind": "tariff", "name": name, "draft": newest["draft"], "publishedId": newest["id"]},
    )
    assert r.status_code == 200, r.text
    context.add_cleanup(lambda: bff_delete(f"/api/steering/drafts?kind=tariff&name={name}"))


@then('the published tariffs list that publish first, named "{name}"')
def step_published_named(context, name):
    newest = _newest_published()
    assert newest["eventID"] == context.steering_publish["event"]["id"], newest
    assert newest["savedName"] == name, newest
    assert name in _drafts(), "the save keeps the draft as well"


@then("within {seconds:d} seconds the published tariffs give that publish a lowest peak import")
def step_published_peak(context, seconds):
    newest = poll_until(
        _newest_published,
        lambda p: p["eventID"] == context.steering_publish["event"]["id"] and p.get("lowestPeakImportKw") is not None,
        timeout=seconds,
        interval=10,
        description="a lowest peak import once the targeted VEN replanned on the publish",
    )
    # A peak import is a number of kW; a fleet exporting all day has a negative one.
    assert isinstance(newest["lowestPeakImportKw"], (int, float)), newest


def _drafts():
    r = bff_get("/api/steering/drafts", params={"kind": "tariff"})
    assert r.status_code == 200, r.text
    return {d["name"]: d for d in r.json()["drafts"]}


@when('I save a tariff draft named "{name}" through the BFF')
def step_save_draft(context, name):
    _, draft = _daily_pattern(0.33)
    r = bff_put("/api/steering/drafts", json={"kind": "tariff", "name": name, "draft": draft})
    assert r.status_code == 200, r.text
    context.add_cleanup(lambda: bff_delete(f"/api/steering/drafts?kind=tariff&name={name}"))


@then('the saved tariff drafts list "{name}" with its {count:d} intervals')
def step_draft_listed(context, name, count):
    got = _drafts()
    assert name in got, list(got)
    assert len(got[name]["draft"]["intervals"]) == count, got[name]


@when('I delete the tariff draft "{name}"')
def step_delete_draft(context, name):
    r = bff_delete(f"/api/steering/drafts?kind=tariff&name={name}")
    assert r.status_code == 200, r.text


@then('the saved tariff drafts do not list "{name}"')
def step_draft_gone(context, name):
    assert name not in _drafts()

