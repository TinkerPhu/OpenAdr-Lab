use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::controller::milp_planner::{
    AllocationBasis, AssetMilpContext, AssetSolution, Participation,
};
use crate::entities::asset::PlanTrigger;
use crate::entities::plan::{
    AssetAllocation, CostBreakdown, Plan, PlanSummary, PlanTimeSlot, PlanWarning, PlanningHorizon,
    SolveStatus, WarningKind, WarningSeverity,
};

use super::plan_economics::{cost_breakdown, plan_summary};
use crate::entities::planner_params::{PlannerObjective, PlannerParams};

use super::forecast_readback::{forecast_by_asset, generation_used_kw};
use super::session_flexibility::build_session_flexibility;
use super::types::*;

/// Fallback plan returned when the MILP solver fails.
/// When `inputs` is `Some`, emits populated slots with zero allocations
/// so tests asserting on per-slot fields still find data, and each asset's session
/// flexibility estimated without a schedule.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fallback_plan(
    planner: &PlannerParams,
    now: DateTime<Utc>,
    trigger: PlanTrigger,
    asset_contexts: &[Box<dyn AssetMilpContext>],
    inputs: Option<&MilpInputs>,
    reason: String,
    objective: PlannerObjective,
) -> Plan {
    let total_steps = crate::entities::time_grid::slot_count(&planner.plan_zones);
    let total_horizon_s: i64 = planner
        .plan_zones
        .iter()
        .map(|z| z.step_s as i64 * z.slots as i64)
        .sum();
    let horizon_end = now + Duration::seconds(total_horizon_s);

    let horizon = plan_horizon(planner, now, horizon_end, total_steps);
    let warning = PlanWarning {
        severity: WarningSeverity::Critical,
        kind: WarningKind::SolverInfeasible,
        message: reason,
        suggested_action: None,
    };
    let slots: Vec<PlanTimeSlot> = match inputs {
        Some(inp) => {
            let surplus_kw = inp.forecast_surplus_kw();
            (0..inp.n)
                .map(|t| PlanTimeSlot {
                    forecast_by_asset: forecast_by_asset(asset_contexts, None, t)
                        .into_iter()
                        .collect(),
                    ..slot_skeleton(inp, &surplus_kw, now, t)
                })
                .collect()
        }
        None => vec![],
    };
    let session_flexibility = match inputs {
        Some(inp) => build_session_flexibility(
            asset_contexts,
            inp,
            planner,
            now,
            None, // no solution — estimates fall back to energy × avg tariff
        ),
        None => vec![],
    };
    let penalty_rules_active = inputs
        .map(|i| active_penalty_rules(&i.penalty_rules))
        .unwrap_or_default();
    Plan {
        id: Uuid::new_v4(),
        created_at: now,
        trigger,
        horizon,
        planned_asset_ids: planned_asset_ids(asset_contexts),
        slots,
        summary: PlanSummary::default(),
        session_flexibility,
        warnings: vec![warning],
        objective,
        objective_eur: 0.0,
        friction_eur: 0.0,
        cost_breakdown: CostBreakdown::default(),
        solve_status: SolveStatus::Infeasible,
        // No two-phase solve happened, so there is no split to report.
        phase_report: None,
        penalty_rules_active,
        solver_ms: None,
        mip_gap_target: Some(planner.mip_gap_target),
    }
}

