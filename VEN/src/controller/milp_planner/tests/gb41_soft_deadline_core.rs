//! GB-41's regression harness, restated for `ev-comfort-piecewise-core`.
//!
//! GB-41: four of nine fleet VENs charged nothing at all for 24 h with a valid
//! soft-deadline session, solving OPTIMAL every cycle. Reproduced offline here on
//! 2026-09-27, the mechanism was an all-or-nothing core — one binary
//! (`z_ev_core`) deciding the whole requested block — priced against a comfort
//! bid that the 0.22 €/kWh controllable-import malus pushed below cost. When the
//! bid did not cover the *whole* block, zero was optimal.
//!
//! That binary is gone. The comfort curve now prices every kWh from the current
//! SoC to full as continuous bands, so a bid covering part of the energy buys
//! that part. These tests state the new behaviour and fail if the cliff returns.
//!
//! Every assertion carries a full input/output dump (`dump`), so a failure is
//! diagnosable from the test output alone — the thing the original investigation
//! could not do, because that run's per-slot `p_ev_kw` was never retained.

use super::*;
use crate::controller::milp_planner::asset_port::EvEnergySegment;

/// ven-11's EV, as GB-41 recorded it: 7.4 kW, 50 kWh, 30 % SoC, 80 % target — so
/// 25 kWh to the target and 10 kWh beyond it. ven-19 (which charged) had the same
/// EV and differed only in site assets; that pair is the controlled experiment.
const P_EV_MAX_KW: f64 = 7.4;
const BATTERY_KWH: f64 = 50.0;
const SOC_START: f64 = 0.30;
const SOC_TARGET: f64 = 0.80;
const TO_TARGET_KWH: f64 = BATTERY_KWH * (SOC_TARGET - SOC_START);
const BEYOND_TARGET_KWH: f64 = BATTERY_KWH * (1.0 - SOC_TARGET);
/// `PlannerParams::default().v_ev_core_eur_kwh`.
const DEFAULT_CORE_BID: f64 = 1.0;

struct Site {
    name: &'static str,
    pv_kw: f64,
    battery: bool,
}

const SITES: [Site; 4] = [
    Site {
        name: "bare (ven-11: EV + base load only)",
        pv_kw: 0.0,
        battery: false,
    },
    Site {
        name: "with PV",
        pv_kw: 5.0,
        battery: false,
    },
    Site {
        name: "with battery",
        pv_kw: 0.0,
        battery: true,
    },
    Site {
        name: "with PV + battery (ven-19)",
        pv_kw: 5.0,
        battery: true,
    },
];

/// The bands a session's curve produces: `to_target` at `bid`, the rest of the
/// battery at `bid_beyond`.
fn bands(bid: f64, bid_beyond: f64) -> Vec<EvEnergySegment> {
    vec![
        EvEnergySegment {
            kwh: TO_TARGET_KWH,
            eur_per_kwh: bid,
        },
        EvEnergySegment {
            kwh: BEYOND_TARGET_KWH,
            eur_per_kwh: bid_beyond,
        },
    ]
}

/// A 24-slot hourly horizon with a realistic tariff shape and the site's assets.
fn inputs_for(site: &Site) -> SyntheticSite {
    let n = 24;
    let c_imp: Vec<f64> = (0..n)
        .map(|t| if (0..6).contains(&t) { 0.06 } else { 0.25 })
        .collect();
    let p_pv: Vec<f64> = (0..n)
        .map(|t| {
            let x = (t as f64 - 13.0) / 4.0;
            (site.pv_kw * (1.0 - x * x)).max(0.0)
        })
        .collect();

    let mut syn = make_solver_site(n, 0.5);
    syn.grid.c_imp_eur_kwh = c_imp;
    syn.grid.generation_forecast_kw = p_pv;
    if site.battery {
        syn.battery = Some(battery_ctx(10.0, 5.0, 1.0, 5.0, 0.96));
    }
    syn.ev.a_ev = vec![true; n];
    // Soft deadline: nothing guaranteed and no obligation stated. The window is already in
    // `a_ev`, and the bids decide how far to charge inside it.
    syn.ev.mode = MilpRunMode::MayRun;
    syn.ev.battery_kwh = BATTERY_KWH;
    syn.ev.p_max_kw = P_EV_MAX_KW;
    syn.ev.p_min_kw = 1.4;
    syn.ev.segments = bands(DEFAULT_CORE_BID, 0.10);
    syn.ev.soc_init_frac = SOC_START;
    syn
}

