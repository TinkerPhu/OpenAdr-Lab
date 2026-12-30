"""Step definitions for the Steering page (fleet_steering.feature).

Every request is the one the VTN UI sends: objectives through `PUT /api/fleet/objective`, the
target through `/api/steering/target`, events through the BFF's `POST /api/events` with the body
`toEventInput` builds (payload descriptors from the registry, hourly intervals, the VEN targets),
the advisor through `/api/steering/runs`. Each scenario leaves no target, run or event behind.
"""

import math
from datetime import datetime, timedelta, timezone

from behave import given, then, when
from features.helpers.api_client import bff_get, bff_post, bff_put, vtn_delete, vtn_get
from features.helpers.wait import poll_until
import requests
from features.steps.fleet_objective_steps import VEN_URLS, _commanded

ISO = "%Y-%m-%dT%H:%M:%S.000Z"


def _next_hour():
    return (datetime.now(timezone.utc) + timedelta(hours=1)).replace(minute=0, second=0, microsecond=0)


def _target():
    r = bff_get("/api/steering/target")
    assert r.status_code == 200, r.text
    return r.json()


def _clear_target():
    current = _target()
    if current["slots"]:
        r = bff_put("/api/steering/target", json={"expectedVersion": current["version"], "slots": []})
        if r.status_code != 200:
            print(f"[cleanup] clearing the steering target: {r.status_code} {r.text[:200]}")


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


@given("the steering target is cleared")
def step_clear_target(context):
    _clear_target()
    context.add_cleanup(_clear_target)


@when("I save a steering target of {hours:d} hours at {kw:g} kW from the next hour")
def step_save_target(context, hours, kw):
    first = _next_hour()
    slots = [
        {
            "start": (first + timedelta(hours=i)).strftime(ISO),
            "end": (first + timedelta(hours=i + 1)).strftime(ISO),
            "targetKw": kw,
        }
        for i in range(hours)
    ]
    before = _target()["version"]
    r = bff_put("/api/steering/target", json={"expectedVersion": before, "slots": slots})
    assert r.status_code == 200, r.text
    context.target_version_before = before
    context.target_slots = slots


@then("the steering target has {hours:d} hours at {kw:g} kW")
def step_target_has(context, hours, kw):
    stored = _target()
    assert [s["targetKw"] for s in stored["slots"]] == [kw] * hours, stored
    assert stored["version"] == context.target_version_before + 1, stored


@then("saving over the version before is refused with {status:d}")
def step_stale_save(context, status):
    r = bff_put(
        "/api/steering/target",
        json={"expectedVersion": context.target_version_before, "slots": context.target_slots},
    )
    assert r.status_code == status, r.text
    assert r.json()["current"]["version"] == context.target_version_before + 1, r.text


@given('I start the steering target from the plan of "{ven}" for {hours:d} hours')
@when('I start the steering target from the plan of "{ven}" for {hours:d} hours')
def step_target_from_plan(context, ven, hours):
    r = bff_post(
        "/api/steering/target/from-plan",
        json={"expectedVersion": _target()["version"], "hours": hours, "vens": [ven]},
    )
    assert r.status_code == 200, r.text
    context.target = r.json()


@then('the steering gap for "{ven}" has {hours:d} complete hours within {kw:g} kW of the target')
def step_gap_small(context, ven, hours, kw):
    body = bff_get("/api/steering/gap", params={"vens": ven}).json()
    rows = body["gap"]["rows"]
    assert len(rows) == hours, body["gap"]
    for row in rows:
        assert row["complete"], row
        assert abs(row["gapKw"]) <= kw, row


@given("I lower the steering target {kw:g} kW below the plan")
def step_lower_target(context, kw):
    current = _target()
    slots = [{**s, "targetKw": round(s["targetKw"] - kw, 1)} for s in current["slots"]]
    r = bff_put("/api/steering/target", json={"expectedVersion": current["version"], "slots": slots})
    assert r.status_code == 200, r.text
    context.target = r.json()


@when('I publish a {kw:g} kW import limit for "{ven}" over the next hour, as the workbench does')
def step_publish_limit(context, kw, ven):
    start = _next_hour().strftime(ISO)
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


