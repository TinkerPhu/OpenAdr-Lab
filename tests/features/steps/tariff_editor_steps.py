"""Step definitions for the tariff editor use case (tariff_editor.feature)."""

from datetime import datetime, timedelta, timezone

from behave import given, when, then
from features.helpers.api_client import bff_get, bff_post, ven_get
from features.helpers.tariff import price_at
from features.helpers.ui import tid
from features.helpers.wait import poll_until

HOURS = 24
# A recognisable day: 0.10 all day except a cheap and an expensive hour, so a wrong shift, a
# missing repeat and a flattened series all fail differently.
PATTERN_PRICES = [0.10] * HOURS
PATTERN_PRICES[1] = 0.33
PATTERN_PRICES[17] = 0.45
CHECK_HOUR = 1


def _iso(t):
    return t.strftime("%Y-%m-%dT%H:%M:%SZ")


def _next_hour():
    return (datetime.now(timezone.utc) + timedelta(hours=1)).replace(minute=0, second=0, microsecond=0)


def _draft_body(start, forever=True):
    """The event body the editor's `toEventInput` produces: explicit starts and durations,
    the recurrence in event.duration, and the payload descriptors."""
    body = {
        "eventName": "tariff-editor-daily",
        "priority": 0,
        "intervalPeriod": {"start": _iso(start)},
        "payloadDescriptors": [{"payloadType": "PRICE", "units": "KWH", "currency": "EUR"}],
        "intervals": [
            {
                "id": h,
                "intervalPeriod": {"start": _iso(start + timedelta(hours=h)), "duration": "PT1H"},
                "payloads": [{"type": "PRICE", "values": [PATTERN_PRICES[h]]}],
            }
            for h in range(HOURS)
        ],
    }
    if forever:
        body["duration"] = "P9999Y"
    return body


@when("I request the signal registry from the BFF")
def step_request_registry(context):
    r = bff_get("/api/signals/registry")
    assert r.ok, r.text
    context.signal_registry = r.json()


@then('the signal registry declares "{payload_type}" in "{units}" and "{currency}"')
def step_registry_declares(context, payload_type, units, currency):
    row = next((x for x in context.signal_registry if x["payloadType"] == payload_type), None)
    assert row is not None, f"{payload_type} missing from {context.signal_registry}"
    assert (row["units"], row["currency"]) == (units, currency), row


@when("I preview a 24-hour tariff that repeats forever over {hours:d} hours through the BFF")
def step_preview_forever(context, hours):
    start = _next_hour()
    r = bff_post(
        "/api/signals/preview",
        json={"event": _draft_body(start), "from": _iso(start), "to": _iso(start + timedelta(hours=hours))},
    )
    assert r.ok, r.text
    context.tariff_preview = r.json()


@then("the preview holds {count:d} bands")
def step_preview_count(context, count):
    assert len(context.tariff_preview["bands"]) == count, len(context.tariff_preview["bands"])


@then("the second day of the preview repeats the first")
def step_preview_repeats(context):
    bands = context.tariff_preview["bands"]
    first, second = bands[:HOURS], bands[HOURS:]
    assert [b["value"] for b in first] == PATTERN_PRICES
    assert [b["value"] for b in second] == PATTERN_PRICES


@then("the preview is not truncated")
def step_preview_not_truncated(context):
    assert context.tariff_preview["truncated"] is False


def _publish_pattern(context, start):
    """Publish the daily pattern from `start`; the checks read it on the day after the next hour."""
    context.pattern_day_start = _next_hour()
    body = _draft_body(start)
    body["programID"] = context.saved_program_id
    r = bff_post("/api/events", json=body)
    assert r.ok, r.text
    context.rate_event_id = r.json()["id"]  # the scenario cleanup removes events by this id


@given("the tariff editor publishes a daily PRICE pattern that repeats forever")
def step_publish_pattern(context):
    _publish_pattern(context, _next_hour())


@given("a daily PRICE pattern that repeats forever was published {days:d} days ago")
def step_publish_old_pattern(context, days):
    # Whole days back, so the pattern's hours line up with the next hour's as in the fresh case;
    # 84 days are 2016 hourly intervals, past the 2000 a receiver unrolls (GB-79).
    _publish_pattern(context, _next_hour() - timedelta(days=days))