fn delivered_kwh(syn: &SyntheticSite, out: &SolveOutput) -> f64 {
    out.ev()
        .power_kw
        .iter()
        .zip(syn.grid.dt_h.iter())
        .map(|(p, d)| p * d)
        .sum()
}

/// Everything needed to diagnose a failure without re-running anything.
fn dump(site: &Site, syn: &SyntheticSite, out: &SolveOutput) -> String {
    let ev_energy = delivered_kwh(syn, out);
    let cheapest = syn
        .grid
        .c_imp_eur_kwh
        .iter()
        .cloned()
        .fold(f64::INFINITY, f64::min);
    let mut s = String::new();
    s.push_str(&format!("\n── GB-41 probe: {} ──\n", site.name));
    s.push_str(&format!("status        {:?}\n", out.status));
    s.push_str(&format!("objective     {:.4} EUR\n", out.objective_eur));
    s.push_str(&format!("delivered     {ev_energy:.2} kWh EV\n"));
    s.push_str(&format!(
        "required      {:.2} kWh (0 = soft, the bids decide)\n",
        syn.firm_kwh()
    ));
    s.push_str("bands         ");
    for b in &syn.ev.segments {
        s.push_str(&format!(
            "[{:.1} kWh @ {:.2} EUR/kWh] ",
            b.kwh, b.eur_per_kwh
        ));
    }
    s.push_str(&format!(
        "\ncheapest rate {cheapest:.3} EUR/kWh (+0.22 ctrl-import malus when priced)\n"
    ));
    s.push_str("slot  rate   pv    p_ev   p_imp\n");
    for t in 0..syn.grid.n {
        s.push_str(&format!(
            "{t:>4}  {:.2}  {:4.1}  {:5.2}  {:5.2}\n",
            syn.grid.c_imp_eur_kwh[t],
            syn.grid.generation_forecast_kw[t],
            out.ev().power_kw[t],
            out.p_imp_kw[t],
        ));
    }
    s
}

fn solve(syn: &SyntheticSite, weights: &Phase1Weights, site: &Site) -> SolveOutput {
    solve_phase1(&syn.inputs(), weights, &syn.contexts(), 60.0)
        .unwrap_or_else(|e| panic!("{} failed to solve: {e:?}", site.name))
}

/// The fleet's real weights: the 0.22 €/kWh controllable-import malus is the term
/// that pushed a comfort bid below cost in GB-41.
fn realistic_weights() -> Phase1Weights {
    Phase1Weights {
        w_energy: 1.0,
        w_ghg: 0.0001,
        w_grid: 0.0,
        w_import: 0.0,
        w_viol: 1.0,
        c_storage_wear_eur_kwh: 0.03,
        c_bat_ev_coexist_eur_kwh: 0.5,
        c_ctrl_imp_malus_eur_kwh: 0.22,
    }
}

// ── The behaviour this change exists for ─────────────────────────────────────

/// A bid that clears the cost buys the energy — on the bare site, which is the
/// case GB-41 never charged on.
#[test]
fn a_worthwhile_bid_charges_on_a_bare_site() {
    let site = &SITES[0];
    let syn = inputs_for(site);
    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        kwh >= TO_TARGET_KWH - 0.5,
        "a 1.00 EUR/kWh bid must buy the 25 kWh to target even at tariff + malus{}",
        dump(site, &syn, &out)
    );
}