@when('I publish a tariff of {price:g} EUR/kWh for "{ven}" over the next {hours:d} hours, as the workbench does')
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


@given("I publish the advisor's starting tariff of {price:g} EUR/kWh over the target for \"{ven}\"")
def step_publish_advisor_event(context, price, ven):
    rows = [(s["start"], price) for s in _target()["slots"]]
    body = _event_body(context.saved_program_id, "steering-advisor", [ven], "PRICE", "KWH", "EUR", rows)
    r = bff_post("/api/events", json=body)
    assert r.status_code == 200, r.text
    context.advisor_event_id = r.json()["id"]
    context.add_cleanup(_delete_event, context, context.advisor_event_id)


def _undo_if_open():
    run = bff_get("/api/steering/runs/current").json().get("run")
    if run and run["state"] != "undone":
        bff_post("/api/steering/runs/current/undo", json={})


@when('I start the advisor on that event for "{ven}" with a threshold of {kw:g} kW')
def step_start_advisor(context, ven, kw):
    _start_advisor(context, ven, kw, freeze=False)


def _flexibility(ven):
    return bff_get("/api/steering/flexibility", params={"vens": ven}).json()["hours"]


@given('within {seconds:d} seconds the BFF knows how far "{ven}" could go')
def step_flexibility_known(context, seconds, ven):
    poll_until(
        lambda: _flexibility(ven),
        lambda hours: any(v["lowestKw"] is not None and v["highestKw"] is not None for h in hours for v in h["vens"]),
        timeout=seconds,
        interval=5,
        description=f"the flexibility of {ven}",
    )


@given('I publish the starting import limit of "{ven}" over the target, at the most it could import')
def step_publish_starting_limit(context, ven):
    """What the page publishes for a limits run (`advisorLimits.limitDrafts`)."""
    reach = {h["start"]: v["highestKw"] for h in _flexibility(ven) for v in h["vens"] if v["ven"] == ven}
    known = [kw for kw in reach.values() if kw is not None]
    assert known, reach
    rows = [
        (s["start"], math.ceil(max(0.0, reach.get(s["start"]) or max(known)) * 10 - 1e-9) / 10)
        for s in _target()["slots"]
    ]
    body = _event_body(context.saved_program_id, "steering-limit", [ven], "IMPORT_CAPACITY_LIMIT", "KW", None, rows)
    r = bff_post("/api/events", json=body)
    assert r.status_code == 200, r.text
    context.limit_event_id = r.json()["id"]
    context.add_cleanup(_delete_event, context, context.limit_event_id)


@when('I start the advisor on those events for "{ven}" with a threshold of {kw:g} kW, steering with limits')
def step_start_advisor_limits(context, ven, kw):
    _start_advisor(context, ven, kw, freeze=False, strategy="limits")


@when('I start the advisor on those events for "{ven}" with a threshold of {kw:g} kW, steering with one common limit')
def step_start_advisor_common_limit(context, ven, kw):
    _start_advisor(context, ven, kw, freeze=False, strategy="common_limits")
    assert context.run["strategy"] == "common_limits", context.run


@then("within {seconds:d} seconds the advisor's round {n:d} is measured with its limits and their unserved energy")
def step_limit_round_measured(context, seconds, n):
    context.run = poll_until(
        lambda: bff_get("/api/steering/runs/current").json().get("run"),
        lambda r: r is not None and len(r["rounds"]) >= n and r["rounds"][n - 1]["gap"] is not None,
        timeout=seconds,
        interval=5,
        description=f"advisor round {n} measured",
    )
    round_ = context.run["rounds"][n - 1]
    assert round_["replan"]["settled"] and not round_["partial"], round_["replan"]
    assert round_["limits"], round_
    assert round_["changes"] == [], "a limits run leaves the prices alone: " + str(round_["changes"])
    assert round_["unservedKwh"] is not None and round_["unservedKwh"] >= 0, round_