/// What slot `t` of any plan says about its inputs, whatever fills its allocations: its span,
/// the tariffs and CO2 intensity, the caps, the baseline and PV forecasts and the PV surplus
/// left after the baseline. It carries no allocation, no grid flow and no marginal cost, and
/// counts the whole PV forecast as used; a plan built from a solution or a forecast overrides
/// those fields, and only those.
fn slot_skeleton(
    inp: &MilpInputs,
    surplus_kw: &[f64],
    now: DateTime<Utc>,
    t: usize,
) -> PlanTimeSlot {
    PlanTimeSlot {
        slot_index: t,
        start: now + Duration::seconds(inp.cum_s[t]),
        end: now + Duration::seconds(inp.cum_s[t + 1]),
        import_tariff_eur_kwh: inp.c_imp_eur_kwh[t],
        export_tariff_eur_kwh: inp.c_exp_eur_kwh[t],
        co2_g_kwh: inp.g_imp_kgco2_kwh[t] * 1000.0,
        grid_effective_cost: inp.c_imp_eur_kwh[t],
        rate_estimated: inp.rate_stale[t],
        import_cap_kw: inp.p_imp_max_cont_kw[t],
        export_cap_kw: inp.p_exp_max_cont_kw[t],
        baseline_kw: inp.load_forecast_kw[t],
        pv_forecast_kw: inp.generation_forecast_kw[t],
        pv_used_kw: inp.generation_forecast_kw[t],
        surplus_available_kw: surplus_kw[t].max(0.0),
        marginal_cost_import_eur_per_kwh: 0.0,
        marginal_cost_export_eur_per_kwh: 0.0,
        allocations: vec![],
        net_import_kw: 0.0,
        net_export_kw: 0.0,
        import_flexibility_kw: 0.0,
        export_flexibility_kw: 0.0,
        planned_kw_by_asset: std::collections::HashMap::new(),
        planned_state_by_asset: std::collections::HashMap::new(),
        forecast_by_asset: std::collections::HashMap::new(),
    }
}

/// Whether the plan dispatches an asset (forecast participants are planned around, not
/// dispatched: no allocation, no planned power, not among the planned assets).
fn dispatched(ctx: &dyn AssetMilpContext) -> bool {
    matches!(ctx.participation(), Participation::Dispatched)
}

/// The roster ids of the assets a plan schedules, in planner input order.
fn planned_asset_ids(asset_contexts: &[Box<dyn AssetMilpContext>]) -> Vec<String> {
    asset_contexts
        .iter()
        .filter(|c| dispatched(c.as_ref()))
        .map(|c| c.asset_id().to_string())
        .collect()
}

/// The dispatched assets' positions in the order they claim a slot's PV surplus: the rank each
/// declares, equal ranks in planner input order. The solution holds one `AssetSolution` per
/// context, in context order.
fn surplus_claim_order(
    sol: &SolveOutput,
    asset_contexts: &[Box<dyn AssetMilpContext>],
) -> Vec<usize> {
    debug_assert!(
        sol.assets
            .iter()
            .zip(asset_contexts)
            .all(|(a, c)| a.asset_id == c.asset_id()),
        "translate_to_plan: the solution's assets are not the contexts it was solved with"
    );
    let mut order: Vec<usize> = (0..asset_contexts.len().min(sol.assets.len()))
        .filter(|&i| dispatched(asset_contexts[i].as_ref()))
        .collect();
    order.sort_by_key(|&i| asset_contexts[i].surplus_claim_rank());
    order
}

/// One asset's allocation in slot `t`, priced by the basis the asset declares, claiming the
/// PV surplus still left in the slot. `None` when the asset does not run in that slot.
fn allocation(
    sol: &AssetSolution,
    basis: AllocationBasis,
    t: usize,
    inputs: &MilpInputs,
    surplus_remaining_kw: &mut f64,
) -> Option<AssetAllocation> {
    let power_kw = sol.net_power_kw[t];
    if power_kw.abs() <= 0.01 {
        return None;
    }
    let (c_imp, c_exp, dt_h) = (
        inputs.c_imp_eur_kwh[t],
        inputs.c_exp_eur_kwh[t],
        inputs.dt_h[t],
    );
    let marginal_value = match basis {
        AllocationBasis::Load => c_imp,
        AllocationBasis::Storage => c_exp,
    };
    let discharging = basis == AllocationBasis::Storage && power_kw < 0.0;
    let (surplus_power_kw, grid_power_kw, cost_eur, co2_g) = if discharging {
        // Discharging: negative power_kw = net injection; revenue = negative cost
        let dis_kw = sol
            .storage
            .as_ref()
            .map_or(-power_kw, |legs| legs.discharge_kw[t]);
        (
            0.0,
            power_kw,
            -(dis_kw * c_exp * dt_h),
            -(dis_kw * inputs.g_imp_kgco2_kwh[t] * 1000.0 * dt_h),
        )
    } else {
        // Consuming: PV surplus first, then grid
        let surplus_power_kw = surplus_remaining_kw.min(power_kw);
        let grid_power_kw = power_kw - surplus_power_kw;
        *surplus_remaining_kw -= surplus_power_kw;
        (
            surplus_power_kw,
            grid_power_kw,
            grid_power_kw * c_imp * dt_h + surplus_power_kw * c_exp * dt_h,
            grid_power_kw * inputs.g_imp_kgco2_kwh[t] * 1000.0 * dt_h,
        )
    };
    Some(AssetAllocation {
        asset_id: sol.asset_id.clone(),
        power_kw,
        surplus_power_kw,
        grid_power_kw,
        marginal_value,
        cost_eur,
        co2_g,
    })
}

