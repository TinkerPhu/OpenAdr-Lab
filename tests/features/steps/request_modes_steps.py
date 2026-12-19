"""Step definitions for WP4.1 (BL-28) EV user-request modes."""

from datetime import datetime, timedelta, timezone
from behave import given, when, then
from features.helpers.api_client import ven_get, ven_post, ven_delete
from features.helpers.wait import poll_until


def _post_mode_session(context, mode, budget_eur, hours=8):
    departure = (datetime.now(timezone.utc) + timedelta(hours=hours)).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )
    body = {
        "asset_id": "ev",
        "target_soc": 0.9,
        "deadlines": [{"latest_end": departure}],
        "mode": mode,
    }
    if budget_eur is not None:
        body["budget_eur"] = budget_eur
    r = ven_post("/user-requests", json=body)
    r.raise_for_status()
    context.mode_session_created_at = datetime.now(timezone.utc)
    context.mode_session = r.json()


@given('I POST a mode EV session with mode "{mode}" and budget {budget:f}')
def step_post_mode_session_budget(context, mode, budget):
    _post_mode_session(context, mode, budget)


@given('I POST a mode EV session with mode "{mode}" and no budget')
@when('I POST a mode EV session with mode "{mode}" and no budget')
def step_post_mode_session_no_budget(context, mode):
    _post_mode_session(context, mode, None)


@when('I POST a mode EV session with mode "{mode}" ending in {hours:g} hours and no budget')
def step_post_mode_session_ending_in(context, mode, hours):
    _post_mode_session(context, mode, None, hours)


@given("the PV plan forecast is pinned to 0 kW")
def step_pin_pv_forecast_zero(context):
    # pv_plan_kw pins every horizon slot of the PV forecast (deterministic,
    # unlike pv_irradiance whose offset decays back toward the sin model).
    r = ven_post("/sim/inject", json={"pv_plan_kw": 0.0})
    r.raise_for_status()


@given("the PV inverter output is capped at 0 kW")
def step_cap_pv_output_zero(context):
    # A manual generation ceiling holds for as long as it is set (Behaviour C), unlike a
    # pv_irradiance inject, which forces one tick and then decays back toward the live model
    # (tau ~47 min): in the morning that drift held a 0.27-1.5 kW gap against a plan pinned to
    # 0 kW (GB-35, 2026-10-11 07:30Z and 08:50Z). The scenario cleanup resets every inject.
    r = ven_post("/sim/inject", json={"pv_generation_limit_kw": 0.0})
    r.raise_for_status()


@when('I wait for a user notification containing "{text}"')
def step_wait_for_notification(context, text):
    """Waits up to 300 s — see `wait_for_new_notification` for why that much."""
    wait_for_new_notification(context, text, timeout_s=300)


@when('I wait at most {seconds:d} seconds for a user notification containing "{text}"')
def step_wait_at_most_for_notification(context, seconds, text):
    """For an edge whose latency the design bounds, so a slow one is a failure, not a wait."""
    wait_for_new_notification(context, text, timeout_s=seconds)


def _notification_fingerprint(note):
    # "New" cannot mean "a new id": the notifier deduplicates by `dedup_key`, so
    # raising the same notification again increments `count` and advances
    # `last_seen_at` on the *existing* entry. An id-based check was the first fix
    # here and it turned a false pass into a false failure -- the edge fired, the
    # ring said so, and the step never saw it. The fingerprint is what actually
    # changes when a notification is raised again.
    return (note.get("id"), note.get("count"), note.get("last_seen_at"))


def record_notification_baseline(context):
    """The notification ring as it stands when the scenario starts (`before_scenario`).

    Only a notification raised from here on counts for a wait. The ring is
    cumulative and survives between scenarios, so matching against all of it lets
    a re-run "pass" in 0.1s on the previous run's notifications (observed
    2026-09-22). Taken at the scenario's start, not at its first wait: an edge the
    scenario's own action raises before that wait begins must still count. Taking
    it at the first wait failed `reactive_correction_notifications.feature`
    (2026-12-19): the inject raised "active" and "cleared" within 8 s, before the
    wait step ran, so both were in the baseline and the wait timed out on a feed
    that held them.
    """
    r = ven_get("/notifications")
    context.notification_baseline = (
        {_notification_fingerprint(n) for n in r.json()} if r.ok else set()
    )


