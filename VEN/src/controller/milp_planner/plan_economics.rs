//! What a solution costs, read off its grid flows and storage legs: the energy bill, the CO2, the
//! energy moved, and the weighted terms the objective priced. One formula per term: the plan's
//! summary, its cost breakdown and the forecast plan's `objective_eur` all read these. Reads the
//! solution and the planner inputs; decides nothing about dispatch.

use crate::entities::plan::{CostBreakdown, PlanSummary};

use super::types::{MilpInputs, Phase1Weights, SolveOutput};

/// What slot `t`'s grid flows cost [EUR]: import at the import tariff minus export at the export
/// tariff, over the slot's duration.
pub(super) fn slot_energy_cost_eur(inputs: &MilpInputs, sol: &SolveOutput, t: usize) -> f64 {
    (inputs.c_imp_eur_kwh[t] * sol.p_imp_kw[t] - inputs.c_exp_eur_kwh[t] * sol.p_exp_kw[t])
        * inputs.dt_h[t]
}

/// The CO2 slot `t`'s import carries [g].
fn slot_import_co2_g(inputs: &MilpInputs, sol: &SolveOutput, t: usize) -> f64 {
    inputs.g_imp_kgco2_kwh[t] * 1000.0 * sol.p_imp_kw[t] * inputs.dt_h[t]
}

/// What the site pays for energy over the horizon [EUR].
pub(super) fn energy_cost_eur(inputs: &MilpInputs, sol: &SolveOutput) -> f64 {
    (0..inputs.n)
        .map(|t| slot_energy_cost_eur(inputs, sol, t))
        .sum()
}

/// The plan's raw energy economics, no weights.
pub(super) fn plan_summary(inputs: &MilpInputs, sol: &SolveOutput) -> PlanSummary {
    let energy_kwh = |flow_kw: &[f64]| -> f64 {
        flow_kw
            .iter()
            .zip(inputs.dt_h.iter())
            .map(|(p, &d)| p * d)
            .sum()
    };
    PlanSummary {
        total_cost_eur: energy_cost_eur(inputs, sol),
        total_co2_g: (0..inputs.n)
            .map(|t| slot_import_co2_g(inputs, sol, t))
            .sum(),
        total_import_kwh: energy_kwh(&sol.p_imp_kw),
        total_export_kwh: energy_kwh(&sol.p_exp_kw),
    }
}

/// Every storage asset's throughput per slot, charge plus discharge [kW], summed over the assets:
/// what the cost breakdown prices as wear. Zeros when there is no storage asset.
fn storage_throughput_kw(sol: &SolveOutput, n: usize) -> Vec<f64> {
    let mut throughput_kw = vec![0.0; n];
    for legs in sol.assets.iter().filter_map(|a| a.storage.as_ref()) {
        for (t, kw) in throughput_kw.iter_mut().enumerate() {
            *kw += legs.charge_kw[t] + legs.discharge_kw[t];
        }
    }
    throughput_kw
}

/// The objective's terms, recomputed from the solution and the weights it was solved with.
pub(super) fn cost_breakdown(
    inputs: &MilpInputs,
    sol: &SolveOutput,
    weights: &Phase1Weights,
) -> CostBreakdown {
    let n = inputs.n;
    let storage_throughput_kw = storage_throughput_kw(sol, n);
    let over_slots = |term: &dyn Fn(usize) -> f64| -> f64 { (0..n).map(term).sum() };
    CostBreakdown {
        c_energy_eur: over_slots(&|t| weights.w_energy * slot_energy_cost_eur(inputs, sol, t)),
        c_ghg_eur: over_slots(&|t| {
            weights.w_ghg * inputs.g_imp_kgco2_kwh[t] * sol.p_imp_kw[t] * inputs.dt_h[t]
        }),
        c_grid_eur: over_slots(&|t| {
            weights.w_grid * (sol.p_imp_kw[t] + sol.p_exp_kw[t]) * inputs.dt_h[t]
        }),
        c_wear_eur: over_slots(&|t| {
            weights.c_storage_wear_eur_kwh * storage_throughput_kw[t] * inputs.dt_h[t]
        }),
        c_violations_eur: over_slots(&|t| {
            weights.w_viol
                * (inputs.pen_imp_eur_kwh * sol.s_imp_viol_kw[t]
                    + inputs.pen_exp_eur_kwh * sol.s_exp_viol_kw[t])
                * inputs.dt_h[t]
        }),
        v_services_eur: 0.0,
        c_peak_penalty_eur: inputs
            .penalty_rules
            .iter()
            .zip(sol.s_penalty_kw.iter())
            .map(|(rule, windows)| rule.penalty_eur_per_kw * windows.iter().sum::<f64>())
            .sum(),
    }
}