/// The horizon a plan covers: `num_steps` slots of the planner's zones from `now` to `end`.
fn plan_horizon(
    planner: &PlannerParams,
    now: DateTime<Utc>,
    end: DateTime<Utc>,
    num_steps: usize,
) -> PlanningHorizon {
    PlanningHorizon {
        start_time: now,
        end_time: end,
        step_size_s: planner.plan_step_s,
        num_steps,
        far_horizon: end,
        zones: planner.plan_zones.clone(),
    }
}

/// The solution's slots: each slot's inputs (`slot_skeleton`), the dispatched assets'
/// allocations in surplus-claim order, the grid flows, the marginal cost and every asset's own
/// planned state and forecast. Also the number of slots in which the solver used capacity slack.
fn plan_slots(
    sol: &SolveOutput,
    inputs: &MilpInputs,
    asset_contexts: &[Box<dyn AssetMilpContext>],
    now: DateTime<Utc>,
    marginal_cost_eur_per_kwh: &[f64],
) -> (Vec<PlanTimeSlot>, usize) {
    let n = inputs.n;
    debug_assert_eq!(
        marginal_cost_eur_per_kwh.len(),
        n,
        "one marginal cost per slot"
    );
    let claim_order = surplus_claim_order(sol, asset_contexts);
    let forecast_surplus_kw = inputs.forecast_surplus_kw();
    let mut violation_count: usize = 0;
    let mut slots = Vec::with_capacity(n);
    for (t, &marginal_cost) in marginal_cost_eur_per_kwh.iter().enumerate().take(n) {
        let skeleton = slot_skeleton(inputs, &forecast_surplus_kw, now, t);
        let mut surplus_remaining_kw = skeleton.surplus_available_kw;
        let forecasts = forecast_by_asset(asset_contexts, Some(sol), t);
        let allocations: Vec<AssetAllocation> = claim_order
            .iter()
            .filter_map(|&i| {
                allocation(
                    &sol.assets[i],
                    asset_contexts[i].allocation_basis(),
                    t,
                    inputs,
                    &mut surplus_remaining_kw,
                )
            })
            .collect();
        if sol.s_imp_viol_kw[t] > 0.01 || sol.s_exp_viol_kw[t] > 0.01 {
            violation_count += 1;
        }
        slots.push(PlanTimeSlot {
            marginal_cost_import_eur_per_kwh: marginal_cost,
            marginal_cost_export_eur_per_kwh: marginal_cost,
            pv_used_kw: generation_used_kw(&forecasts),
            planned_kw_by_asset: allocations
                .iter()
                .map(|a| (a.asset_id.clone(), a.power_kw))
                .collect(),
            allocations,
            net_import_kw: sol.p_imp_kw[t],
            net_export_kw: sol.p_exp_kw[t],
            // Each asset's own planned state for the slot (T008/T013/T017).
            planned_state_by_asset: sol
                .assets
                .iter()
                .filter_map(|a| Some((a.asset_id.clone(), a.planned_state.get(t)?.clone())))
                .collect(),
            forecast_by_asset: forecasts.into_iter().collect(),
            ..skeleton
        });
    }
    (slots, violation_count)
}

/// A warning for each penalty window the solution still exceeds: the penalty was accepted as
/// cheaper than reallocating (WP6.3, BL-09).
fn accepted_penalty_warnings(
    sol: &SolveOutput,
    inputs: &MilpInputs,
    now: DateTime<Utc>,
) -> Vec<PlanWarning> {
    let mut warnings = Vec::new();
    for (rule, windows) in inputs.penalty_rules.iter().zip(sol.s_penalty_kw.iter()) {
        for (w, &slack_kw) in windows.iter().enumerate() {
            if slack_kw <= 0.01 {
                continue;
            }
            let window_s = rule.measurement_window_s as i64;
            let window_start = now + Duration::seconds(w as i64 * window_s);
            let window_end = now + Duration::seconds((w as i64 + 1) * window_s);
            let peak_kw = rule.threshold_kw + slack_kw;
            warnings.push(PlanWarning {
                severity: WarningSeverity::Warning,
                kind: WarningKind::PeakPenaltyExceeded,
                message: format!(
                    "Penalty rule '{}' exceeded in window {}–{}: peak {:.1} kW > threshold {:.1} kW (€{:.2} accepted)",
                    rule.rule_id,
                    window_start.format("%H:%M"),
                    window_end.format("%H:%M"),
                    peak_kw,
                    rule.threshold_kw,
                    rule.penalty_eur_per_kw * slack_kw
                ),
                suggested_action: Some(
                    "Increase available flexible capacity or raise the threshold if this recurs"
                        .to_string(),
                ),
            });
        }
    }
    warnings
}