/// **The heart of the change.** A bid below the cost of most energy buys the part
/// it does cover instead of nothing. Under the old all-or-nothing core this
/// delivered exactly 0 — which is what GB-41 observed on the fleet.
#[test]
fn a_bid_that_covers_only_part_of_the_energy_buys_that_part() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    // Only two cheap hours, so the charger can draw at most 2 x 7.4 = 14.8 kWh
    // of the 25 kWh at a price this bid covers; the rest would have to come from
    // 0.25-rate slots costing 0.47 with the malus.
    syn.grid.c_imp_eur_kwh = (0..syn.grid.n)
        .map(|t| if t < 2 { 0.06 } else { 0.25 })
        .collect();
    // 0.284 clears a cheap slot (0.06 + 0.22 malus = 0.28) but not a dear one.
    syn.ev.segments = bands(0.284, 0.0);
    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    let report = dump(site, &syn, &out);
    assert!(
        kwh > 0.5,
        "the covered part must be bought, not refused wholesale{report}"
    );
    assert!(
        kwh < TO_TARGET_KWH - 0.5,
        "and only the covered part — the dear slots are not worth this bid{report}"
    );
}

/// The same low bid on a site with surplus buys strictly more, because surplus
/// costs neither tariff nor malus. GB-41 read this as "PV sites charge, bare
/// sites don't"; it is now a difference of degree, not of kind.
#[test]
fn surplus_buys_more_of_the_same_low_bid_than_a_bare_site_does() {
    let bare = &SITES[0];
    let sunny = Site {
        name: "ample PV",
        pv_kw: 14.0,
        battery: false,
    };
    let mut a = inputs_for(bare);
    a.ev.segments = bands(0.10, 0.0);
    let mut b = inputs_for(&sunny);
    b.ev.segments = bands(0.10, 0.0);
    let out_a = solve(&a, &realistic_weights(), bare);
    let out_b = solve(&b, &realistic_weights(), &sunny);
    let (kwh_a, kwh_b) = (delivered_kwh(&a, &out_a), delivered_kwh(&b, &out_b));
    assert!(
        kwh_b > kwh_a + 0.5,
        "surplus must buy more of the same bid: bare {kwh_a:.2} kWh vs sunny {kwh_b:.2} kWh{}{}",
        dump(bare, &a, &out_a),
        dump(&sunny, &b, &out_b)
    );
}

/// A firm deadline is a guarantee: it delivers its floor even when the bid is far
/// below the cost of the energy. The "I need 60 % to reach the destination" case
/// belongs here, not in a rewarded binary that can decline.
#[test]
fn a_firm_deadline_delivers_its_floor_however_low_the_bid() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    syn.ev.mode = MilpRunMode::MustRun;
    let last = syn.grid.n - 1;
    syn.set_ev_firm(TO_TARGET_KWH, last);
    syn.ev.segments = bands(0.0, 0.0); // no comfort value at all
    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        kwh >= TO_TARGET_KWH - 0.5,
        "a firm requirement must be met regardless of the bid{}",
        dump(site, &syn, &out)
    );
}

/// A guarantee the window cannot physically hold: the floor is capped to what
/// the available slots can deliver (otherwise the solve is infeasible, since the
/// EV's energy balance has no slack), the plan charges that much, and the gap is
/// reported — the one remaining meaning of `EV_CORE_ENERGY_UNMET`.
#[test]
fn a_firm_requirement_beyond_the_window_charges_all_it_can_and_reports_the_gap() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    syn.ev.mode = MilpRunMode::MustRun;
    // Only the first two slots are available, so the window holds at most
    // 2 x 0.5 h x P_EV_MAX_KW — far less than the full requirement.
    syn.ev.a_ev = (0..syn.grid.n).map(|t| t < 2).collect();
    syn.set_ev_firm(TO_TARGET_KWH, 1);
    syn.ev.segments = bands(0.0, 0.0); // the guarantee, not a bid, is on trial

    let out = solve(&syn, &realistic_weights(), site);
    let reachable_kwh = 2.0 * syn.grid.dt_h[0] * P_EV_MAX_KW;
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        (kwh - reachable_kwh).abs() < 0.5,
        "must charge everything the window allows ({reachable_kwh:.2} kWh){}",
        dump(site, &syn, &out)
    );

    let warnings = out.warnings();
    let w = warnings
        .iter()
        .find(|w| w.kind == crate::entities::plan::WarningKind::EvCoreEnergyUnmet)
        .unwrap_or_else(|| {
            panic!(
                "an unmet guarantee must be reported, got {warnings:?}{}",
                dump(site, &syn, &out)
            )
        });
    assert!(
        w.message.contains(&format!("{TO_TARGET_KWH:.1} kWh"))
            && w.message.contains(&format!("{kwh:.1} kWh")),
        "the warning must name both required and delivered energy: {}",
        w.message
    );
}

