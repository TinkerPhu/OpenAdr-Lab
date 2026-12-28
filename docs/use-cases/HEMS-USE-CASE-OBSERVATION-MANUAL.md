# VEN HEMS Use Case Manual — Glass-Box Observation Guide

This manual shows how to observe all 14 HEMS controller use cases using the live lab UI. The Controller page was designed as a "glass box" into the planning engine: every packet, plan slot, rate snapshot, and ledger entry is visible in real time.

**VEN UI:** http://Node1:8214
**VTN UI:** http://Node1:8221

---

## UI Pages at a Glance

| Page | What it shows |
|---|---|
| **Dashboard** | Latest sensor snapshot + three traffic-light status rows (VTN connection, background tasks, plan health). The Energy Ledger card shows each asset's running totals and, under "Closed periods", its archived monthly totals (period, energy, cost, CO₂), newest first; it says so when none has closed yet, when the VEN runs without a history store, or when they could not be loaded |
| **Controller** | Power chart (history + plan), Rate chart, Packets table (fill%), Ledger, Status bar, and the Flexibility & Forecast panel: per asset its feasible import/export band and, in small writing under the asset name, its key features (PV peak power; battery and EV capacity; base load average and maximum over the last 14 days, `-` until history exists) |
| **Planner** | The active plan: header (objective, solve status, phase report), trigger timeline, power stack, and the Decision Matrix: one row per asset the plan scheduled, idle ones included (an unplugged EV or a heater the plan keeps off still has its row), one column per slot, under the tariff and marginal-cost header and above the PV and baseline forecast rows. Below it the Decision Trace |
| **Requests** | User requests table with status chips; form to create new requests; inline cancel |
| **Simulation** | Device state cards (EV SoC, Heater temp, PV output), Setpoints chart, Override sliders |
| **Trace** | Per-tick decision log: mode, active events, setpoints, constraints |
| **Events** | Raw OpenADR events polled from VTN |
| **Devices** | Per-device settings cards (EV overlay, Arbiter, Heater, Shiftable loads, Comfort curve, Baseline Override) |
| **Weather** | The last weather forecast received, each PV array's derived forecast, which source each forecast series is planned on, the location guard, and each array's PV model card (version, constants with the defaults marked, terrain horizon). See "Checking the PV model" |
| **History** | Persisted per-asset/grid/event/report history over a selectable window; the PV and base_load charts additionally overlay the planner's near- and far-horizon forecast for each point against the actual measured value once it's reconciled — a way to see how well the planner's own forecasts held up, not just what happened |

Under a **Diagnostics** nav group (WP-T1–T8): **VTN Status**, **Tasks**, **Event Log**,
**Report Submissions**, **Metrics** — operational/process health, distinct from the HEMS
controller state the pages above show. See `docs/architecture/VEN_ARCHITECTURE.md` §4.10.

The **Controller** page is the primary observation surface for all HEMS use cases. Open it in one browser tab and keep the **Simulation** page open in another. Use the **Requests** page to submit and cancel energy requests without curl.

---

## VEN Profiles Quick Reference

| VEN | Assets | Best for |
|---|---|---|
| **VEN1** | EV 7.4 kW / 60 kWh (SoC 40%) + PV 8 kW + Battery 10 kWh | UC-01, UC-03, UC-05, UC-06, UC-08, UC-09 |
| **VEN2** | Heater 5 kW + PV 12 kW — no EV, no battery | UC-11 (consumption-like), UC-14 |
| **VEN3** | EV 11 kW / 75 kWh (SoC 30%) + Heater 3 kW + PV 6 kW | UC-06, UC-13 |

---

## Observability Summary

| UC | Observable? | Key trigger | Primary page |
|---|---|---|---|
| UC-01 EV Overnight Charge | ✅ Full | User Requests page → New User Request | Controller: Packets + Power chart |
| UC-02 Washing Machine Batch | ⚠️ Concept only — no washing machine in profiles | User Requests page → New User Request (EV as proxy) | Controller: Packets |
| UC-03 PV Surplus Cascade | ✅ Full | Use VEN1, sunny sim time | Controller: Power chart |
| UC-04 Day-Ahead Price Update | ✅ Full | VTN PRICE event | Controller: Rate chart |
| UC-05 Favorable Far-Horizon | ✅ Full | VTN cheap-window PRICE event | Controller: Rate chart + Packets |
| UC-06 Grid Emergency Alert | ✅ Full | VTN IMPORT_CAPACITY_LIMIT=0 | Simulation setpoints + Trace |
| UC-07 Capacity Reservation | ⚠️ Partial — the VEN asks for capacity, but not at a price | VTN IMPORT_CAPACITY_LIMIT | Controller: Capacity card, grid-signal strip |
| UC-08 EV Disconnects Mid-Charge | ✅ Full | Simulation: unplug EV toggle | Controller: Packets (PAUSED) |
| UC-09 Tier Fallback | ✅ Full | User Requests page → New User Request (tight budget) | Controller: Plan card warnings |
| UC-10 Peak Demand Penalty | ⚠️ Partial — no penalty rule UI | Simulation: raise base_load_w | Controller: Power chart (EV steps down) |
| UC-11 Consumption-Only Site | ✅ Full | Use VEN2 or zero PV irradiance | Controller: Power chart (no PV negative) |
| UC-12 VTN Communication Loss | ⚠️ Partial — requires terminal step | `ssh` stop VTN container | Controller: Plan card warnings |
| UC-13 VTN Direct Override | ✅ Full (proxy signal) | VTN IMPORT_CAPACITY_LIMIT event | Simulation + Trace |
| UC-14 Thermal Feedback Loop | ✅ Full | Simulation: ambient_temp_c slider | Simulation HeaterCard + Controller |
| UC-17 EV That Leaves on a Schedule | ✅ Full | Profile: `usage_forecast:` on the EV asset | Devices: EV card + Controller: EV chart |
| UC-18 Several Charging Sessions at Once | ✅ Full | Devices → EV card → Plan Charging, then Plan another | Devices: EV card + Controller: EV chart |
| UC-19 Running Without Planning | ✅ Full | Planner → objective picker → Opportunistic | Planner: Simulated forecast chip + Devices: Arbiter card |

> **Two cases not fully observable:**
> - **UC-02**: No washing machine in any VEN profile. You can create a packet for a `"washer"` asset via the User Requests page, but the simulator won't execute it. Use the EV to observe the same planning behavior (deferral to cheap window).
> - **UC-07**: The VEN proactively requesting additional capacity from the VTN is not yet implemented. Only the opposite direction (VTN sending a capacity limit) is observable. The Capacity card in the Controller status bar shows any active limit.

---

## Prerequisites