@then("the limit event on the VTN carries that round's limits")
def step_limit_event_carries(context):
    event = vtn_get(f"/events/{context.limit_event_id}", context.vtn_token).json()
    at = lambda s: datetime.fromisoformat(s.replace("Z", "+00:00"))  # noqa: E731
    by_start = {at(iv["intervalPeriod"]["start"]): iv["payloads"][0]["values"][0] for iv in event["intervals"]}
    ven = context.run["vens"][0]
    for hour in context.run["rounds"][-1]["limits"]:
        limit = next(lim["limitKw"] for lim in hour["limits"] if lim["ven"] == ven)
        assert abs(by_start[at(hour["start"])] - limit) < 1e-9, (hour, by_start)
    assert event["payloadDescriptors"] == [{"payloadType": "IMPORT_CAPACITY_LIMIT", "units": "KW"}], event


@then("the limit event is gone from the VTN")
def step_limit_event_gone(context):
    r = vtn_get(f"/events/{context.limit_event_id}", context.vtn_token)
    assert r.status_code == 404, r.text


@when('I start the advisor on that event for "{ven}" with a threshold of {kw:g} kW, freezing its forecasts')
def step_start_advisor_frozen(context, ven, kw):
    _start_advisor(context, ven, kw, freeze=True)
    assert context.run["frozen"], context.run


def _start_advisor(context, ven, kw, freeze, strategy="prices"):
    context.add_cleanup(_undo_if_open)
    # A common limit is one event for every steered VEN: its `ven` is empty (`steering_run::LimitEvent`).
    limit_ven = "" if strategy == "common_limits" else ven
    limit_events = [{"ven": limit_ven, "eventId": context.limit_event_id}] if strategy != "prices" else []
    r = bff_post(
        "/api/steering/runs",
        json={
            "eventId": context.advisor_event_id,
            "vens": [ven],
            "thresholdKw": kw,
            "freeze": freeze,
            "strategy": strategy,
            "limitEvents": limit_events,
            # The editor's PRICE entry (signalRegistry EDITOR_FACTS), as the page sends it.
            "settings": {
                "k0EurPerKwhPerKw": 0.005,
                "maxStepEurPerKwh": 0.1,
                "damping": 0.7,
                "priceMinEurPerKwh": -1,
                "priceMaxEurPerKwh": 5,
                "priceStepEurPerKwh": 0.01,
            },
        },
    )
    assert r.status_code == 200, r.text
    context.run = r.json()
    assert context.run["state"] == "suggesting", context.run
    if strategy == "prices":
        assert any(h["to"]["importEurPerKwh"] > h["from"]["importEurPerKwh"] for h in context.run["suggestion"]), (
            "a plan above the target should raise a price: " + str(context.run["suggestion"])
        )
    else:
        assert context.run["limitSuggestion"], "a plan above the target should get limits: " + str(context.run)


@when("I accept the advisor's suggestion")
def step_accept(context):
    r = bff_post("/api/steering/runs/current/accept", json={})
    assert r.status_code == 200, r.text


@then("within {seconds:d} seconds the advisor's round {n:d} is measured with every steered VEN replanned")
def step_round_measured(context, seconds, n):
    def run():
        return bff_get("/api/steering/runs/current").json().get("run")

    context.run = poll_until(
        run,
        lambda r: r is not None and len(r["rounds"]) >= n and r["rounds"][n - 1]["gap"] is not None,
        timeout=seconds,
        interval=5,
        description=f"advisor round {n} measured",
    )
    round_ = context.run["rounds"][n - 1]
    assert round_["replan"]["settled"] and not round_["partial"], round_["replan"]
    assert round_["changes"], round_


@then("the advisor's event on the VTN carries that round's prices")
def step_event_carries(context):
    event = vtn_get(f"/events/{context.advisor_event_id}", context.vtn_token).json()
    by_start = {iv["intervalPeriod"]["start"]: iv["payloads"][0]["values"][0] for iv in event["intervals"]}
    for change in context.run["rounds"][-1]["changes"]:
        start = next(s for s in by_start if datetime.fromisoformat(s.replace("Z", "+00:00")) == datetime.fromisoformat(change["start"].replace("Z", "+00:00")))
        assert abs(by_start[start] - change["to"]["importEurPerKwh"]) < 1e-9, (start, by_start, change)
    assert event["payloadDescriptors"] == [{"payloadType": "PRICE", "units": "KWH", "currency": "EUR"}], event