/// The plan's warnings, in this order: stale import tariff and CO2 rates, what each asset can
/// tell before the solve, capacity slack used, accepted penalties, what each asset reports about
/// its own solution (assets in planner input order).
fn plan_warnings(
    sol: &SolveOutput,
    inputs: &MilpInputs,
    asset_contexts: &[Box<dyn AssetMilpContext>],
    now: DateTime<Utc>,
    violation_count: usize,
) -> Vec<PlanWarning> {
    // WP4.4 (BL-07) import tariff + BL-17 CO2: independent stale-rate warnings
    // (coverage can end at different times), same stable-text contract —
    // WP4.3's notification dedup keys on the message text.
    let mut warnings: Vec<PlanWarning> =
        [&inputs.stale_rate_warning, &inputs.co2_stale_rate_warning]
            .into_iter()
            .flatten()
            .map(|msg| PlanWarning {
                severity: WarningSeverity::Warning,
                kind: WarningKind::StaleRateEstimate,
                message: msg.clone(),
                suggested_action: None,
            })
            .collect();
    for ctx in asset_contexts {
        warnings.extend(ctx.input_warnings(&inputs.c_imp_eur_kwh));
    }
    if violation_count > 0 {
        warnings.push(PlanWarning {
            severity: WarningSeverity::Warning,
            kind: WarningKind::CapacityViolation,
            message: format!(
                "Grid capacity violation in {violation_count} slot(s) — solver used slack"
            ),
            suggested_action: None,
        });
    }
    warnings.extend(accepted_penalty_warnings(sol, inputs, now));
    for asset in &sol.assets {
        warnings.extend(asset.warnings.iter().cloned());
    }
    warnings
}

/// Translate a MILP solution into a `Plan` with per-slot allocations. Every per-asset fact
/// comes from what the asset declared about its own solution; nothing here knows its kind.
#[allow(clippy::too_many_arguments)]
pub(crate) fn translate_to_plan(
    sol: &SolveOutput,
    inputs: &MilpInputs,
    asset_contexts: &[Box<dyn AssetMilpContext>],
    weights: &Phase1Weights,
    planner: &PlannerParams,
    now: DateTime<Utc>,
    trigger: PlanTrigger,
    objective: PlannerObjective,
    phase1_cost_eur: f64,
    friction_eur: f64,
    marginal_cost_eur_per_kwh: &[f64],
    phase_report: Option<crate::entities::plan::PlanPhaseReport>,
) -> Plan {
    let n = inputs.n;
    let horizon_end = now + Duration::seconds(inputs.cum_s[n]);
    let (slots, violation_count) =
        plan_slots(sol, inputs, asset_contexts, now, marginal_cost_eur_per_kwh);
    let warnings = plan_warnings(sol, inputs, asset_contexts, now, violation_count);
    let session_flexibility =
        build_session_flexibility(asset_contexts, inputs, planner, now, Some(&slots));
    Plan {
        id: Uuid::new_v4(),
        created_at: now,
        trigger,
        horizon: plan_horizon(planner, now, horizon_end, n),
        planned_asset_ids: planned_asset_ids(asset_contexts),
        slots,
        summary: plan_summary(inputs, sol),
        session_flexibility,
        warnings,
        objective,
        objective_eur: phase1_cost_eur,
        friction_eur,
        cost_breakdown: cost_breakdown(inputs, sol, weights),
        solve_status: map_solve_status(sol.status),
        phase_report,
        penalty_rules_active: active_penalty_rules(&inputs.penalty_rules),
        solver_ms: None,
        mip_gap_target: Some(planner.mip_gap_target),
    }
}