@when("I wait for the VEN /tariffs endpoint to show the pattern's price on the second day")
def step_wait_second_day(context):
    at = context.pattern_day_start + timedelta(days=1, hours=CHECK_HOUR, minutes=10)

    def fetch():
        resp = ven_get("/tariffs")
        return resp.json() if resp.ok else []

    context.ven_rates = poll_until(
        fetch,
        lambda rates: isinstance(rates, list) and price_at(rates, at) == PATTERN_PRICES[CHECK_HOUR],
        timeout=90,
        description="VEN /tariffs carries the repeated pattern into the second day",
    )
    context.second_day_at = at


@then("the VEN /tariffs price on the second day equals the pattern's price at that hour")
def step_second_day_equals(context):
    assert price_at(context.ven_rates, context.second_day_at) == PATTERN_PRICES[CHECK_HOUR]


@then("the VEN /tariffs price on the second day differs from the one an hour earlier")
def step_second_day_differs(context):
    earlier = price_at(context.ven_rates, context.second_day_at - timedelta(hours=1))
    assert earlier == PATTERN_PRICES[CHECK_HOUR - 1], earlier
    assert earlier != PATTERN_PRICES[CHECK_HOUR]


# -- the operator's path: drag on the chart, publish from the editor --


PREFIX = "steer-tariff"


def _price_cells(page):
    """{cell test id: text} of every PRICE cell of the editor's rows."""
    return page.evaluate(
        """() => Object.fromEntries([...document.querySelectorAll('[data-testid^="steer-tariff-cell-PRICE-"]')]
            .map(el => [el.dataset.testid, el.value]))"""
    )


@when('I open the Steering editor for "{ven}" and load the tariff in force')
def step_open_editor(context, ven):
    page = context.ui.page
    page.click(tid("nav-steering"))
    page.wait_for_selector(tid("steering-heading"))
    page.click(tid("ven-picker-single"))
    page.click(tid(f"ven-pick-{ven}"))
    # The rows start at the interval holding now; row i is that hour plus i.
    context.editor_start = datetime.now(timezone.utc).replace(minute=0, second=0, microsecond=0)
    page.wait_for_selector(tid(f"{PREFIX}-cell-PRICE-1"), timeout=60000)
    # One VEN has one tariff in force, so Load current loads it without asking.
    page.click(tid(f"{PREFIX}-load-current"))
    poll_until(
        lambda: _price_cells(page).get(f"{PREFIX}-cell-PRICE-1"),
        lambda v: v is not None and float(v) == PATTERN_PRICES[0],
        timeout=60,
        description="the editor holds the published pattern from the next hour",
    )
    # A handle exists only once the BFF has resolved the draft into bands to draw them on.
    page.wait_for_selector('[data-testid^="handle-value-"]', state="attached", timeout=60000)


@when("I select the editor columns {first:d} to {last:d} and add {delta:g} to the import price")
def step_cell_operation(context, first, last, delta):
    page = context.ui.page
    context.cells_before = _price_cells(page)
    context.op_columns = set(range(first, last + 1))
    page.click(tid(f"{PREFIX}-col-{first}"))
    page.click(tid(f"{PREFIX}-col-{last}"), modifiers=["Shift"])
    page.wait_for_selector(f'{tid(f"{PREFIX}-ops-count")}:has-text("{last - first + 1} columns selected")', timeout=5000)
    page.select_option(tid(f"{PREFIX}-ops-signal"), "PRICE")
    page.select_option(tid(f"{PREFIX}-ops-op"), "add")
    page.fill(tid(f"{PREFIX}-ops-operand"), str(delta))
    page.click(tid(f"{PREFIX}-ops-apply"))
    context.op_delta = delta


@then("only those columns' import price changed, each by the amount added")
def step_cell_operation_result(context):
    page = context.ui.page
    after = poll_until(
        lambda: _price_cells(page),
        lambda c: any(c.get(k) != v for k, v in context.cells_before.items()),
        timeout=10,
        description="the operation reaches the rows",
    )
    for cell, before in context.cells_before.items():
        col = int(cell.rsplit("-", 1)[1])
        if col in context.op_columns:
            assert abs(float(after[cell]) - (float(before) + context.op_delta)) < 1e-9, (cell, before, after[cell])
        else:
            assert after[cell] == before, (cell, before, after[cell])