@when("I undo the advisor run")
def step_undo(context):
    r = bff_post("/api/steering/runs/current/undo", json={})
    assert r.status_code == 200, r.text
    assert r.json()["state"] == "undone", r.text


@then("the advisor's event is gone from the VTN")
def step_event_gone(context):
    r = vtn_get(f"/events/{context.advisor_event_id}", context.vtn_token)
    assert r.status_code == 404, r.text


@then('the steering gap for "{ven}" carries its plan hour by hour for {hours:d} hours from the next full hour')
def step_gap_plan_hours(context, ven, hours):
    body = bff_get("/api/steering/gap", params={"vens": ven}).json()
    assert body["gap"]["rows"] == [], body["gap"]
    plan_hours = body["planHours"]
    assert len(plan_hours) == hours, plan_hours
    starts = [datetime.fromisoformat(h["start"].replace("Z", "+00:00")) for h in plan_hours]
    # The grid starts at the next full hour as of the BFF's clock; allow a crossing of the hour.
    assert starts[0] in (_next_hour(), _next_hour() - timedelta(hours=1)), starts[0]
    assert all(b - a == timedelta(hours=1) for a, b in zip(starts, starts[1:])), starts
    assert plan_hours[0]["plannedKw"] is not None and plan_hours[0]["complete"], plan_hours[0]


@then('the steering gap for "{ven}" offers its plan as an unsaved {hours:d}-hour target')
def step_gap_draft_target(context, ven, hours):
    body = bff_get("/api/steering/gap", params={"vens": ven}).json()
    draft = body["draftTarget"]
    assert len(draft) == hours, draft
    # The draft stands on the plan's grid and holds the plan, rounded as "Start from the plan" rounds.
    assert [d["start"] for d in draft] == [h["start"] for h in body["planHours"]], (draft, body["planHours"])
    first = body["planHours"][0]["plannedKw"]
    assert abs(draft[0]["targetKw"] - first) <= 0.05 + 1e-9, (draft[0], first)
    # Offered, never stored.
    assert body["target"]["slots"] == [] and _target()["slots"] == [], body["target"]


@then('the fleet\'s assumed tariffs give "{ven}" an import price from now on')
def step_assumed_tariff(context, ven):
    now = datetime.now(timezone.utc)
    r = bff_get(
        "/api/fleet/assumed-tariffs",
        params={"from": now.strftime(ISO), "to": (now + timedelta(hours=48)).strftime(ISO)},
    )
    assert r.status_code == 200, r.text
    mine = next((v for v in r.json()["vens"] if v["venName"] == ven), None)
    assert mine is not None, r.json()
    def at(iso):
        return datetime.fromisoformat(iso.replace("Z", "+00:00"))

    # The plan's first slot may have begun a little before `now`; its band is clipped to `from`.
    soon = now + timedelta(minutes=10)
    covering = [b for b in mine["bands"] if b["payloadType"] == "PRICE" and at(b["from"]) <= soon < at(b["to"])]
    assert covering, mine
    assert all(b["eventName"] == "assumed by the VEN" and isinstance(b["value"], (int, float)) for b in covering), covering


def _from_plan(context, ven, hours, shape):
    r = bff_post(
        "/api/steering/target/from-plan",
        json={"expectedVersion": _target()["version"], "hours": hours, "vens": [ven], "shape": shape},
    )
    assert r.status_code == 200, r.text
    context.target = r.json()


def _planned_slots(ven):
    """The saved target's slots paired with the plan hour each one stands on."""
    body = bff_get("/api/steering/gap", params={"vens": ven}).json()
    plan = {h["start"]: h["plannedKw"] for h in body["planHours"]}
    return [(s, plan.get(s["start"])) for s in body["target"]["slots"]]


def _plan_by_start(ven):
    body = bff_get("/api/steering/gap", params={"vens": ven}).json()
    return {h["start"]: h["plannedKw"] for h in body["planHours"]}