/// R-140: a firm target above the charge limit is planned to the limit, which the window holds
/// easily. That is no shortfall of the window: the plan says the target is above the limit
/// (before the solve) and reports no unmet guarantee.
#[test]
fn a_firm_target_above_the_charge_limit_charges_to_the_limit_and_says_so() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    syn.ev.mode = MilpRunMode::MustRun;
    syn.ev.soc_max_frac = SOC_TARGET; // the charge limit: 80 %
    let last = syn.grid.n - 1;
    syn.set_ev_firm(BATTERY_KWH * (0.95 - SOC_START), last); // asks for 95 %
    syn.ev.segments = bands(0.0, 0.0);

    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        (kwh - TO_TARGET_KWH).abs() < 0.5,
        "charges to the limit ({TO_TARGET_KWH:.1} kWh){}",
        dump(site, &syn, &out)
    );
    let unmet: Vec<_> = out
        .warnings()
        .into_iter()
        .filter(|w| w.kind == crate::entities::plan::WarningKind::EvCoreEnergyUnmet)
        .collect();
    assert!(unmet.is_empty(), "the window held all it could: {unmet:?}");

    let before_solve = syn.ev.input_warnings(&syn.grid.c_imp_eur_kwh);
    let above = before_solve
        .iter()
        .find(|w| w.kind == crate::entities::plan::WarningKind::TargetAboveLimit)
        .unwrap_or_else(|| {
            panic!("the plan must say the target is above the limit: {before_solve:?}")
        });
    assert!(
        above.message.contains("95 %") && above.message.contains("80 %"),
        "names the target and the limit: {}",
        above.message
    );
}

/// The mirror of the test above: a **soft** request that charges less than its
/// target reports nothing, because it promised nothing.
#[test]
fn a_soft_request_that_charges_partially_reports_no_unmet_obligation() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    // Same construction as `a_bid_that_covers_only_part_of_the_energy_buys_that
    // _part`: two cheap hours the bid clears, the rest dear enough that it does not.
    syn.grid.c_imp_eur_kwh = (0..syn.grid.n)
        .map(|t| if t < 2 { 0.06 } else { 0.25 })
        .collect();
    syn.ev.segments = bands(0.284, 0.0);
    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        kwh > 0.5 && kwh < TO_TARGET_KWH - 0.5,
        "this probe needs a genuinely partial charge, got {kwh:.2} kWh{}",
        dump(site, &syn, &out)
    );
    assert!(
        out.warnings().is_empty(),
        "a soft request owes nothing, so a partial charge is not a shortfall{}",
        dump(site, &syn, &out)
    );
}

/// Nothing is bought when no kWh is worth its cost — the one case where charging
/// nothing is still the right answer.
#[test]
fn a_bid_below_every_cost_buys_nothing() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    syn.ev.segments = bands(0.01, 0.0);
    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        kwh < 0.5,
        "0.01 EUR/kWh cannot justify energy costing at least 0.28{}",
        dump(site, &syn, &out)
    );
}