1. Open **VTN UI** (http://Node1:8221) — health chip shows **"VTN: ok"**
2. Open **VEN UI** (http://Node1:8214) — health chip shows **"ok"**
3. Navigate to the **Controller** page — you should see seeded packets in the Packets table and a Power chart with trace lines
4. Open the **Simulation** page in a second tab

For use cases that create energy requests, use the **User Requests** page (nav button in the VEN UI). No curl required:
- Click **New User Request** — a monospace JSON textarea opens, prefilled with a working EV example (deadline = tomorrow 07:00)
- Select-all, paste the JSON for the use case, click **Submit**
- Use **Reset to EV example** if you want to start from the prefill again
- Cancel an active request with the trash icon → confirm dialog

If you prefer curl (e.g. for scripting or automation), the CLI equivalents are listed in the **CLI Reference** section at the end of this document. Set up shortcuts:
```bash
VEN1=http://Node1:8211
VEN2=http://Node1:8212
VEN3=http://Node1:8213
```

---

## UC-01: EV Overnight Charge

**Scenario:** User plugs in EV at 18:00, wants 80% SoC by 07:00, budget €3. EV skips expensive peak and charges off-peak.

**What the controller should do:** Peak slots are too expensive (EffectiveCost > ComfortBid at low fill). EV defers to off-peak. SessionFlexibility shows 25 kWh available 20:00–07:00. When off-peak slots enter the near-horizon (become FIRM), the EV starts charging.

**Suggested VEN:** VEN1 (EV SoC 40%, target 80% = 24 kWh needed)

### Setup

1. Switch to **VEN1** in the VEN dropdown

2. Navigate to the **User Requests** page → **New User Request**. Paste this JSON (the dialog is prefilled with a similar example — select-all and replace):

```json
{
  "asset_id": "ev",
  "target_soc": 0.80,
  "desired_power_kw": 7.0,
  "completion_policy": "CONTINUE",
  "deadlines": [
    {
      "latest_end": "TOMORROW_07:00:00Z",
      "max_total_cost_eur": 3.00,
      "max_marginal_rate_eur_kwh": 0.30,
      "min_completion": 0.8
    }
  ]
}
```
Replace `TOMORROW_07:00:00Z` with tomorrow's 07:00 in ISO 8601 (e.g. `2026-03-14T07:00:00+01:00`). The prefilled example already has tomorrow 07:00 — you can also just edit `max_marginal_rate_eur_kwh` to `0.30` in the existing prefill instead of replacing the whole block.

> **If you get a 422 "zero energy" error:** the EV SoC in the simulator is already at or above 80%. Go to the **Simulation** page and lower the EV SoC (e.g. set a manual override or wait for the sim to discharge), then retry.

Click **Submit**. The new row appears in the User Requests table with status **ACTIVE**.

A request ends on its own when its time has passed: an EV request turns **COMPLETED** at its
departure, a heater request at its ready-by time (the heater then goes back to running only when
it pays). If the heater cannot reach a request's target by its ready-by time — its thermostat has
cut out at the top of the band and stays off until it has cooled by `thermostat_delta_c`, or the
time is too short for its power — the plan says so: **Plan History** lists the plan with a
"Heater target not reached" warning, and the notification feed shows it, instead of the plan
proposing heat the heater would refuse. A second heater request replaces the first, which turns **CANCELLED**. Finished requests
stay listed under **Done** for at least 7 days; older ones stay while they are among the 20 most
recently finished.

### What to observe

**Controller → Packets table:**
- New row appears with `asset_id = ev`, status `PENDING` or `SCHEDULED`
- Fill% bar at 0% initially
- Deadline shows tomorrow 07:00
- Estimated cost shows ~€3.00 (budget-limited)

**Controller → Power chart:**
- **Solid lines** (past): `trace_ev` flat at 0 or at current idle level
- **Dashed lines** (future): `plan_ev` shows 0 kW during peak slots, then a step up to ~7 kW at the off-peak boundary (20:00)
- The NOW line divides what has happened from what is planned

**Controller → Rate chart:**
- If a PRICE event is active: you can see the price step at the peak→off-peak boundary
- Without a PRICE event: flat rate is used (no visible step)

**Controller → EV cell chart (blue background band = EV not plugged in):**
- No band: the EV is plugged in, the same as every asset that is always present
- Left of NOW, solid blue band ("Unplugged"): the EV was measured unplugged. A lighter band
  means it was plugged in for part of that interval
- Right of NOW, lighter band with a dashed outline ("Predicted away"): the plan expects the
  EV to be gone — after the request's departure time (07:00 here), until a stated return
- No charging is ever planned under a band; that is the answer to "why doesn't it charge here?"
- Without a usage forecast the future follows the present: unplug the EV on the
  **Simulation** controls and, after the next plan, the whole future is shaded
- **History** page, EV chart: the same band for the day, from the stored one-minute
  samples. Days recorded before this was stored show no band at all

**Controller → Status bar (Plan card):**
- Trigger: `USER_REQUEST`
- Firm cost shows 0 (EV not yet in FIRM zone)

**Controller → Ledger:**
- `ev` row starts accumulating import kWh and cost once charging begins

### Observability note
The VEN processes the new packet within one planning cycle (~20 seconds). The off-peak allocation won't appear in FIRM slots until the near-horizon sliding window reaches 20:00. Run this in the late afternoon or early evening for best timing.

---

## UC-02: Washing Machine Batch Run

**Scenario:** Batch consumer deferred to cheap PV surplus window. The system waits for 12:00 (stronger PV) rather than starting immediately at 10:00 (higher import cost).

> **No washing machine in VEN profiles.** Use the **EV as a proxy** for this planning behavior — the Planner defers any flexible packet to the cheapest window using the same logic.

**Substitute observation:** Create a short EV request with a 2-hour tight window that spans a PV surplus period (midday). The Planner will prefer PV surplus slots.

### Setup

1. Switch to **VEN1**
2. On the **Simulation** page, enable **Manual Irradiance** at 80% to simulate strong PV production
3. Navigate to the **User Requests** page → **New User Request**. Paste this JSON:

```json
{
  "asset_id": "ev",
  "target_energy_kwh": 2.0,
  "desired_power_kw": 7.0,
  "completion_policy": "STOP",
  "deadlines": [
    {
      "latest_end": "TODAY_14:00:00+01:00",
      "max_total_cost_eur": 2.00
    }
  ]
}
```
Replace `TODAY_14:00:00+01:00` with today's 14:00 in ISO 8601 (e.g. `2026-03-12T14:00:00+01:00`). Click **Submit**.

### What to observe

**Controller → Power chart:**
- Plan dashed lines show EV deferred (0 kW in expensive slots, positive kW in cheap/surplus slots)
- `import_cap` and `export_cap` step lines show site capacity limits

**Controller → Packets table:**
- Status `SCHEDULED` — Planner assigned a future start within the cheap window
- Estimated cost reflects PV self-consumption (cheaper than pure grid import)

**Conceptual gap:** Without a real washing machine in the simulator, you won't see a 2 kW fixed ON/OFF asset — only the planning deferral logic, which is identical.

**Cancelling:** a load that has not started yet can be cancelled (`DELETE /user-requests/{id}`): its asset leaves `/sim` and the request is `Cancelled`. Once it is drawing power it cannot — the run is non-interruptible, so the request returns `409` and the asset keeps running to its end. The shiftable load itself answers this (`Asset::is_cancellable`); scenario "Cancelling a shiftable load that is already running is refused" in `tests/features/isolated/shiftable_lifecycle.feature`.

---

## UC-03: PV Surplus Cascade

**Scenario:** Sunny afternoon. PV generates more than site consumes. Cascade: self-consume → charge battery → export.

**What the controller should do:** Planner allocates battery charging at the PV surplus rate (ExportPrice opportunity cost ≈ €0.08). After battery is full, residual surplus is exported. The priority chain is emergent from EffectiveCost, not hardcoded.

**Suggested VEN:** VEN1 (has PV 8 kW + Battery 10 kWh)

### Setup

1. Switch to **VEN1**
2. Navigate to **Simulation** page
3. Enable **Manual Irradiance** and set to **80–100%** (midday equivalent)
4. Wait ~10 seconds for the simulator to tick

### What to observe

**Simulation → PV card:**
- `Output` shows 6–8 kW (positive)
- `Irradiance` at 80%+

**Simulation → Power & Energy card:**
- Net power approaches 0 or goes negative (export) once battery absorbs the surplus
- Export kWh accumulating

**Controller → Power chart (solid lines, past):**
- `trace_pv` shows the export limit (0 = no limit, PV running freely)
- `trace_net` dips toward or below 0 (site importing less / exporting)

**Controller → Ledger:**
- `pv` row: `Export kWh` increasing
- Battery row (if visible by asset_id): import kWh accumulating during charge phase

**Controller → Plan card:**
- Trigger `PERIODIC` — normal replan cycle
- Firm cost shows low values (surplus power has low opportunity cost)

### What you should NOT see
- The system does not first fill the battery, then redirect to export, then to self-consume in separate "modes". It all happens through one allocation pass per planning cycle. The chart shows all three effects simultaneously when the cascade is in progress.

---

## UC-04: Day-Ahead Price Update from VTN

**Scenario:** At 16:00, VTN publishes new prices for tomorrow. Planner replans immediately on RATE_CHANGE trigger, shifting packet allocation to the cheapest new slots.

**What the controller should do:** Rate chart updates. SessionFlexibility for pending packets are recalculated. Estimated costs on packets change to reflect new rates.

### Setup

**VTN UI** (http://Node1:8221):

1. Navigate to **Programs** → **Create**
2. Program Name: `obs-uc04-price` — leave VENs unchecked (open program)
3. Navigate to **Events** → **Create**
4. Event Name: `obs-price-update`, Program: `obs-uc04-price`, Priority: `5`
5. Paste Intervals (use your current time, intervals starting now):
```json
[
  {"id": 0, "intervalPeriod": {"start": "NOW+00:00", "duration": "PT2H"}, "payloads": [{"type": "PRICE", "values": [0.35]}]},
  {"id": 1, "intervalPeriod": {"start": "NOW+02:00", "duration": "PT4H"}, "payloads": [{"type": "PRICE", "values": [0.08]}]},
  {"id": 2, "intervalPeriod": {"start": "NOW+06:00", "duration": "PT2H"}, "payloads": [{"type": "PRICE", "values": [0.22]}]}
]
```
*Example (local time 16:00 CET):*
```json
[
  {"id": 0, "intervalPeriod": {"start": "2026-03-12T16:00:00+01:00", "duration": "PT2H"}, "payloads": [{"type": "PRICE", "values": [0.35]}]},
  {"id": 1, "intervalPeriod": {"start": "2026-03-12T18:00:00+01:00", "duration": "PT4H"}, "payloads": [{"type": "PRICE", "values": [0.08]}]},
  {"id": 2, "intervalPeriod": {"start": "2026-03-12T22:00:00+01:00", "duration": "PT2H"}, "payloads": [{"type": "PRICE", "values": [0.22]}]}
]
```
6. Click **Create**

**VEN UI** — wait up to 30 seconds for poll.

### What to observe

**Controller → Rate chart:**
- Three price steps appear: 0.35 → 0.08 → 0.22 €/kWh
- The NOW line shows which step is currently active
- Import price area (cyan) shows the staircase clearly

**Controller → Plan card:**
- Trigger changes to `RATE_CHANGE` on next replan
- Estimated costs on existing packets update

**Controller → Packets table:**
- If any packet was previously estimated at peak-rate cost, its `Est. Cost €` drops when cheap window appears

**VEN UI → Events:**
- Event `obs-price-update` appears with 3 intervals visible

---

## UC-05: VTN Sends Favorable Far-Horizon Pricing

**Scenario:** VTN offers a cheap incentive window (€0.03/kWh) far in the future. The system holds flexibility and resolves to that window when it enters the near-horizon.

**What the controller should do:** Rate chart shows the cheap window. Packets estimated cost drops sharply. Flexible allocation shifts to cheap window rather than committing early to standard off-peak.

### Setup

This builds on UC-04. If you did UC-04, add one more cheap window further in the future:

**VTN UI** → **Events** → **Create**:
- Event Name: `obs-incentive-window`, Program: `obs-uc04-price` (reuse), Priority: `5`
```json
[
  {"id": 0, "intervalPeriod": {"start": "TONIGHT+02:00", "duration": "PT2H"}, "payloads": [{"type": "PRICE", "values": [0.03]}]}
]
```
*Example — 2 AM tonight:*
```json
[
  {"id": 0, "intervalPeriod": {"start": "2026-03-13T02:00:00+01:00", "duration": "PT2H"}, "payloads": [{"type": "PRICE", "values": [0.03]}]}
]
```

### What to observe

**Controller → Rate chart:**
- Cheap window at €0.03 visible as a deep dip in the import price area
- The step is clearly distinct from the surrounding €0.08–0.22 rates

**Controller → Packets table:**
- `Est. Cost €` on EV packet drops significantly (e.g. €3.00 → ~€1.74)
- This is the key behavioral signal: the system recognized the cheap window and updated its estimate

**Controller → Power chart (dashed future lines):**
- `plan_ev` should show 0 kW in the hours before the cheap window, then a spike to ~7 kW during it

### Key insight to verify
The power chart shows the EV packet is NOT pre-committed to the 18:00–20:00 off-peak window anymore. It is waiting for the 02:00 window. This is the SessionFlexibility mechanism at work.

---

## UC-06: Grid Emergency Alert

**Scenario:** VTN signals emergency — EV pauses, heater reduces, battery (if present) discharges. Site net import drops sharply.

**What the controller should do:** Import capacity limit 0 is an emergency signal. The dispatcher enforces the 0 kW site limit — EV charge drops to 0. Any packet in progress transitions to PAUSED.

**Suggested VEN:** VEN1 or VEN3 (both have EV)

### Setup

**VTN UI** → **Programs** → **Create**:
- Name: `obs-uc06-emergency` — check **VEN1** only (or VEN3)

**VTN UI** → **Events** → **Create**:
- Name: `obs-emergency`, Program: `obs-uc06-emergency`, Priority: `0`
- Intervals:
```json
[{"id": 0, "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [0.0]}]}]
```
*(No intervalPeriod = active indefinitely until edited or deleted)*

**VEN UI** — wait up to 30 seconds.

### What to observe

**Simulation page:**
- **EV card**: Current charging drops to 0 kW
- **Power & Energy card**: Net import drops (EV + possibly heater reduced)

**Trace page (GET /trace/events):**
- `CapacityChange` event: `import_limit_kw = 0.0`
- `PlanCycle` event: triggered by `CapacityChange` — plan replans around 0 kW limit

**Controller → Power chart (solid trace lines):**
- `trace_ev` drops to 0 at the moment the event was received
- `trace_net` drops correspondingly

**Controller → Packets table:**
- EV packet status changes to `PAUSED`
- Fill% bar freezes (no energy being delivered)

### Ending the emergency

1. **VTN UI** → Events → find `obs-emergency` → click edit (pencil)
2. Add Start Time (when it began) and Duration (e.g. `PT5M`)
3. Save — VEN picks up the update within 30s and resumes charging

---

## UC-07: VTN Capacity Reservation Request

> **Partial observability.** The VEN proactively requesting additional capacity from the VTN (sending an `OadrCapacityRequest`) is **not implemented** in the current lab. Only the reverse direction — the VTN informing the VEN of a capacity limit — is observable.

**What IS observable:** The VTN can send an `IMPORT_CAPACITY_LIMIT` event. The Controller Capacity card reflects it immediately. The Planner respects it when allocating future slots (import_cap step line in Power chart).

### Setup

**VTN UI** → **Programs** → **Create**:
- Name: `obs-uc07-capacity` — check **VEN1**

**VTN UI** → **Events** → **Create**:
- Name: `obs-capacity-limit`, Priority: `3`
- Intervals:
```json
[{"id": 0, "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [5.0]}]}]
```

### What to observe

**Controller → Status bar, Capacity card:**
- `Import limit: 5.0 kW` appears within 30 seconds

**Controller → Power chart (future dashed lines):**
- `import_cap` step line appears at 5 kW across all future plan slots
- `plan_net` will not exceed 5 kW in the dashed future allocation

**Controller → Plan card:**
- Trigger `CAPACITY_CHANGE` on next replan
- If EV would have charged at 7 kW but site baseline is 0.5 kW: effective limit for EV = 5 − 0.5 = 4.5 kW. The plan allocates accordingly.

### Subscriptions and reservations apply in their own window (GB-48)

`IMPORT_CAPACITY_SUBSCRIPTION` / `IMPORT_CAPACITY_RESERVATION` events (and the export pair) are
schedules, like the limit. Give an event an `intervalPeriod` and its value binds only inside it:

- a reservation announced for tomorrow raises the planned import cap only for tomorrow's slots
  (Controller → Rate chart: the dashed *Import allowance* line steps up inside the window);
- once the limit schedule runs out, the subscription is the default limit (OpenADR 3.1 User Guide
  §8.10.1), so slots after the last limit are capped at it rather than left unlimited;
- a limit takes effect at its start and ends at its end: the Capacity card and the dispatcher turn
  over at the boundary, without waiting for the next 30 s event poll;
- the *requesting +N kW* chip shrinks while a reservation window runs, because the request is measured
  against the allowance at that moment.

Pinned by the BDD scenarios in `ven_capacity_schedule.feature` and `ven_capacity_reservation.feature`.

### The VEN asking for more capacity (R-76, 2026-10-04)

Half of Step5 is now observable. When a VTN event declares an import subscription or
reservation that binds below what the site can physically draw, the VEN reports the shortfall as
`IMPORT_RESERVATION_CAPACITY` — the spec's "amount of additional import capacity requested" — on
any obligation asking for that payload type.

**Controller → grid-signal strip:**
- the Capacity chip gains `requesting +N kW import` beside the `subscription`/`reservation` it is
  measured against, where N is the site's max-effort capability less the contracted allowance

**What this is not:** live site headroom. Those are different quantities, and reporting headroom
here was the R-76 defect. The chip and the payload stay silent at `0` whenever no allowance is
declared — the normal state in this lab, where no program issues subscription or reservation
events. To see a non-zero request, grant an allowance below the profile's physical rating, the way
`tests/features/ven_reporting_out.feature`'s `@r-76` scenario does with 2 kW.

### What is still NOT observable
The other half of Step5: the **economics**. The VEN does not evaluate whether a reservation would
pay off, and does not send the companion `IMPORT_RESERVATION_FEE` saying what it would pay (€0.80
for 5 kW in the scenario). It reports what it wants, not what that want is worth to it — so a VTN
cannot price the request. That evaluation is unimplemented.

---

## UC-08: EV Disconnects Mid-Charge

**Scenario:** EV is charging. User unplugs. Packet goes to PAUSED. When EV is reconnected, packet resumes and completes normally.

**What the controller should do:** `ASSET_STATE_CHANGE` trigger → Planner sees EV not available → clears all EV allocations → packet PAUSED. On reconnect: replans and resumes.

### Setup

1. Select **VEN1** (EV active and charging, or create a charge request from UC-01)
2. Open **Simulation** page
3. Find the **EV Charger** card — toggle **Plugged in** to **off**
4. Wait ~5 seconds (one simulator tick + reactor cycle)

### What to observe

**Simulation → EV card:**
- `Plugged` chip changes from green "Plugged" to grey "Unplugged"
- `Charging: 0 kW`

**Trace page:**
- New entry shows EV setpoint 0, constraints empty for EV

**Controller → Packets table:**
- EV packet status: `ACTIVE` → `PAUSED`
- Fill% bar freezes at current value
- Row is still visible (not removed)

**Controller → Power chart:**
- `trace_ev` drops to 0 at disconnect timestamp

Now **reconnect** the EV: toggle **Plugged in** back to **on**.

**Controller → Packets table:**
- Status transitions: `PAUSED` → `SCHEDULED` → `ACTIVE` (within one plan cycle, ~20s)
- Fill% bar resumes incrementing

**Controller → Power chart:**
- `trace_ev` resumes, `plan_ev` shows remaining allocation

### What to verify
The `accumulated_cost_eur` in the Ledger carries over across the disconnect — budget is not reset.

---

## UC-09: Tier Fallback on Time Constraint

**Scenario:** User has two deadline tiers — tonight (urgent, high budget) and Friday (relaxed, very low budget). Neither tier is feasible given current rates. System falls back to CONTINUE mode with lowest priority.

**What the controller should do:** Plan warns that Tier 0 can't be met (insufficient time). Tier 1 is also infeasible (€0.10 max rate — everything is more expensive). Packet stalls.

### Setup

Navigate to the **User Requests** page → **New User Request**. Paste this JSON:

```json
{
  "asset_id": "ev",
  "target_soc": 0.80,
  "desired_power_kw": 7.0,
  "completion_policy": "CONTINUE",
  "deadlines": [
    {
      "latest_end": "TODAY_22:00:00+01:00",
      "max_total_cost_eur": 5.00,
      "max_marginal_rate_eur_kwh": 0.50
    },
    {
      "latest_end": "FRIDAY_18:00:00+01:00",
      "max_total_cost_eur": 1.00,
      "max_marginal_rate_eur_kwh": 0.10
    }
  ]
}
```
Replace `TODAY_22:00:00+01:00` with tonight's 22:00 and `FRIDAY_18:00:00+01:00` with this Friday's 18:00 in ISO 8601. Click **Submit**.

For Tier 0 to fail by time: run this in the afternoon when fewer than ~4.3h of off-peak remain before 22:00.
For Tier 1 to fail by budget: the €0.10 max marginal rate is below all available rates (off-peak is €0.12+), so it will always fail.

### What to observe

**Controller → Packets table:**
- Packet appears with status `PENDING`
- Estimated cost may be shown as €0 or minimal (no feasible allocation found)
- Deadline shows the first tier's deadline

**Controller → Plan card:**
- `Warnings` chip shows 1 or more warnings (yellow chip)

**Controller → Status bar, Plan card:**
- Warning count > 0

To inspect warning details: `GET http://Node1:8211/plan` — the `warnings` array in the JSON contains the message text (`"EV can only reach ~X% of target by tonight"` etc.). The **User Requests** page also shows the stalled request with status `ACTIVE` and estimated cost at or near €0.

### Repairing the situation

On the **User Requests** page, find the stalled user request and click the **delete (trash) icon** → confirm. Then open **New User Request** and paste the same JSON as above, with `max_total_cost_eur` on Tier 1 changed from `1.00` to `4.00`.

---

## UC-10: Peak Demand Penalty Avoidance

**Scenario:** An unmodeled device (dishwasher) causes a site load spike. Planner reduces EV power to prevent a rolling-average threshold breach.

> **Partial observability.** Penalty rules are configured in the profile YAML but not exposed in the UI. You can observe the *effect* — EV power reduction when base load spikes — but not the penalty rule logic directly.

**Suggested VEN:** VEN1 (has EV to reduce)

### Setup

1. Select **VEN1**
2. On **Simulation** page, note the current base load (~500 W)
3. Confirm EV is charging on **Controller → Packets table** (status ACTIVE)
4. On **Simulation** page, drag **Base load** slider from 500 W to **3000 W** (simulating a 2.5 kW unmodeled appliance turning on)

### What to observe

**Simulation → Power & Energy card:**
- Net import jumps (EV 7 kW + base load 3 kW = ~10 kW)

**Controller → Power chart (solid trace lines):**
- `trace_net` shows the load spike at the moment you changed the slider

**Planner reaction (within ~20 seconds):**
- If the total load approaches a capacity threshold, the Planner may reduce EV allocation
- `plan_ev` in the dashed future may show a reduced value (e.g. 5 kW instead of 7 kW)
- `trace_ev` in subsequent ticks reflects the actual commanded power

**Trace page:**
- New entries show updated constraints or reduced setpoints

### What you cannot see
The PenaltyRule entity (threshold €100, measurement window PT15M, rolling average) is not exposed in the UI. To inspect it directly: `GET http://Node1:8211/plan` and look at the plan JSON for `phase_6_diagnostics` or check the Rust logs on Node1.

---

## UC-11: Consumption-Only Site (No PV, No Battery)

**Scenario:** Site has only controllable loads — EV and heater. No generation. Planning value is load shifting (off-peak only), no PV self-consumption cascade.

**What the controller should do:** Power chart never goes negative (no export). No battery allocation. SessionFlexibility still work — EV shifts to off-peak. Rate chart shows the available price windows.

### Option A: Use VEN2 (no EV, no battery)

VEN2 has only a heater and PV. To make it consumption-only:

1. Select **VEN2** in the VEN dropdown
2. On **Simulation** page, enable **Manual Irradiance** and set to **0%**
3. Now the site has only the heater drawing power from the grid

**Controller → Power chart:**
- `trace_pv` = 0 (no PV output)
- `trace_net` is always positive (only importing, never exporting)
- No battery lines visible

### Option B: Force VEN1 to consumption-only

1. Select **VEN1**
2. On **Simulation** page, enable **Manual Irradiance** at **0%**
3. This removes PV surplus — battery has nothing to charge from

**Controller → Power chart:**
- `trace_pv` = 0
- `trace_net` = EV + heater + base load (all positive, grid import only)

### What to observe

**Controller → Power chart:**
- Solid lines always above 0 (importing, never exporting)
- Plan dashed lines show EV deferred to cheapest available time window (no PV surplus to exploit)

**Controller → Plan card:**
- Firm cost is purely grid import cost (no zero-cost surplus allocation)

**Controller → Ledger:**
- `Export kWh` column stays at 0.000
- `Cost €` accumulates for all energy (no free/cheap surplus)

---

## UC-12: VTN Communication Loss

**Scenario:** VTN network drops. System operates on cached rates. After rates expire, Planner uses stale-rate policy. On reconnection, replans with fresh data.

> **Partial observability.** Requires stopping the VTN container via terminal. After that, all effects are observable in the Controller UI.

### Setup

```bash
ssh Node1 "cd /srv/docker/openadr_lab && docker compose -f VTN/docker-compose.yml stop vtn"
```

Wait 60–90 seconds (VEN poll interval).

### What to observe

**VEN UI → Health chip:**
- May still show "ok" (VEN is healthy, VTN is unreachable)

**Controller → Plan card:**
- Warnings chip appears with 1+ warnings
- Warning message includes text about VTN offline / stale rates

**Controller → Rate chart:**
- Rate data stops updating (snapshots don't refresh)

**Controller → Events page:**
- Event list stops updating (no new events from VTN)

Wait until cached rates would normally expire (if day-ahead rates were loaded, this takes hours — for a quick test, the plan warning about "operating on cached rates" appears within minutes).

### Restore

```bash
ssh Node1 "cd /srv/docker/openadr_lab && docker compose -f VTN/docker-compose.yml start vtn"
```

Wait 30 seconds for VEN to reconnect. Controller Plan card should show `RATE_CHANGE` trigger as the fresh rates arrive.

---

## UC-13: VTN Direct Override (DISPATCH_SETPOINT)

**Scenario:** VTN sends a direct power setpoint to the heat pump (or EV). System bypasses normal planning and dispatches immediately.

> **Proxy signal.** `DISPATCH_SETPOINT` is the OpenADR payload type for direct control. In the lab, use `IMPORT_CAPACITY_LIMIT` to achieve the same observable effect: the dispatcher enforces the site import limit and the Trace/Simulation pages show the constraint in action.

**Suggested VEN:** VEN3 (has both EV and heater)

### Setup

**VTN UI** → **Programs** → **Create**:
- Name: `obs-uc13-override` — check **VEN3**

**VTN UI** → **Events** → **Create**:
- Name: `obs-dispatch-override`, Priority: `2`
- Intervals (active for 5 minutes from now):
```json
[
  {
    "id": 0,
    "intervalPeriod": {"start": "NOW+00:00", "duration": "PT5M"},
    "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [3.0]}]
  }
]
```

### What to observe

**Simulation page (VEN3):**
- **EV card**: Charging power reduces to stay within the 3 kW site import limit
- If heater is also running: one or both assets reduce

**Trace page (GET /trace/events):**
- `CapacityChange` event: `import_limit_kw = 3.0`
- `PlanCycle` event: trigger `CapacityChange` — plan replans with the new site limit

**Controller → Power chart:**
- `trace_net` drops to ≤ 3 kW after event received
- `trace_ev` shows the reduced setpoint in solid lines

**After 5 minutes:**
- The interval ends. Next `CapacityChange` event shows `import_limit_kw = null` (no limit).
- EV charging resumes at normal rate.

**Announced in advance** (GB-48): give the interval a start in the future (e.g. `NOW+02:00`)
and the limit is not in force yet — Dashboard "Import limit" shows none, `GET /capacity`
reports `import_limit_kw: null` — but **Planner → plan** already caps only the slots that
overlap the window (`import_cap_kw` in `GET /plan`), so the plan can prepare (charge the
battery, heat the tank) before it. `GET /capacity/schedule` lists the announced interval.
The limit comes into force at its start (first event poll after it, ≤ 30 s), with a
`CapacityChange` event. A Dynamic Operating Envelope in the spec's own form — one
event-level `intervalPeriod`, intervals without their own — shows up as back-to-back
intervals in `/capacity/schedule`.

### Conceptual difference
`DISPATCH_SETPOINT` targets a specific asset by `resource_name`. The lab's `IMPORT_CAPACITY_LIMIT` targets the whole site. The observable behavior (asset reduction, `CapacityChange` + `PlanCycle` in Trace, setpoint drop in Simulation) is the same. The VEN3 `partial` strategy means compliance is at 70% — the override is partially followed, which you can verify in the Trace constraints.

---

## UC-14: Thermal Feedback Loop (Heat Pump Temperature Drop)

**Scenario:** Outdoor temperature drops from 5°C to -2°C. Heat pump must increase power to maintain indoor temperature. Planner adjusts future allocation upward.

**What the controller should do:** Heater's required continuous power increases as temperature drops. Planner re-allocates more kW to heater in future slots. Power chart shows planned heater power stepping up.

**Suggested VEN:** VEN2 or VEN3 (both have a heater)

### Setup

1. Select **VEN2** (heater 5 kW, target range 19–23°C)
2. Navigate to **Simulation** page
3. Note the current **Ambient temperature** slider value (default ~10°C)
4. Drag **Ambient temperature** down to **-5°C**
5. Wait 5–10 seconds for simulator ticks

### What to observe

**Simulation → Heater card:**
- `Temperature` reading: starts to drop slightly (thermal mass is losing heat faster)
- `Heating: X kW / 5 kW max`: power increases as the thermostat demands more

**Simulation → Power & Energy card:**
- Net import rises (more heater power being drawn)

**Controller → Power chart (solid trace lines):**
- `trace_heater` increases over time as the thermal model demands more power

**Controller → Plan card:**
- Trigger `PERIODIC` (routine replans)
- Firm cost increases (more kWh of heating required)

**Controller → Packets table:**
- If a heater packet exists: `Est. Cost €` increases due to higher energy target

### Temperature recovery
Drag ambient temp back to **10°C** — heater power should decrease as the thermal model requires less energy to maintain target temperature.

### Key insight to verify
The feedback loop is: ambient drops → heat loss rate increases → thermal model computes higher TargetEnergy → Planner allocates more heater kW → power chart shows higher `trace_heater`. This is all automatic with no user action beyond the slider.

---

## UC-15: Deviation Arbiter Correcting a Live PV Deviation

**Scenario:** The plan was built against a PV forecast; live irradiance now differs from that
forecast enough to matter. With the deviation arbiter enabled, the battery should absorb the
surplus/shortfall smoothly and then hold — not oscillate.

**What the controller should do:** `controller::arbiter::reconcile` computes the deviation between
the plan's expected net site power and the live PV/base-load projection, ranks levers by marginal
cost, and applies a battery correction that converges in one step and stays converged while the
underlying disturbance persists.

**Suggested VEN:** VEN1 (has PV 8 kW + Battery 10 kWh)

### Setup

1. Switch to **VEN1**
2. Navigate to **Devices** page, find the **Arbiter** card, switch **Deviation correction** on
3. Navigate to **Simulation** page, adjust **Manual Irradiance** away from what the current plan
   assumed (e.g. drop it 20–30 percentage points)
4. Wait 30–60 seconds for several ticks

### What to observe

**Devices → Arbiter card** (the deviation readout is visible while deviation correction is on):
- `Projected net site power` and `Deviation from plan` update every ~5s
- `Deviation from plan` drops to ~0 once the battery has corrected; `Active lever` stays `battery:battery`
  for as long as the correction is **held** — the battery is still off-plan to cancel the change
- `Deviation if released` shows what would be left with the battery back at plan: about the size
  of your irradiance change while you hold it
- Put **Manual Irradiance** back: `Deviation if released` falls inside 0.1 kW, the battery returns
  to its plan value in one step and `Active lever` shows `none` — the one moment the notification
  bell gets **"Reactive correction cleared"**
- If the correction stays held long after you reverted, something else differs from plan:
  `Deviation if released` shows how much. After a while the held correction triggers a replan
  (`ResidualThreshold` in the plan trigger), and the new plan takes the gap into account
- With the EV plugged in and charging headroom left, the EV (zero cost) takes the correction. The
  charger applies a new command a tick late, so for that one tick the battery covers it:
  `Storage bridging the charger lag` shows the amount per battery, and is back to 0 kW the next tick. What
  you should **not** see is `Active lever` and the EV's power flipping every few seconds while
  `Measured net site power` stays put — that was the hunt this bridge used to cause (R-104)

**Controller → Battery timeline chart:**
- A single step to the corrected power level, then a flat line — not a repeating zig-zag

**Raw check:** `GET /arbiter-diagnostics` — `dev_kw` should shrink toward the dead band (0.1 kW)
and stay there while `active_lever` stays `"battery"`; after you revert, `dev_without_correction_kw`
falls inside the dead band and `active_lever` goes back to `null`, not keep toggling.

### What you should NOT see
Rapid small-magnitude alternation in the battery's power (e.g. flipping sign every tick/every few
ticks). That was a real bug (deviation signal read the plan's static allocation instead of the
arbiter's own last-applied setpoint for the battery/EV terms) — fixed; if you see it recur, it's a
regression, not expected behavior.

---

## UC-16: A Hard Import Limit Met at Execution

**Scenario:** The VTN sends an `IMPORT_CAPACITY_LIMIT` (or a grid alert, which means 0 kW import).
Whatever the plan says — a timed-out plan may still schedule a heater stage inside the cap, and
real base load may exceed its forecast — site import must stay under the limit from the next
tick, with as little comfort given up as possible, while the planner catches up.

**What the controller should do:** the arbiter's limit-enforcement pass (on by default) projects
this tick's import and sheds whatever exceeds the limit minus a 0.1 kW margin with the cheapest
lever: pause a heater stage (exact stages only, never while the thermostat forces heat), reduce EV
charging (also charging the plan scheduled), discharge the battery (also under `MaxRevenue`). Only
an alert may curtail the heater's thermostat-forced emergency heat; under a capacity limit that
heat is the heater's safety and stays, reported as unresolved if nothing else can cover it.

**Suggested VEN:** VEN1 (battery 10 kWh)

### Setup

1. Switch to **VEN1**; on **Devices → Arbiter** check that **Limit enforcement** is on
2. Send an `IMPORT_CAPACITY_LIMIT` of e.g. 2 kW for 10 minutes from the VTN UI (or
   `POST /sim/inject {"grid_import_limit_kw": 2.0}` when no VTN limit is active)
3. On **Simulation**, raise the base load by ~3 kW (`base_load_kw` inject)

### What to observe

**Devices → Arbiter card → Limit enforcement:** `Import ceiling` 1.90 kW, `Excess before
shedding` > 0, `Lever` e.g. `battery` or `heater_pause`, `Unresolved` 0.00 kW. `Measured net site
power` stays at or just under the limit.

**Planner → Decision Trace:** an `ArbiterDecision` row (`limit: battery · target 1.90 kW · excess
…`) when the pass engages, another when it hands over to a different lever, when an excess stays
unresolved, and when it releases — one row per decision, not per tick.

**Raw check:** `GET /arbiter-diagnostics` → `limit`; `GET /trace/events` → `ArbiterDecision`.

### Reference: the planner alone

Switch **Limit enforcement** off and repeat: the same base-load step now exceeds the limit until
the planner's next plan accounts for it — the measure of what the planner achieves by itself
(fleet runs compare both, see `docs/guidelines/FLEET_EXPERIMENT_DESIGN.md`).

---

## UC-17: EV That Leaves on a Schedule (usage forecast)

**Scenario:** The EV isn't plugged in around the clock — it leaves every morning and comes back
in the evening. The household knows that pattern, so the planner should too: charge before the
car goes, don't plan charging into hours the car isn't there, and show the SoC dip the trip will
cause.

**What the controller should do:** every slot the EV is predicted away is bounded to zero
charging power for the whole plan horizon — including the *return* later in the same horizon —
and, with `engage_charge_planning` on, the plan charges toward the EV's target SoC ahead of the
predicted departure without any user request. No charge session is created: the deadline reaches
the planner directly from the asset.

### Setup

This is profile configuration, not a runtime toggle. On the EV asset of the profile you want to
observe, declare `usage_forecast:` (the alternative to `usage_sim:` — declaring both is rejected
at startup), e.g.:

```yaml
  - type: ev
    id: ev
    usage_forecast:
      engage_charge_planning: true
      weekday:
        leave_time: "08:00:00"
        leave_jitter_min: 15.0
        return_time: "17:30:00"
        return_jitter_min: 20.0
        leave_probability: 0.9
        soc_drop_pct_mean: 35.0
        soc_drop_pct_stddev: 8.0
      weekend: { ... }
      min_soc_after_drop_pct: 5.0
```

Restart the VEN so the profile is re-read (profiles are bind-mounted read-only; no rebuild
needed). `VEN/profiles/usage_forecast_test.yaml` is a ready-made example.

### What to observe

**Devices → EV card:**
- A chip reading **Usage forecast to planner** (the `usage_sim` class reads *Usage simulated*
  instead — that is how you tell which class a profile declared)
- With planning engaged: **Charge planning engaged (forecast)**
- A line: `Next departure (forecast): <leave> → back <return> (−NN% SoC)`

**Controller → EV chart:** the shape to look for is **rise, fall, rise, fall** — not one rise
and a long coast.

- `plan_ev` is non-zero before each predicted departure and flat zero across every away window,
  not merely up to the first departure
- the projected EV SoC steps **down** at each return by that trip's drop, floored at
  `min_soc_after_drop_pct`
- between two trips the plan charges again, in the cheapest hours of that gap. A 48 h horizon
  over a daily commute therefore shows two departures, two drops, and charging before both

If you see the SoC rise once and then coast downward through every later trip, that is the
regression this use case exists to catch: it means later departures are not binding a target.

**Controller → Plan card warnings:**
- If the remaining time before a departure cannot deliver the target, an `EV_CORE_ENERGY_UNMET`
  warning appears, naming that departure, and the plan still solves — charging as far as the
  window allows. It is never rejected and never fails the solve.
- If a firm request asks for more than the car's charge limit (e.g. 95 % against a limit of
  80 %), a `TARGET_ABOVE_LIMIT` warning says so and the plan charges to the limit. That alone is
  no `EV_CORE_ENERGY_UNMET`: the shortfall warning only reports what the window could not
  deliver below the limit.

**Raw check:** `GET /assets/{asset_id}/ev-usage-sim` → `{mode: "forecast", engage_charge_planning, next_trip}`.
`GET /ev-session` returns an **empty queue**: under this class the planner is told directly and
no session is invented to carry a predicted deadline.

### What you should NOT see

A `SIMULATED_USAGE`-origin EV session — that is the `usage_sim` class's mechanism.

Charging during any away window, including while the car is out *right now*: a replan that lands
mid-trip still knows the vehicle is gone and still subtracts what that trip costs.

EV charging scattered into single 5-minute slots at the charger's minimum power, each with a
matching battery discharge blip. Feeding stored PV from the battery into the EV is intended (the
import malus treats it as self-consumption), but slots that cost the same are filled earliest
first, so it shows as runs. A single slot is fine when the price or the remaining energy calls for
one; a row of them across one cheap night is the regression
`phase2_spikes.rs::ven1_live_instance_charges_the_ev_in_runs_not_single_slots` guards.

A real user request, if you create one, outranks the prediction for the *goal*. It does not
outrank it for availability or for what a trip costs: the car's absence is fact, so those slots
stay at zero either way.

With `engage_charge_planning: false` you should see the away windows and the SoC drops exactly as
above, and **no charging driven by them** — the facts are stated either way; only the goal is
conditional.

**Covered by:** `tests/features/ev_usage_forecast.feature`

---

## UC-18: Several Charging Sessions at Once (ev-session-queue)

**What it shows:** a household EV has a *sequence* of departures — Monday's commute,
Wednesday's, a weekend trip — and the planner can hold and plan for all of them at once
rather than only the next.

**Why it used to be impossible:** the VEN stored exactly one EV session, so a second
request silently displaced the first. The usual way to meet that failure was to set a
standing weekly plan, forget it, and later add a spontaneous trip — at which point the
standing plan was gone with nothing on screen saying so.

### Setup

Nothing to configure. Devices → EV card → **Plan Charging**, then **Plan another** for
each further session.

Fields that matter for a second session:

- **Available from** — when the car is back and can charge for *this* session. Leave it
  empty for "now". Two sessions both starting "now" necessarily overlap, so this is what
  makes a second one possible at all.
- **The trip after this one (optional)** — a **Distance** and a **Back by**, together. Both
  or neither: Confirm is disabled while only one is filled, because half an estimate cannot
  be planned for — a distance with no return time is energy with no instant to apply it to.

Leaving both empty is the ordinary case and costs you nothing. The plan then projects **no**
drop for that trip and holds the charge flat until the car really returns and its state of
charge is measured. Nothing is assumed on your behalf; there is no "usual distance" standing
in for what you did not say.

### What to observe

**Devices → EV card:** one block per queued session, each with its own target, its window
(`available → departure`), its departure, and its own **Unplan**. Where you gave an estimate
the block reads `Trip after: 120 km, back by <time>`. Where you gave none, it shows nothing —
because nothing was assumed.

**Controller → EV chart:** charging appears inside each session's window and nowhere else;
the gaps between them are when the car is away. Where you *stated* a trip, the SoC steps down
at the return you gave and the plan buys that charge back before the next departure — a second
session two days out is planned for, not ignored. Where you stated none, the curve holds flat
across the departure: the plan is not pretending to know what the trip cost.

### When a new plan clashes with one you already have

The case this is built for: a standing weekly plan you have stopped thinking about, then a
spontaneous trip whose charging window overlaps it. Both deadlines cannot be met — the car
is physically away for part of one window — so the VEN does not guess which plan you meant.

The dialog stays open and tells you **which** plan is in the way, by its window and target
rather than as a count, and offers two things:

- **Remove it and continue** — the clashing plan is cancelled and the new one queued, as one
  step. With several clashes it is all of them or none; a half-resolved overlap is still an
  overlap.
- **Keep it, let me change this** — nothing is submitted and nothing is removed. Your draft
  stays as you typed it, so you can move the window instead of starting again.

If your charging plans change while the prompt is open — the simulated schedule queues a
trip, another tab submits, the old plan expires — the confirmation is refused rather than
applied to whatever happens to clash by then, and the prompt re-renders saying the plans
changed while you were deciding. What gets removed is only ever what you were shown.

### What you should NOT see

A second plan silently replacing the first, and equally: a plan vanishing because something
else decided it was in the way. Nothing is removed without a confirmation that names it. A
request whose session you displaced shows as `Cancelled`, not as a request with no session.

### Raw check

`GET /ev-session` returns the whole queue in window order, including sessions the
simulated usage schedule created (those have no linked user request, so they do not
appear under `GET /user-requests`).

A clashing `POST /user-requests` answers `409` with `kind` naming which refusal it is, each
clashing session's window and target, and `replaceable_session_ids` — the exact set a
confirmation must send back as `replace_session_ids`. Sending a different set is refused, so
the confirmation can only ever mean what the prompt showed.

Behaviour is pinned by `tests/features/ven_user_request.feature` ("A user holds two
charging sessions with non-overlapping windows", "An overlapping second session is refused
and changes nothing", "The refusal names the standing plan it conflicts with", "Confirming
the replacement displaces the standing plan and queues the new one", "A replace instruction
naming an unqueued session removes nothing") and, for the dialog itself, by
`VEN/ui/src/__tests__/Devices.test.tsx`.


## UC-19: Running Without Planning (opportunistic objective)

**Scenario:** The site runs like the common HEMS that does not plan: whatever PV is left after
the house is soaked up by the assets in a fixed order, the battery covers what the house would
import, and requests are served at once or from surplus, never shifted to a cheaper hour. The
point is the comparison: the same site, the same day, with and without the planner.

**What the controller should do:** under the `Opportunistic` objective no plan allocation is
followed. Each tick the site balance is shared out in the order each asset declares (EV, heater,
shiftable loads, battery): a surplus is absorbed, an import is covered by storage, and the
battery never discharges into export. An `ASAP` request runs its asset at full power at once; a
`BY_DEADLINE` request takes surplus while it can and starts at full power as late as the
deadline allows (the asset's own time to target plus 15 minutes), so it is served by the
deadline without looking at prices; a surplus-only request (`OPPORTUNISTIC`, `*_FREE`) waits for
a surplus. A plugged-in EV below its target with no request is charged at once (the EV card's
"Automatic surplus charging" switch turns that off). An import limit still bounds everything. The plan the VEN adopts is a forecast of exactly that
dispatch, not an optimisation.

**Suggested VEN:** VEN1 (battery, EV, heater, PV)

### Setup

1. Switch to **VEN1**; on **Planner**, choose **Opportunistic** in the objective picker
2. Note the caption under the picker: "set here" and the time (the profile's objective shows
   "from the profile"; a command from the VTN UI's Fleet page shows "set by the fleet (VTN UI)")
3. Optionally, on **Simulation**, raise **Manual Irradiance** to create a surplus, or raise the
   base load to create an import

### What to observe

**Planner → plan header:** a **Simulated forecast** chip instead of a solve result; the slots
show what dispatch without look-ahead will do (battery charging at noon, discharging in the
evening until its floor), not a schedule.

**Dashboard:** the plan status row reads "Opportunistic forecast, no look-ahead"; the objective
chip says who set it.

**Devices → Arbiter card → Opportunistic dispatch (no plan followed):** `Site balance before the
ranked assets`, `Leading` (the asset taking surplus or covering import), `Unresolved`, and a
`Waiting` line per asset that holds a `BY_DEADLINE` request and starts by the time shown.

**Requests:** an EV request in `ASAP` mode starts charging within seconds even with no PV; one in
`BY_DEADLINE` mode stays at 0 kW (listed under `Waiting`) until its latest start, or starts at
once when the deadline leaves no slack; one in `OPPORTUNISTIC` mode stays at 0 kW until there is
a surplus. An EV with no request charges as soon as it is plugged in. A heater temperature
request in `BY_DEADLINE` mode waits the same way: idle (listed under `Waiting`) until its latest
start, which counts the loss the tank will see on the way up, or heating at once when the
deadline leaves no slack.

**Service level:** on the Devices page the Device Specs table shows, per asset, the energy its owner
is missing (`Unserved`) and the energy its store holds (`Stored`), a dash where the asset declares
none. An EV shows 0 kWh unserved while plugged in; the moment it leaves below its target it shows
the gap and keeps it for the whole trip. The battery always shows a dash for unserved energy.

**Switching back:** choose **Cost** again; within a minute or two the plan header shows a solved
plan and the assets follow its allocations again.

**Raw check:** `GET /plan/objective` (objective, source, set time, accepted objectives);
`GET /plan` → `solve_status: "SIMULATED"`; `GET /arbiter-diagnostics` → `opportunistic`.

Covered end to end by `tests/features/ven_opportunistic_objective.feature`; the fleet-wide
switch is §14 of `SYSTEM-USE-CASES.md`.

---

## Checking the PV model (Weather page)

The PV forecast comes from one model, named by its fit, `pv-2026-12-27` (docs/architecture/weather_forecast.md, "The PV
model"): the weather of each hour, the sun at the forecast's location, and the constants of the array's
`weather:` block in the VEN profile, fitted to the measured output by `experiments/pv_fit`. Open the
**Weather** page.

**The model card**, one per PV array ("PV model · pv" for ven-1):
- The chip names the fit the array runs on (`pv-2026-12-27`), the `fit` of its `weather:` block or the
  defaults' fit. Every hourly PV series of that array in `forecast_sources` names the same fit; a
  forecaster series with another name comes from a forecaster that was not redeployed after a refit.
- The table lists every constant in force. A **default** chip marks a constant the profile leaves out:
  it holds the value fitted at the lab site, an assumption for any other roof. On ven-1 only the two snow constants
  are defaults; every other row is fitted or measured.
- The chart draws the terrain horizon: per 5° of azimuth the lowest and the highest obstacle elevation.
  The sun below the lower line shades the array fully, above the upper not at all. The text under it
  names the near-obstacle sector and the share of direct light it passes in summer and in winter. "Flat
  horizon (default)" means the profile declares none: no shading at all.

**The location guard** (the alert above the model cards) compares the forecast's location with the
position the constants were fitted at, from the host's `VEN/.env` (`PV_FIT_REFERENCE_LAT_DEG`,
`PV_FIT_REFERENCE_LON_DEG`; `VEN/.env.example` explains them):

| Alert | Meaning | What to do |
|---|---|---|
| "No fitted-at position set on this host" | the two values are not set | set them from the fitter's output (`experiments/pv_fit/README.md`, "Refit and go live"); E2E and fresh clones show this |
| "Forecast location N km from the position the PV model was fitted at" (green) | at most 1 km apart | nothing |
| "Forecast location moved N km ..." (warning) | the weather feed now forecasts for another place, or the constants belong to another site | check the weather publisher's location; for a real move, refit. The forecast is still computed and used |

The lab-forecaster reports the same state in its status message (`location_guard`) and logs each change.

**Checking the result:** the next day, compare the "Derived PV forecast" panel with the History page's
measured PV. A model that fits is within about 0.65 kW per hour on average (the fit's validation score);
a whole day off by several kWh under a clear forecast is worth a look at the horizon and the defaults.

## How to set a comfort curve (Devices → Comfort Curve)

A comfort curve is how you tell the controller **what energy is worth to you**. It is a table of
points, each one a *marginal bid*: the most you are willing to pay for the **next** kWh at that
level of fill. It is not a total and not a budget — a budget is a separate field on the request.

**For an EV, `fill` means state of charge** — 0 % is an empty battery, 100 % a full one. Not
progress through the charge you asked for. So a curve is a property of the car, and the same curve
keeps working whatever SoC the car comes home at. Every kWh from where the battery is now to full
is priced by the curve at the SoC that kWh takes it through.

**Bids may not rise as fill increases.** Saying you will pay more for the 90th percent than for the
10th has no reading here, and the editor's Save is refused with a message naming the point. Equal
(flat) or falling is accepted.

### What the curve can cost, and entering it as a total

Under the chart the card shows **Most this curve can spend** (for the kWh from the EV's current
charge to its limit, money bid only) and **Planned (current plan)**, what the active plan spends on
the EV. Edit a bid and the maximum follows before you save. The plan can spend more than the maximum
when a firm deadline forces charging the curve does not value; the card says so.

For an EV, **Total spend** lets you give the curve the way people think of it: "I will pay €1.50 in
total to reach 50 %, €2.00 to reach 70 %". Totals are counted from the **current charge** (shown on
the card), each step may cost no more per kWh than the one before, and the VEN stores it as the
marginal bids it plans on. The curve stays in absolute state of charge, so the same totals mean
something different once the car is at a different charge: the card always shows the stored curve
back as totals from the charge it has now. A total is not a budget; the request's budget is a
separate field.

### Reading the plan against the curve

Charging happens in a slot when the curve's bid at that SoC is **at least the cost of the energy
there**. Cost means the import tariff in that slot plus the controllable-import malus
(0.22 €/kWh by default — an internal nudge toward self-consumption, not money you pay), and it is
zero for PV surplus. So:

| Your curve | What you get |
|---|---|
| Flat, far above any tariff (e.g. 2.00) | Charges to full as fast as the charger and the window allow |
| Flat, just above off-peak cost (e.g. 0.30) | Charges in cheap slots and PV surplus, skips peak |
| Falls steeply (e.g. 0.50 at 20 % → 0.05 at 80 %) | Fills the first part of the battery eagerly, then stops where the bid drops below cost |
| Flat, below every cost (e.g. 0.02) | Charges only from PV surplus; may charge nothing |

The third row is the important one: the plan **charges partly**. It buys the kWh your bid covers and
stops. It does not refuse the whole charge because the last kWh was not worth it, and it raises no
warning — you asked for a preference, and the preference was honoured.

Your curve applies to charges **you** ask for *and* to charges the VEN plans by itself from a
predicted departure (an EV profile with `engage_charge_planning`). Both are priced by the same
curve — the override you saved if there is one, the built-in default otherwise.

### When is a target actually promised?

| Request | `soc_target` means |
|---|---|
| **Firm** deadline (`soft_deadline: false`) | A **guarantee**. The plan delivers it by the deadline whatever the curve says, and if the window physically cannot (the car is away for part of it, the charger is too slow), it charges as far as it can and raises `EV guaranteed charge not delivered` with the delivered and required kWh. |
| **Soft** deadline (`soft_deadline: true`) | A **preference**. It is where your bid typically drops. Charging short of it is a normal outcome and raises nothing. |

If you need a certain SoC to actually get somewhere, use a firm deadline. That is what makes it a
constraint the planner cannot decline.

**Covered by:** `tests/features/ven_comfort_curve.feature`,
`VEN/src/controller/milp_planner/tests/gb41_soft_deadline_core.rs`.

---

## CLI Reference: POST /user-requests

The **User Requests** page (http://Node1:8214/user-requests) is the primary way to submit and cancel user requests. The curl commands below are provided as alternatives for scripting, automation, or quick access without opening a browser.

### EV charge to target SoC

```bash
# VEN1: charge EV to 80% by tomorrow 07:00, budget €3
curl -s -X POST http://Node1:8211/user-requests \
  -H "Content-Type: application/json" \
  -d '{
    "asset_id": "ev",
    "target_soc": 0.80,
    "desired_power_kw": 7.0,
    "deadlines": [{"latest_end": "2026-03-13T07:00:00+01:00", "max_total_cost_eur": 3.00}],
    "completion_policy": "CONTINUE"
  }' | python3 -m json.tool
```

### Multi-tier deadline (UC-09)

```bash
curl -s -X POST http://Node1:8211/user-requests \
  -H "Content-Type: application/json" \
  -d '{
    "asset_id": "ev",
    "target_soc": 0.80,
    "desired_power_kw": 7.0,
    "deadlines": [
      {"latest_end": "2026-03-12T22:00:00+01:00", "max_total_cost_eur": 5.00, "max_marginal_rate_eur_kwh": 0.50},
      {"latest_end": "2026-03-14T18:00:00+01:00", "max_total_cost_eur": 1.00, "max_marginal_rate_eur_kwh": 0.10}
    ],
    "completion_policy": "CONTINUE"
  }' | python3 -m json.tool
```

### Cancel a request

```bash
curl -s -X DELETE http://Node1:8211/user-requests/<REQUEST_ID>
```

Every status change of a request is a `RequestTransition` row in **Planner → Decision Trace** and
`GET /trace/events`, in the spelling `/user-requests` uses: `NEW → ACTIVE` when it is created
(`from_status: null`), then `ACTIVE → CANCELLED` or `ACTIVE → COMPLETED` (a finished shiftable load).
Scenario: `ven_user_request.feature` "Creating and cancelling a request is traced with the request's
own statuses".

### List all requests

```bash
curl -s http://Node1:8211/user-requests | python3 -m json.tool
```

### View active plan (full JSON including warnings)

```bash
curl -s http://Node1:8211/plan | python3 -m json.tool
```

### How to read the Site Headroom panel

The panel answers two *different* questions at once, which is what makes it hard on first
reading. Neither is "what will the site do" — that is the Accumulated Power panel above it.

| What you see | What it is |
|---|---|
| **green band** (`Achievable range`) | per future plan slot: the absolute most the site could import / export **at that instant**, if every controllable asset went all-in right then. A per-instant snapshot, one per slot. |
| **black line** (`Grid power`) | measured net grid power (left of "now") and the plan's own intended net (right of it). |
| **dashed red / green lines** (`Import / Export capability`) | one continuous counterfactual: "if the site committed to maximum import (or export) **from the anchor** and never let up, what is it drawing or feeding at each later instant." |
| **purple vertical line** | where those dashed curves are anchored — "now" unless you clicked a future time. |

Four things that surprise people, in the order they usually surprise them:

**1. The dashed curves are not a forecast.** They assume every asset goes all-in from the
anchor, which is nothing like what the plan intends to do. A heater that the plan runs for
four hours in the afternoon appears in the import curve as a *front-loaded* collapse instead:
in the counterfactual it runs at once, saturates its tank within the hour, and stops.

**2. They are stepped, not smooth.** Each breakpoint is a moment something changes — an asset
saturates, an EV departs or returns, a thermostat cuts out. A step means "from here on, this
much", until the next one.

**3. Each curve touches the band at its own anchor.** At `t = anchor` the two are the same
computation, so they meet by construction; past it they answer different questions and
separate.

**4. The export curve can point UP, and that is not a bug.** It is signed *net grid power
while exporting as hard as possible* — so it goes positive whenever the draw the site cannot
switch off exceeds what it can generate. Hovering a positive point says so: "net import —
nothing left to export".

ven-3 is the clearest example. It has no battery, so at night there is simply nothing to
export with: the export line sits at its base load, **+0.68 kW**, and every ~100 minutes jumps
to **+6.68 kW** for about 8 minutes. That spike is the hot-water thermostat hitting its 45 °C
floor and forcing 6 kW of reheat. The heater is never *commanded* to run while the site tries
to export (its export setpoint is 0) — the thermostat overrides the command, because a comfort
floor is not negotiable. By day the same line goes properly negative, to about −3.2 kW of PV
export.

So: a positive export value tells you something useful — not "we are exporting", but "we
cannot export, and here is what we will still be pulling in".

### View live site headroom

Each controllable asset's own **absolute** achievable import/export power right now (not a delta
from its current dispatch) — "if every controllable asset went all-in on import/export this
instant, what could the site achieve." Also visible in the VEN UI under Controller/History → Site
Headroom, as the current point of the live band alongside the grid-power line; the band left of
"now" is the last hour of these live values. PV never lowers the import side (it can always be
curtailed to 0), and its export share at "now" uses the live PV measurement when one is fed in.
See `tests/features/isolated/capacity_envelope_absolute_quantities.feature`.

```bash
curl -s http://Node1:8211/flexibility | python3 -m json.tool
```

### View the all-in capability (capacity) forecast

What the site would be drawing or feeding at each instant if it went all-in on import or export
from now, and how much energy is behind that — distinct from the instantaneous headroom above. Also visible in the VEN UI
under Diagnostics → Capacity Forecast, and as the dashed "Import/Export capability" lines on
Controller → Site Headroom.

The same question for an all-in run starting **later**: on Controller → Site Headroom, click a
future time in the chart — nothing to switch on first. The dashed curves then start at the plan
slot you clicked (5/10/15-min steps, following the plan's zones), from each asset's
plan-forecasted state there — "if the plan runs as intended until then, and the site then goes
all-in". A vertical purple line marks the anchor, and the caption names the slot. Click again to
move it; click at or before now to put the curves back at now. With no active plan the curves
stay at now and the caption says so. Each curve touches the headroom band at its own start. See
`tests/features/isolated/capacity_envelope_absolute_quantities.feature`.

```bash
curl -s http://Node1:8211/flexibility/capacity | python3 -m json.tool
# anchored at the plan slot containing 18:07 UTC (response "start" = the slot actually used)
curl -s "http://Node1:8211/flexibility/capacity?start=2026-09-12T18:07:00Z" | python3 -m json.tool
```

### View the forward site headroom forecast

Per remaining plan slot, each asset's own **absolute** achievable import/export power (not a
delta from what the plan currently has it doing) — "if every controllable asset went all-in on
import/export at this future slot, what could the site achieve." Also visible in the VEN UI under
Controller/History → Site Headroom, as a band between the absolute limits alongside the live
grid-power line. See `tests/features/isolated/capacity_envelope_absolute_quantities.feature` for
the scenario proving this end-to-end.

```bash
curl -s http://Node1:8211/flexibility/forecast | python3 -m json.tool
```

---

## Quick Reference: What Each UI Section Shows

| Section | UC-relevance |
|---|---|
| **User Requests page → New User Request form** | UC-01 (EV overnight), UC-02 (batch proxy), UC-09 (tier fallback) — submit user requests |
| **User Requests page → status chips** | All user request UCs — see ACTIVE / COMPLETED / CANCELLED / FAILED at a glance |
| **User Requests page → delete button** | UC-09 (cancel stalled user request and re-submit with corrected budgets) |
| **Status bar → Capacity card** | UC-07 (capacity limit from VTN), UC-06 (emergency) |
| **Status bar → Plan card** | UC-04/05 (trigger: RATE_CHANGE), UC-09 (warning count), UC-12 (stale rate warning) |
| **Status bar → Packets card** | All UCs with packets — counts by status |
| **Power chart → solid lines** | UC-03 (PV negative), UC-06 (EV drops to 0), UC-08 (EV drops at disconnect), UC-14 (heater increases) |
| **Power chart → dashed lines** | UC-01/05 (EV deferred to cheap window), UC-03 (battery charge allocation) |
| **Power chart → import_cap step** | UC-07, UC-06 (site limit) |
| **Rate chart** | UC-04 (price steps appear), UC-05 (cheap dip visible) |
| **Packets table → fill bar** | UC-01 (fills overnight), UC-08 (freezes on disconnect), UC-09 (stalls at 0%) |
| **Ledger** | UC-03 (export kWh growing), UC-01 (cost accumulating), UC-11 (export = 0.000) |
