//! What an `assets:` entry of a profile reads into (`AssetProfile::to_params`), pinned per kind:
//! an entry that states nothing but its type takes the domain's defaults (`*Params::default`),
//! and every key a profile can state lands in its field (R-159: one declaration per asset kind).
//! Compared through `Debug`, since the params types carry no `PartialEq`.

use super::AssetProfile;
use crate::entities::asset_params::{
    ApplianceSpikeParams, AssetParams, BaseLoadParams, BatteryParams, EvParams, EvUsageDayParams,
    EvUsageMode, EvUsageSimParams, HeaterParams, PvParams,
};

fn params_of(yaml: &str) -> AssetParams {
    serde_yaml::from_str::<AssetProfile>(yaml)
        .expect("the entry parses")
        .to_params()
}

fn same(actual: AssetParams, expected: AssetParams) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
}

#[test]
fn to_params_of_an_entry_stating_only_its_type_is_the_params_default() {
    same(
        params_of("type: battery"),
        AssetParams::Battery(BatteryParams::default()),
    );
    same(params_of("type: ev"), AssetParams::Ev(EvParams::default()));
    same(
        params_of("type: heater"),
        AssetParams::Heater(HeaterParams::default()),
    );
    same(params_of("type: pv"), AssetParams::Pv(PvParams::default()));
    same(
        params_of("type: base_load"),
        AssetParams::BaseLoad(BaseLoadParams::default()),
    );
}

#[test]
fn to_params_reads_every_key_a_battery_entry_states() {
    let yaml = "type: battery\nid: bat2\ncapacity_kwh: 13.5\nmax_charge_kw: 4\nmax_discharge_kw: 3.5\n\
                initial_soc: 0.3\nround_trip_efficiency: 0.9\nmin_soc: 0.05\nc_terminal_eur_kwh: 0.12";
    same(
        params_of(yaml),
        AssetParams::Battery(BatteryParams {
            id: "bat2".into(),
            capacity_kwh: 13.5,
            max_charge_kw: 4.0,
            max_discharge_kw: 3.5,
            initial_soc_frac: 0.3,
            round_trip_efficiency: 0.9,
            min_soc_frac: 0.05,
            c_terminal_eur_kwh: Some(0.12),
        }),
    );
}

#[test]
fn to_params_reads_every_key_an_ev_entry_states() {
    let yaml = "type: ev\nid: ev2\nmax_charge_kw: 11\nmax_discharge_kw: 5\ninitial_soc: 0.2\nbattery_kwh: 77\n\
                consumption_kwh_per_km: 0.2\nsoc_target: 0.9\ndefault_charge_kw: 2\nmin_charge_kw: 4.1\n\
                response_delay_s: 3\nv2g_capable: true";
    same(
        params_of(yaml),
        AssetParams::Ev(EvParams {
            id: "ev2".into(),
            max_charge_kw: 11.0,
            max_discharge_kw: 5.0,
            initial_soc_frac: 0.2,
            battery_kwh: 77.0,
            soc_target_frac: 0.9,
            default_charge_kw: 2.0,
            min_charge_kw: 4.1,
            response_delay_s: 3.0,
            v2g_capable: true,
            consumption_kwh_per_km: 0.2,
            usage_sim: None,
        }),
    );
}

#[test]
fn to_params_reads_every_key_a_heater_entry_states() {
    let yaml = "type: heater\nid: boiler\nmax_kw: 6\ntemp_initial_c: 50\ntemp_min_c: 45\ntemp_max_c: 60\n\
                temp_safety_max_c: 80\ndefault_target_temp_c: 55\nthermostat_delta_c: 2\npower_stages: 1\n\
                thermal_mass_kwh_per_c: 0.5\nk_loss_kw_per_c: 0.004\ndraw_kw: 0.2\n\
                switching_penalty_eur: 0.05\nc_terminal_eur_kwh: 0.1";
    same(
        params_of(yaml),
        AssetParams::Heater(HeaterParams {
            id: "boiler".into(),
            max_kw: 6.0,
            temp_initial_c: 50.0,
            temp_min_c: 45.0,
            temp_max_c: 60.0,
            temp_safety_max_c: 80.0,
            default_target_temp_c: Some(55.0),
            thermostat_delta_c: 2.0,
            power_stages: 1,
            thermal_mass_kwh_per_c: 0.5,
            k_loss_kw_per_c: 0.004,
            draw_kw: 0.2,
            switching_penalty_eur: 0.05,
            c_terminal_eur_kwh: Some(0.1),
        }),
    );
}