def wait_for_new_notification(context, text, timeout_s):
    # The hook records the baseline for every scenario with a notification wait;
    # this is the fallback for a scenario it did not recognise.
    if not hasattr(context, "notification_baseline"):
        record_notification_baseline(context)
    before = context.notification_baseline
    fingerprint = _notification_fingerprint

    def fetch():
        r = ven_get("/notifications")
        if not r.ok:
            return None
        return r.json()

    def has_text(notes):
        return notes is not None and any(
            text in n.get("message", "") and fingerprint(n) not in before for n in notes
        )

    # The 300 s default is for notifications raised by a plan cycle (budget, shortfall),
    # which can take a replan or two to appear.
    context.notifications = poll_until(
        fetch,
        has_text,
        timeout=timeout_s,
        interval=5,
        description=f"notification feed contains '{text}'",
    )


@when("I wait for the VEN plan to be recomputed after the mode session")
def step_wait_plan_after_mode_session(context):
    cutoff = context.mode_session_created_at

    def fetch():
        r = ven_get("/plan")
        if not r.ok:
            return None
        body = r.json()
        return body if isinstance(body, dict) else None

    def is_fresh(plan):
        if plan is None or "id" not in plan:
            return False
        raw = plan.get("created_at", "")
        try:
            return datetime.fromisoformat(raw.replace("Z", "+00:00")) > cutoff
        except ValueError:
            return False

    context.mode_plan = poll_until(
        fetch,
        is_fresh,
        timeout=180,
        interval=5,
        description="VEN /plan recomputed after the mode session",
    )


def _asset_allocations(plan, asset_id):
    return [
        (slot.get("slot_index"), a.get("power_kw"))
        for slot in plan.get("slots", [])
        for a in slot.get("allocations", [])
        if a.get("asset_id") == asset_id and a.get("power_kw", 0.0) > 0.01
    ]


@then('the recomputed plan has no "{asset_id}" allocations')
def step_plan_has_no_asset_alloc(context, asset_id):
    # step_wait_plan_after_mode_session only guarantees a plan *stamped* after the
    # mode session was created — a cycle already in flight when the session lands
    # can still finish and get a fresh created_at without having read it (TOCTOU on
    # wall-clock freshness, not plan content; see comfort_steps.py's identical fix).
    # Re-poll /plan itself if the captured snapshot doesn't already satisfy this.
    if _asset_allocations(context.mode_plan, asset_id):
        def fetch():
            r = ven_get("/plan")
            return r.json() if r.ok else None

        context.mode_plan = poll_until(
            fetch,
            lambda plan: plan is not None and not _asset_allocations(plan, asset_id),
            timeout=30,
            interval=3,
            description=f"plan has no {asset_id} allocations",
        )
    offending = _asset_allocations(context.mode_plan, asset_id)
    assert not offending, f"expected no {asset_id} allocations, got {offending}"


@then("the mode EV session is deleted")
def step_delete_mode_session(context):
    request_id = context.mode_session["id"]
    r = ven_delete(f"/user-requests/{request_id}")
    assert r.status_code in (204, 404), f"unexpected status {r.status_code}"


@then("the sim inject state is reset")
def step_reset_inject(context):
    r = ven_post("/sim/inject/reset", json=None)
    assert r.ok, f"inject reset failed: {r.status_code}"


@when('I POST a mode heater request with mode "{mode}" ending in {hours:g} hours')
def step_post_mode_heater_request(context, mode, hours):
    # A temperature target one degree above the injected reading: the heater's own time to
    # target (loss included) is minutes, so the latest start is the deadline less that and the
    # margin.
    departure = (datetime.now(timezone.utc) + timedelta(hours=hours)).strftime(
        "%Y-%m-%dT%H:%M:%SZ"
    )
    r = ven_post(
        "/user-requests",
        json={
            "asset_id": "heater",
            "target_temp_c": 21.0,
            "deadlines": [{"latest_end": departure}],
            "mode": mode,
        },
    )
    r.raise_for_status()
    context.mode_session = r.json()