/// Bands are bought most-valuable-first, so the energy toward the target is taken
/// before the energy beyond it.
#[test]
fn the_valuable_band_is_bought_before_the_cheap_one() {
    let site = &SITES[0];
    let mut syn = inputs_for(site);
    syn.ev.segments = bands(1.00, 0.29);
    let out = solve(&syn, &realistic_weights(), site);
    let kwh = delivered_kwh(&syn, &out);
    assert!(
        kwh >= TO_TARGET_KWH - 0.5,
        "the high-value band must be filled first{}",
        dump(site, &syn, &out)
    );
}

/// The sweep GB-41 asked for, restated: every site delivers energy at a
/// worthwhile bid. Prints the table for the record.
#[test]
fn sweep_sites_against_pricing_and_limits() {
    struct Variant {
        name: &'static str,
        weights: fn() -> Phase1Weights,
        import_cap_kw: f64,
    }
    let variants = [
        Variant {
            name: "minimal weights, ample import",
            weights: make_phase1_weights,
            import_cap_kw: 25.0,
        },
        Variant {
            name: "fleet weights (0.22 ctrl-import malus), ample import",
            weights: realistic_weights,
            import_cap_kw: 25.0,
        },
        Variant {
            name: "fleet weights, import capped just above base load",
            weights: realistic_weights,
            import_cap_kw: 6.0,
        },
    ];

    let mut table = String::from("\n── delivered kWh per site x variant ──\n");
    let mut starved: Vec<String> = Vec::new();
    let mut detail = String::new();

    for variant in variants.iter() {
        table.push_str(&format!("\n{}\n", variant.name));
        for site in SITES.iter() {
            let mut syn = inputs_for(site);
            syn.grid.p_imp_max_cont_kw = vec![variant.import_cap_kw; syn.grid.n];
            syn.grid.p_imp_max_phys_kw = vec![variant.import_cap_kw; syn.grid.n];
            let out = solve(&syn, &(variant.weights)(), site);
            let kwh = delivered_kwh(&syn, &out);
            table.push_str(&format!(
                "  {:<34} delivered={kwh:6.2} kWh  obj={:8.3}\n",
                site.name, out.objective_eur
            ));
            if kwh < 0.5 {
                starved.push(format!("{} / {}", variant.name, site.name));
                detail.push_str(&dump(site, &syn, &out));
            }
        }
    }

    assert!(
        starved.is_empty(),
        "a 1.00 EUR/kWh bid bought nothing in {} combination(s): {starved:#?}{table}{detail}",
        starved.len()
    );
    println!("{table}");
}

// ── R-97: what in the band model costs the solve time ───────────────────────
//
// `ev-comfort-piecewise-core` raised ven-11 (EV + base load, no heater) from a
// 114 ms median solve to 6.4 s. The offline probes above run 24 slots, which is
// why nothing here noticed; the fleet plans 288. This benchmark rebuilds the
// ven-11 shape at the production grid and A/Bs the three candidate causes at the
// `MilpInputs` level, so no production code has to change to run the experiment.
//
//   wsl cargo test -p ven-app --release bench_ev_band_solve_cost -- --ignored --nocapture

/// The ven-11 shape on the production 288-slot grid: EV + base load only.
#[cfg(test)]
fn ev_inputs_288(segments: Vec<EvEnergySegment>, required_kwh: f64) -> SyntheticSite {
    let n = 288;
    // The bare site's EV (`inputs_for(&SITES[0])`) on the production grid of 5-minute slots.
    let mut syn = synthetic_site(n, 300, 0.5);
    // Same diurnal shape as the 24-slot probe, at 5-minute resolution.
    syn.grid.c_imp_eur_kwh = (0..n).map(|t| if t < 72 { 0.06 } else { 0.25 }).collect();
    syn.ev.battery_kwh = BATTERY_KWH;
    syn.ev.p_max_kw = P_EV_MAX_KW;
    syn.ev.p_min_kw = 1.4;
    syn.ev.soc_init_frac = SOC_START;
    syn.ev.a_ev = vec![true; n];
    syn.ev.mode = MilpRunMode::MustRun; // the fleet's mode
    syn.set_ev_firm(required_kwh, n - 1);
    syn.ev.segments = segments;
    syn
}