@when("I drag a price handle on the chart to the top of the plot")
def step_drag_handle(context):
    page = context.ui.page
    context.cells_before = _price_cells(page)
    # The editor holds PRICE and EXPORT_PRICE; this scenario edits and checks the PRICE row.
    handle = page.locator('[data-testid^="handle-value-"][data-payload-type="PRICE"]').first
    # The editor card sits below the VENs and published cards: bring the chart into the
    # viewport, or elementFromPoint (and the mouse) cannot reach the handle.
    page.locator(f'{tid(f"{PREFIX}-editor")} .recharts-cartesian-grid').first.scroll_into_view_if_needed()
    box = handle.bounding_box()
    x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
    covering = page.evaluate(
        "([x, y]) => document.elementFromPoint(x, y)?.dataset?.testid ?? document.elementFromPoint(x, y)?.tagName",
        [x, y],
    )
    assert covering == (handle.get_attribute("data-testid")), (
        f"something else sits over the handle at ({x:.0f}, {y:.0f}): {covering}"
    )
    page.mouse.move(x, y)
    page.mouse.down()
    # Measured after the press: pressing selects the row, and nothing may have moved the chart.
    top = page.locator(f'{tid(f"{PREFIX}-editor")} .recharts-cartesian-grid').first.bounding_box()["y"] + 1
    page.mouse.move(x, top, steps=12)
    page.wait_for_selector(tid("drag-readout"), timeout=5000)
    context.drag_readout = page.locator(tid("drag-readout")).text_content()
    page.mouse.up()


@then("exactly one row price changed, to the value the drag readout showed")
def step_one_price_changed(context):
    page = context.ui.page
    changed = poll_until(
        lambda: {k: v for k, v in _price_cells(page).items() if context.cells_before.get(k) != v},
        lambda c: len(c) >= 1,
        timeout=10,
        description=f"the dragged price reaches the rows (readout {context.drag_readout!r})",
    )
    assert len(changed) == 1, f"a drag edits one interval, the rows changed {changed}"
    (cell, text), = changed.items()
    context.dragged_row = int(cell.rsplit("-", 1)[1])
    context.dragged_price = float(text)
    shown = float(context.drag_readout.split()[0])
    assert abs(context.dragged_price - shown) < 1e-9, f"row {text}, readout {context.drag_readout!r}"
    assert context.dragged_price != float(context.cells_before[cell]), "the drag moved nothing"


@when("I publish the draft from the editor")
def step_publish_draft(context):
    page = context.ui.page
    listed = bff_get("/api/events")
    assert listed.ok, listed.text
    context.event_ids_before_publish = {e["id"] for e in listed.json()}
    page.click(tid(f"{PREFIX}-publish-btn"))
    page.click(tid(f"{PREFIX}-publish-confirm"))
    page.wait_for_selector(tid(f"{PREFIX}-published-note"), timeout=30000)


@then("the VTN holds the published event in the page's program carrying the dragged price from the current hour")
def step_vtn_holds_published(context):
    listed = bff_get("/api/events")
    assert listed.ok, listed.text
    new = [e for e in listed.json() if e["id"] not in context.event_ids_before_publish]
    assert len(new) == 1, [(e["id"], e["programID"]) for e in new]
    event = new[0]
    # The editor publishes into the page's program, the first the BFF lists, not into the program
    # of the tariff it loaded: the stack holds many programs, so the scenario must not assume its own.
    programs = bff_get("/api/programs")
    assert programs.ok, programs.text
    assert event["programID"] == programs.json()[0]["id"], (event["programID"], programs.json()[0]["id"])
    context.published_event = event
    context.created_event = {"id": event["id"]}  # removed by the scenario cleanup
    assert event["intervalPeriod"]["start"].startswith(_iso(context.editor_start)[:13]), event["intervalPeriod"]
    prices = [iv["payloads"][0]["values"][0] for iv in event["intervals"]]
    assert len(prices) == HOURS, prices
    # Row i is the hour after the editor's start by i; the published pattern began an hour later.
    expected = [None] + PATTERN_PRICES[: HOURS - 1]
    expected[context.dragged_row] = context.dragged_price
    assert prices[1:] == expected[1:], prices
    # The VTN stores the duration in its long form ("P9999Y0M0DT0H0M0S").
    assert (event.get("duration") or "").startswith("P9999Y"), event.get("duration")
    assert event["targets"] == ["ven-1"], event["targets"]


@when("I wait for the VEN /tariffs endpoint to show the dragged price")
def step_wait_dragged_price(context):
    at = context.editor_start + timedelta(hours=context.dragged_row, minutes=10)
    if at < datetime.now(timezone.utc):
        at += timedelta(days=1)  # the current hour's row: its next occurrence

    def fetch():
        resp = ven_get("/tariffs")
        return resp.json() if resp.ok else []

    poll_until(
        fetch,
        lambda rates: isinstance(rates, list) and price_at(rates, at) == context.dragged_price,
        timeout=120,
        description="VEN /tariffs carries the price dragged on the chart",
    )
