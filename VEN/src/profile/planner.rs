//! `PlannerConfig` — the `planner:` block of a VEN profile YAML.
//!
//! The settings themselves are the domain's `PlannerParams`, read straight from the YAML through
//! `#[serde(flatten)]`, with their defaults written once in `PlannerParams::default` (R-156). This
//! file adds only what a profile has and the planner does not: the optional `plan_zones` list,
//! from which the planner's slot grid is computed. Re-exported from `schema` so existing
//! `profile::schema::PlannerConfig` paths keep resolving.

use crate::entities::plan::PlanZone;
use crate::entities::planner_params::PlannerParams;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct PlannerConfig {
    /// Optional variable-step planning grid. When set, `plan_step_s` and `plan_horizon_h`
    /// are ignored and the effective values are derived from the zones list.
    /// Production profiles omit this field; the uniform-step defaults apply.
    /// Test profiles can use a single coarse zone for fast solver runs.
    #[serde(default)]
    pub plan_zones: Option<Vec<PlanZone>>,
    /// Every other key of the block, at the same level of the YAML.
    #[serde(flatten)]
    pub params: PlannerParams,
}

impl PlannerConfig {
    /// Effective slot width: zone[0].step_s when plan_zones is set, else plan_step_s.
    pub fn effective_step_s(&self) -> u64 {
        self.plan_zones
            .as_ref()
            .and_then(|z| z.first())
            .map(|z| z.step_s)
            .unwrap_or(self.params.plan_step_s)
    }

    /// Effective horizon: sum(step_s × slots) / 3600 when plan_zones is set, else plan_horizon_h.
    pub fn effective_horizon_h(&self) -> u64 {
        self.plan_zones
            .as_ref()
            .filter(|z| !z.is_empty())
            .map(|zones| zones.iter().map(|z| z.step_s * z.slots as u64).sum::<u64>() / 3600)
            .unwrap_or(self.params.plan_horizon_h)
    }
}

/// The planner's params for this profile: its settings, on the slot grid its zones (or its
/// uniform step and horizon) describe.
impl From<&PlannerConfig> for PlannerParams {
    fn from(config: &PlannerConfig) -> Self {
        let step_s = config.effective_step_s();
        let horizon_h = config.effective_horizon_h();
        Self {
            plan_step_s: step_s,
            plan_horizon_h: horizon_h,
            plan_zones: config.plan_zones.clone().unwrap_or_else(|| {
                let slots = (horizon_h * 3600 / step_s) as usize;
                vec![PlanZone { step_s, slots }]
            }),
            ..config.params.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key in the block lands in the params; every key it leaves out keeps its one default.
    #[test]
    fn planner_config_reads_a_setting_into_the_params() {
        let parsed: PlannerConfig = serde_yaml::from_str("c_bat_wear_eur_kwh: 0.05").unwrap();
        assert_eq!(
            parsed.params,
            PlannerParams {
                c_bat_wear_eur_kwh: 0.05,
                ..PlannerParams::default()
            }
        );
    }

    /// An integer written for a float setting still reads, through the flattened block.
    #[test]
    fn planner_config_reads_an_integer_into_a_float_setting() {
        let parsed: PlannerConfig = serde_yaml::from_str("pen_imp_eur_kwh: 5000").unwrap();
        assert_eq!(parsed.params.pen_imp_eur_kwh, 5000.0);
    }

    #[test]
    fn planner_params_from_config_default_equals_params_default() {
        assert_eq!(
            PlannerParams::from(&PlannerConfig::default()),
            PlannerParams::default()
        );
    }

    #[test]
    fn planner_config_empty_yaml_equals_default() {
        let parsed: PlannerConfig = serde_yaml::from_str("{}").unwrap();
        assert_eq!(parsed, PlannerConfig::default());
    }

    #[test]
    fn planner_params_from_config_without_zones_derives_one_uniform_zone() {
        let config = PlannerConfig {
            plan_zones: None,
            params: PlannerParams {
                plan_step_s: 900,
                plan_horizon_h: 24,
                ..PlannerParams::default()
            },
        };
        let params = PlannerParams::from(&config);
        assert_eq!(params.plan_step_s, 900);
        assert_eq!(params.plan_horizon_h, 24);
        assert_eq!(
            params.plan_zones,
            vec![PlanZone {
                step_s: 900,
                slots: 96
            }]
        );
    }

    #[test]
    fn planner_params_from_config_with_zones_uses_them_and_derives_step_and_horizon() {
        let zones = vec![
            PlanZone {
                step_s: 300,
                slots: 12,
            },
            PlanZone {
                step_s: 3600,
                slots: 23,
            },
        ];
        let config = PlannerConfig {
            plan_zones: Some(zones.clone()),
            ..PlannerConfig::default()
        };
        let params = PlannerParams::from(&config);
        assert_eq!(params.plan_zones, zones);
        assert_eq!(params.plan_step_s, 300);
        assert_eq!(params.plan_horizon_h, 24);
    }
}