/// A tank's volume wins over a stated thermal mass; the safety ceiling defaults to `temp_max_c`.
#[test]
fn to_params_derives_a_heaters_thermal_mass_from_its_volume_and_its_ceiling_from_its_band() {
    let AssetParams::Heater(h) =
        params_of("type: heater\ntemp_max_c: 65\nvolume_l: 200\nthermal_mass_kwh_per_c: 9")
    else {
        panic!("a heater entry reads into heater params");
    };
    assert!((h.thermal_mass_kwh_per_c - 200.0 * 4.186 / 3600.0).abs() < 1e-12);
    assert_eq!(h.temp_safety_max_c, 65.0);
}

#[test]
fn to_params_reads_every_key_a_pv_entry_states() {
    same(
        params_of("type: pv\nid: roof\nrated_kw: 9\ninverter_max_kw: 8\nco2_g_kwh: 30"),
        AssetParams::Pv(PvParams {
            id: "roof".into(),
            rated_kw: 9.0,
            inverter_max_kw: 8.0,
            co2_g_kwh: 30.0,
        }),
    );
    // Without an inverter rating the array's own rating is its inverter's.
    let AssetParams::Pv(pv) = params_of("type: pv\nrated_kw: 7") else {
        panic!("a pv entry reads into pv params");
    };
    assert_eq!(pv.inverter_max_kw, 7.0);
}

#[test]
fn to_params_reads_every_key_a_base_load_entry_states() {
    let yaml = "type: base_load\nid: house\nbaseline_kw: 0.7\nspikes:\n  \
                - {center_hour: 7.5, jitter_h: 0.1, amplitude_kw: 2, duration_h: 0.4, ramp_h: 0.1, probability: 0.8, weekdays: [0, 1]}\n  \
                - {center_hour: 19, amplitude_kw: 1.5}";
    same(
        params_of(yaml),
        AssetParams::BaseLoad(BaseLoadParams {
            id: "house".into(),
            baseline_kw: 0.7,
            spikes: vec![
                ApplianceSpikeParams {
                    center_hour: 7.5,
                    jitter_h: 0.1,
                    amplitude_kw: 2.0,
                    duration_h: 0.4,
                    ramp_h: 0.1,
                    probability: 0.8,
                    weekdays: vec![0, 1],
                },
                ApplianceSpikeParams {
                    center_hour: 19.0,
                    jitter_h: 0.25,
                    amplitude_kw: 1.5,
                    duration_h: 0.5,
                    ramp_h: 0.05,
                    probability: 1.0,
                    weekdays: vec![],
                },
            ],
        }),
    );
}

/// `usage_forecast` reads into the forecast mode; each day's omitted keys take their defaults.
#[test]
fn to_params_reads_an_ev_usage_pattern_with_its_defaults() {
    let yaml = r#"
type: ev
usage_forecast:
  engage_charge_planning: true
  min_soc_after_drop_pct: 10
  weekday:
    leave_time: "07:30:00"
    return_time: "17:45:00"
    soc_drop_pct_mean: 20
  weekend:
    leave_time: "10:00:00"
    leave_jitter_min: 30
    return_time: "16:00:00"
    return_jitter_min: 5
    leave_probability: 0.5
    soc_drop_pct_mean: 12
    soc_drop_pct_stddev: 4
"#;
    let time = |s: &str| chrono::NaiveTime::parse_from_str(s, "%H:%M").unwrap();
    same(
        params_of(yaml),
        AssetParams::Ev(EvParams {
            usage_sim: Some(EvUsageSimParams {
                mode: EvUsageMode::Forecast,
                engage_charge_planning: true,
                weekday: EvUsageDayParams {
                    leave_time: time("07:30"),
                    leave_jitter_min: 15.0,
                    return_time: time("17:45"),
                    return_jitter_min: 15.0,
                    leave_probability: 1.0,
                    soc_drop_pct_mean: 20.0,
                    soc_drop_pct_stddev: 2.0,
                },
                weekend: EvUsageDayParams {
                    leave_time: time("10:00"),
                    leave_jitter_min: 30.0,
                    return_time: time("16:00"),
                    return_jitter_min: 5.0,
                    leave_probability: 0.5,
                    soc_drop_pct_mean: 12.0,
                    soc_drop_pct_stddev: 4.0,
                },
                min_soc_after_drop_pct: 10.0,
            }),
            ..EvParams::default()
        }),
    );
}