@when('I start the steering target from the plan of "{ven}" for {hours:d} hours capped {below:g} kW below its peak')
def step_target_capped(context, ven, hours, below):
    # The check needs the plan the BFF capped. The VEN can replan between our read and the BFF's
    # (a shiftable load started by an earlier scenario does), so the target counts only when the
    # plan reads the same before and after it was built.
    for _ in range(5):
        before = _plan_by_start(ven)
        planned = [kw for kw in before.values() if kw is not None]
        assert planned, before
        context.cap_kw = round(max(planned) - below, 1)
        _from_plan(context, ven, hours, {"kind": "cap", "capKw": context.cap_kw})
        if _plan_by_start(ven) == before:
            context.plan_by_start = before
            return
    raise AssertionError("the plan of " + ven + " changed during every one of 5 tries")


@then("no target hour is above the cap and the target holds the plan's energy, less what has no room below the cap, within {kwh:g} kWh")
def step_target_capped_check(context, kwh):
    slots = context.target["slots"]
    pairs = [(s, context.plan_by_start.get(s["start"])) for s in slots]
    pairs = [(s, p) for s, p in pairs if p is not None]
    assert pairs, "no target hour stands on a planned hour"
    cap = context.cap_kw
    assert all(s["targetKw"] <= cap + 0.05 for s, _ in pairs), (cap, pairs)
    # The cap moves the energy above it into the lowest hours, never above the cap: what the hours
    # below the cap have no room for is dropped (with a cap below the plan's mean every hour ends
    # at the cap). Rounding to 0.1 kW per hour is the tolerance.
    plan = [p for _, p in pairs]
    shaved = sum(max(0.0, p - cap) for p in plan)
    room = sum(max(0.0, cap - p) for p in plan)
    expected_kwh = sum(plan) - max(0.0, shaved - room)
    target_kwh = sum(s["targetKw"] for s, _ in pairs)
    assert abs(target_kwh - expected_kwh) <= kwh, (target_kwh, expected_kwh, shaved, room)


@when('I start the steering target flattened from the plan of "{ven}" for {hours:d} hours')
def step_target_flat(context, ven, hours):
    _from_plan(context, ven, hours, {"kind": "flatten"})
    context.steered_ven = ven


@then("every target hour the plan covers holds the same value")
def step_target_flat_check(context):
    values = {s["targetKw"] for s, p in _planned_slots(context.steered_ven) if p is not None}
    assert len(values) == 1, values


@then('within {seconds:d} seconds the Weather page of "{ven_label}" says its forecasts are {pin_state}')
def step_weather_pin(context, seconds, ven_label, pin_state):
    want = {"pinned": True, "live": False}[pin_state]
    poll_until(
        lambda: requests.get(f"{VEN_URLS[ven_label]}/weather", timeout=30).json().get("forecast_pin", {}),
        lambda pin: pin.get("pinned") is want,
        timeout=seconds,
        interval=3,
        description=f"{ven_label} forecasts {pin_state}",
    )


@then('within {seconds:d} seconds the fleet shows "{ven}" with its forecasts pinned')
def step_fleet_pinned(context, seconds, ven):
    def pin():
        vens = bff_get("/api/fleet/power").json()["vens"]
        return next((v.get("forecastPin") or {} for v in vens if v["venName"] == ven), {})

    poll_until(pin, lambda p: p.get("pinned") is True, timeout=seconds, interval=3, description=f"{ven} pinned in the fleet")


@then("the advisor run log lists the run as frozen, and its CSV has the baseline row")
def step_run_log(context):
    runs = bff_get("/api/steering/runs?limit=5").json()
    listed = next((r for r in runs if r["id"] == context.run["id"]), None)
    assert listed is not None and listed["frozen"], runs
    r = bff_get(f"/api/steering/runs/{context.run['id']}/csv")
    assert r.status_code == 200 and r.headers["content-type"].startswith("text/csv"), r.text
    lines = r.text.splitlines()
    assert lines[0].startswith("run_id,round,"), lines[:2]
    assert any(line.split(",")[1] == "0" for line in lines[1:]), "the baseline before round 1: " + str(lines[:3])