#[cfg(test)]
fn time_ev_solve(label: &str, segments: Vec<EvEnergySegment>, required_kwh: f64) {
    let syn = ev_inputs_288(segments, required_kwh);
    let n_bands = syn.ev.segments.len();
    let started = std::time::Instant::now();
    let out = syn
        .solve_phase1(&realistic_weights())
        .unwrap_or_else(|e| panic!("{label} failed to solve: {e:?}"));
    let secs = started.elapsed().as_secs_f64();
    let kwh = delivered_kwh(&syn, &out);
    println!(
        "  {label:52} {n_bands:2} bands  {secs:8.2} s  {:?}  {kwh:6.2} kWh",
        out.status
    );
}

#[test]
#[ignore = "R-97 benchmark: production-sized 288-slot solves, run with --ignored --nocapture"]
fn bench_ev_band_solve_cost() {
    // Untimed warm-up so solver start-up does not land in the first figure.
    time_ev_solve("(warm-up, discarded)", bands(1.0, 0.10), TO_TARGET_KWH);

    println!("\n── R-97: what the EV band model costs at 288 slots ──\n");

    // 1. The fleet's actual shape today: guaranteed 25 kWh at the default bid,
    //    10 kWh beyond the target at the low bid. This is the regressed case.
    time_ev_solve(
        "1 fleet shape: 25 @ 1.00 + 10 @ 0.10",
        bands(1.0, 0.10),
        TO_TARGET_KWH,
    );

    // 2. The same guarantee with NO energy beyond the target, so the total is
    //    pinned exactly as it was before this change. If this is fast, the free
    //    range above the floor is the cause.
    time_ev_solve(
        "2 pinned total: 25 @ 1.00 only",
        vec![EvEnergySegment {
            kwh: TO_TARGET_KWH,
            eur_per_kwh: 1.0,
        }],
        TO_TARGET_KWH,
    );

    // 3. The same free range as (1) but at ONE price. If this is fast and (1) is
    //    slow, it is the price *step* — two bands the solver must trade off —
    //    rather than the freedom itself.
    time_ev_solve(
        "3 one price over the whole free range: 35 @ 1.00",
        vec![EvEnergySegment {
            kwh: TO_TARGET_KWH + BEYOND_TARGET_KWH,
            eur_per_kwh: 1.0,
        }],
        TO_TARGET_KWH,
    );

    // 4. As (1) but with the beyond-target band worth nothing, so it can never
    //    pay for itself. Isolates whether a *worthwhile* extra band is what the
    //    solver spends its time on.
    time_ev_solve(
        "4 worthless extra: 25 @ 1.00 + 10 @ 0.00",
        bands(1.0, 0.0),
        TO_TARGET_KWH,
    );

    // 6. THE FLEET'S ACTUAL SHAPE. `engage_charge_planning` writes no session, so
    //    `apply_usage_forecast` never fills `segments` — the EV arrives with an
    //    empty band list and a firm requirement, and `declare_vars` covers it
    //    with one synthetic ZERO-reward band. Nothing in the objective then
    //    prefers any particular amount or timing beyond the floor.
    time_ev_solve(
        "6 fleet reality: NO bands, floor 25 (zero reward)",
        vec![],
        TO_TARGET_KWH,
    );

    // 7. The same with the guarantee priced. If 6 is slow and 7 is fast, the cost
    //    is the objective's indifference, not the model's size.
    time_ev_solve(
        "7 same, but the guarantee is priced at 1.00",
        vec![EvEnergySegment {
            kwh: TO_TARGET_KWH,
            eur_per_kwh: 1.0,
        }],
        TO_TARGET_KWH,
    );

    // 5. The old model's reward magnitude question: the same shape as (1) with a
    //    bid near the actual cost of energy rather than 4x above it.
    time_ev_solve(
        "5 realistic bid: 25 @ 0.30 + 10 @ 0.10",
        bands(0.30, 0.10),
        TO_TARGET_KWH,
    );

    println!();
}
