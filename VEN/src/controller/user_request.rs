/// User Request Manager: creates UserRequests from domain params.
///
/// Validates the request, resolves target energy from asset state, and
/// produces a UserRequest that links to an EvSession or HeaterTarget.
///
/// Its params are POST /user-requests' body itself (R-154): the route deserializes the JSON
/// straight into `CreateUserRequestParams`, so the request's fields are declared once.
use crate::entities::asset::ComfortRate;
use crate::entities::asset_params::AssetRequestSlice;
use crate::entities::design_vocabulary::UserRequestMode;
use crate::entities::device_session::EvSessionReplaceRejection;
use crate::entities::user_request::{RequestDeadline, UserRequest, UserRequestStatus};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// POST /user-requests' body, read straight from the JSON the UI sends (R-154: there is no
/// separate HTTP DTO). The UI's TypeScript type keeps its name, `CreateUserRequestBody`.
#[derive(Debug, serde::Deserialize, ts_rs::TS)]
#[ts(rename = "CreateUserRequestBody", optional_fields = nullable)]
pub struct CreateUserRequestParams {
    pub asset_id: String,
    #[serde(rename = "target_soc")]
    pub target_soc_frac: Option<f64>,
    pub target_energy_kwh: Option<f64>,
    pub desired_power_kw: Option<f64>,
    pub deadlines: Vec<RequestDeadlineParams>,
    pub completion_policy: Option<String>,
    pub comfort_rates: Option<Vec<ComfortRateParams>>,
    // ── Leeway fields (§8.2) ────────────────────────────────────────────────
    pub budget_eur: Option<f64>,     // top-level cost ceiling shorthand
    pub interruptible: Option<bool>, // planner may pause/resume
    pub tolerance_min: Option<i64>,  // ±N minutes around deadline acceptable
    // ── Shiftable-load fields (Plan C) ──────────────────────────────────────
    pub power_kw: Option<f64>,
    pub duration_min: Option<u32>,
    pub earliest_start: Option<DateTime<Utc>>,
    /// EV only: km expected after this session's departure. Absent = use the EV's
    /// own default, and say so in the plan rather than substituting silently.
    pub expected_trip_distance_km: Option<f64>,
    /// EV only: when the car is expected back from that trip. Paired with the
    /// distance above; a half-stated estimate is refused rather than completed by a
    /// guess.
    pub expected_return_time: Option<DateTime<Utc>>,
    pub latest_end: Option<DateTime<Utc>>,
    // ── Per-device overrides (Plan D) ────────────────────────────────────────
    pub soft_deadline: Option<bool>,
    pub target_temp_c: Option<f64>,
    // ── Request mode (BL-28) — omitted = BY_DEADLINE (legacy behaviour) ─────
    pub mode: Option<UserRequestMode>,
    /// EV only: the queued sessions this submission intends to displace.
    ///
    /// Absent means "displace nothing" — a clash is then refused, which is the
    /// default and the safe answer. Present, it must name exactly the sessions the
    /// candidate clashes with, so the confirmation refers to the plans the user was
    /// actually shown rather than to whatever happens to clash when the server gets
    /// around to it (`ev-session-conflict-resolution`).
    #[serde(default)]
    pub replace_session_ids: Option<Vec<uuid::Uuid>>,
}

#[derive(Debug, serde::Deserialize, ts_rs::TS)]
#[ts(rename = "RequestDeadlineInput", optional_fields = nullable)]
pub struct RequestDeadlineParams {
    pub latest_end: DateTime<Utc>,
    pub max_total_cost_eur: Option<f64>,
    pub max_marginal_rate_eur_kwh: Option<f64>,
    pub min_completion: Option<f64>,
}

#[derive(Debug, serde::Deserialize, ts_rs::TS)]
#[ts(rename = "ComfortRateInput", optional_fields = nullable)]
pub struct ComfortRateParams {
    pub fill: f64,
    pub bid: f64,
    /// Max gCO2/kWh the user accepts at this fill level (BL-17 comfort bidding).
    /// `None` = no CO2 preference expressed, treated as 0.0.
    pub co2: Option<f64>,
}

/// Error type for user request validation.
#[derive(Debug)]
pub enum RequestError {
    UnknownAsset(String),
    NoDeadlines,
    /// The request states no target and the asset declares no default to fall back on.
    MissingTarget {
        asset_id: String,
    },
    ZeroEnergy,
    /// The request states no power and the asset declares no rating to run at.
    NoPowerRating {
        asset_id: String,
    },
    /// `earliest_start` at or after the deadline: the charging window is empty, so
    /// no amount of planning could serve it. Distinct from a clash with another
    /// session - this request is malformed on its own terms.
    EmptyChargingWindow {
        earliest_start: DateTime<Utc>,
        latest_end: DateTime<Utc>,
    },
    /// The EV charging window overlaps sessions already queued, and the
    /// submission did not state that it meant to displace them.
    ///
    /// Carries each clashing session in full, not just its id: the caller has to
    /// name the plan back to the user ("your plan for Tue 06:00"), and looking the
    /// ids up separately would make that prompt a second, independently derived
    /// account of the very thing it is explaining - free to disagree with it.
    EvSessionsConflict {
        conflicts: Vec<ClashingSession>,
    },
    /// Half of a trip estimate. A distance with no return time is energy with no
    /// instant to apply it to; a return time with no distance is an instant with no
    /// energy. Neither half can be planned for, and completing it by guessing is
    /// exactly what this project removed, so the submission is refused and says
    /// which part is missing.
    ///
    /// One field, not two: this variant exists only for the exclusive-or case, so
    /// "the distance was given" already says the return time was the missing half.
    IncompleteTripEstimate {
        has_distance: bool,
    },
    /// A replace instruction was stated but does not match the queue. Carries the
    /// queue's own rejection so the caller can re-prompt with current truth.
    EvReplaceRejected {
        rejection: EvSessionReplaceRejection,
        conflicts: Vec<ClashingSession>,
    },
}

/// A queued EV session a submission clashes with, reduced to what a prompt needs.
///
/// Deliberately not the whole `EvSession`: this crosses a boundary to be rendered,
/// and the comfort curve, mode and budget of someone else's plan are not the user's
/// business when all they are being asked is which of two plans to keep.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
pub struct ClashingSession {
    pub id: uuid::Uuid,
    pub window_start: DateTime<Utc>,
    pub departure_time: DateTime<Utc>,
    #[serde(rename = "target_soc")]
    #[ts(rename = "target_soc")]
    pub target_soc_frac: f64,
}

impl ClashingSession {
    /// Reduce a queued session to the fields a conflict prompt renders.
    pub fn of(s: &crate::entities::device_session::EvSession) -> Self {
        Self {
            id: s.id,
            window_start: s.window_start,
            departure_time: s.departure_time,
            target_soc_frac: s.target_soc_frac,
        }
    }
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequestError::UnknownAsset(id) => write!(f, "unknown asset '{id}'"),
            RequestError::NoDeadlines => write!(f, "at least one deadline is required"),
            RequestError::MissingTarget { asset_id } => write!(
                f,
                "no target given and asset '{asset_id}' declares no default target"
            ),
            RequestError::ZeroEnergy => write!(f, "computed target_energy_kwh is zero or negative (asset may already be at or above the target)"),
            RequestError::NoPowerRating { asset_id } => write!(
                f,
                "no desired_power_kw given and asset '{asset_id}' declares no rating"
            ),
            RequestError::EmptyChargingWindow { earliest_start, latest_end } => write!(
                f,
                "charging window is empty: available from {earliest_start} but due by {latest_end}"
            ),
            RequestError::IncompleteTripEstimate { has_distance } => write!(
                f,
                "a trip estimate needs both a distance and a return time; the {} is missing",
                if *has_distance { "return time" } else { "distance" }
            ),
            RequestError::EvSessionsConflict { conflicts } => write!(
                f,
                "charging window overlaps {} queued session(s)",
                conflicts.len()
            ),
            RequestError::EvReplaceRejected { rejection, .. } => write!(f, "{rejection}"),
        }
    }
}

/// A request's energy and power: the stated values, else the asset's own answers - the energy its
/// stated (or declared) target needs, and its rating (R-122, R-124).
fn energy_and_power(
    body: &CreateUserRequestParams,
    slice: &AssetRequestSlice,
) -> Result<(f64, f64), RequestError> {
    let target_energy_kwh = match body.target_energy_kwh {
        Some(kwh) => kwh,
        None => slice
            .energy_to_target_kwh(body.target_soc_frac, body.target_temp_c)
            .ok_or_else(|| RequestError::MissingTarget {
                asset_id: body.asset_id.clone(),
            })?,
    };
    if target_energy_kwh < 1e-6 {
        return Err(RequestError::ZeroEnergy);
    }
    let desired_power_kw = body
        .desired_power_kw
        .or_else(|| slice.rated_power_kw())
        .ok_or_else(|| RequestError::NoPowerRating {
            asset_id: body.asset_id.clone(),
        })?;
    Ok((target_energy_kwh, desired_power_kw))
}

/// Create a UserRequest from POST /user-requests params.
///
/// Returns the UserRequest. The caller (hems.rs handler) is responsible for
/// creating and storing the appropriate device session (EvSession or HeaterTarget).
pub fn create_from_body(
    body: CreateUserRequestParams,
    asset_data: &[AssetRequestSlice],
    now: DateTime<Utc>,
) -> Result<UserRequest, RequestError> {
    if body.deadlines.is_empty() {
        return Err(RequestError::NoDeadlines);
    }

    let slice = asset_data
        .iter()
        .find(|s| s.id == body.asset_id)
        .ok_or_else(|| RequestError::UnknownAsset(body.asset_id.clone()))?;

    let (target_energy_kwh, desired_power_kw) = energy_and_power(&body, slice)?;

    // Build completion policy string for storage
    let completion_policy_str = body.completion_policy.unwrap_or_else(|| {
        use crate::entities::asset::CompletionPolicy;
        match slice.completion_policy {
            CompletionPolicy::Continue => "CONTINUE".to_string(),
            CompletionPolicy::Stop => "STOP".to_string(),
        }
    });

    // Build comfort rates (user-specified or asset default)
    let comfort_rates: Vec<ComfortRate> = if let Some(ref rates) = body.comfort_rates {
        rates
            .iter()
            .map(|r| ComfortRate {
                fill: r.fill,
                max_marginal_price_eur_kwh: r.bid,
                max_marginal_co2: r.co2.unwrap_or(0.0),
            })
            .collect()
    } else {
        slice.comfort_rates.clone()
    };

    // Build deadline list from input
    let mut request_deadlines: Vec<RequestDeadline> = body
        .deadlines
        .iter()
        .map(|d| RequestDeadline {
            latest_end: d.latest_end,
            max_total_cost_eur: d.max_total_cost_eur,
            max_marginal_rate_eur_kwh: d.max_marginal_rate_eur_kwh,
            min_completion: d.min_completion.unwrap_or(0.8),
        })
        .collect();

    // Apply top-level budget_eur as first-tier cost ceiling if not already set
    if let Some(budget) = body.budget_eur {
        if let Some(first) = request_deadlines.first_mut() {
            if first.max_total_cost_eur.is_none() {
                first.max_total_cost_eur = Some(budget);
            }
        }
    }

    let tier_count = request_deadlines.len();
    let max_total_cost_eur = request_deadlines.first().and_then(|t| t.max_total_cost_eur);
    let interruptible = body.interruptible.unwrap_or(false);
    let tolerance_min = body.tolerance_min;

    let user_request = UserRequest {
        id: Uuid::new_v4(),
        asset_id: body.asset_id,
        target_soc_frac: slice.target_soc_frac(body.target_soc_frac),
        target_energy_kwh,
        desired_power_kw,
        deadlines: request_deadlines,
        mode: body.mode.unwrap_or_default(),
        completion_policy: completion_policy_str,
        max_total_cost_eur,
        tier_count,
        session_id: None,   // set by caller after device session is created
        session_type: None, // set by caller (Ev, Heater, etc.)
        comfort_rates,
        status: UserRequestStatus::Active,
        estimated_cost_eur: 0.0,
        estimated_co2_g: 0.0,
        accumulated_cost_eur: 0.0,
        interruptible,
        tolerance_min,
        budget_eur: body.budget_eur,
        created_at: now,
        updated_at: now,
    };

    Ok(user_request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::asset::CompletionPolicy;
    use crate::entities::asset_params::AssetRequestSlice;
    use chrono::TimeZone;

    /// R-154: POST /user-requests' JSON reads straight into the params: the wire name
    /// `target_soc` lands in `target_soc_frac`, nested deadlines and comfort rates read, and
    /// every option the UI leaves out is `None`.
    #[test]
    fn create_user_request_params_reads_the_ui_body() {
        let body: CreateUserRequestParams = serde_json::from_str(
            r#"{
                "asset_id": "ev",
                "target_soc": 0.8,
                "deadlines": [{"latest_end": "2026-08-15T18:00:00Z", "max_total_cost_eur": 4.5}],
                "comfort_rates": [{"fill": 0.5, "bid": 0.3, "co2": null}]
            }"#,
        )
        .unwrap();
        assert_eq!(body.asset_id, "ev");
        assert_eq!(body.target_soc_frac, Some(0.8));
        assert_eq!(
            body.deadlines[0].latest_end,
            Utc.with_ymd_and_hms(2026, 8, 15, 18, 0, 0).unwrap()
        );
        assert_eq!(body.deadlines[0].max_total_cost_eur, Some(4.5));
        assert_eq!(body.deadlines[0].min_completion, None);
        let rates = body.comfort_rates.as_ref().unwrap();
        assert_eq!(
            (rates[0].fill, rates[0].bid, rates[0].co2),
            (0.5, 0.3, None)
        );
        assert_eq!(body.mode, None);
        assert_eq!(body.replace_session_ids, None);
        assert_eq!(body.expected_return_time, None);
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 15, 12, 0, 0).unwrap()
    }

    fn far_future() -> DateTime<Utc> {
        now() + chrono::Duration::hours(6)
    }

    fn slice(id: &str) -> AssetRequestSlice {
        AssetRequestSlice {
            request_kind: None,
            default_target_temp_c: None,
            id: id.to_string(),
            current_soc: Some(0.3),
            default_soc_target: Some(0.8),
            capacity_kwh: Some(10.0),
            max_charge_kw: Some(3.7),
            thermal: None,
            completion_policy: CompletionPolicy::Continue,
            comfort_rates: vec![],
        }
    }

    fn deadline_input(max_total_cost_eur: Option<f64>) -> RequestDeadlineParams {
        RequestDeadlineParams {
            latest_end: far_future(),
            max_total_cost_eur,
            max_marginal_rate_eur_kwh: None,
            min_completion: None,
        }
    }

    fn base_body() -> CreateUserRequestParams {
        CreateUserRequestParams {
            asset_id: "ev".to_string(),
            target_soc_frac: None,
            target_energy_kwh: None,
            desired_power_kw: None,
            deadlines: vec![deadline_input(None)],
            completion_policy: None,
            comfort_rates: None,
            budget_eur: None,
            interruptible: None,
            tolerance_min: None,
            power_kw: None,
            duration_min: None,
            earliest_start: None,
            expected_trip_distance_km: None,
            expected_return_time: None,
            latest_end: None,
            soft_deadline: None,
            target_temp_c: None,
            mode: None,
            replace_session_ids: None,
        }
    }

    /// A heater slice: 40 °C now, 30 °C floor, 0.2 kWh/°C, rated 6 kW (`ThermalRequestDefaults`).
    fn heater_slice(default_target_temp_c: Option<f64>) -> AssetRequestSlice {
        use crate::entities::asset_params::ThermalRequestDefaults;
        AssetRequestSlice {
            default_target_temp_c,
            current_soc: None,
            default_soc_target: None,
            capacity_kwh: None,
            max_charge_kw: None,
            thermal: Some(ThermalRequestDefaults {
                temperature_c: 40.0,
                temp_min_c: 30.0,
                thermal_mass_kwh_per_c: 0.2,
                rated_kw: 6.0,
            }),
            ..slice("heater")
        }
    }

    fn heater_body(target_temp_c: Option<f64>) -> CreateUserRequestParams {
        CreateUserRequestParams {
            asset_id: "heater".to_string(),
            target_temp_c,
            ..base_body()
        }
    }

    /// R-124: the VEN UI's heater request states a temperature and no energy. The heater answers
    /// how much energy that target needs, and its rating is the power.
    #[test]
    fn heater_request_with_only_a_target_temperature_gets_the_heaters_energy_and_rating() {
        let req = create_from_body(heater_body(Some(55.0)), &[heater_slice(None)], now()).unwrap();
        assert!(
            (req.target_energy_kwh - 3.0).abs() < 1e-9,
            "(55-40) * 0.2 kWh"
        );
        assert!((req.desired_power_kw - 6.0).abs() < 1e-9);
    }

    #[test]
    fn heater_request_without_a_target_needs_the_energy_of_the_declared_default() {
        let req = create_from_body(heater_body(None), &[heater_slice(Some(50.0))], now()).unwrap();
        assert!(
            (req.target_energy_kwh - 2.0).abs() < 1e-9,
            "(50-40) * 0.2 kWh"
        );
    }

    #[test]
    fn heater_already_at_the_target_is_zero_energy() {
        let err =
            create_from_body(heater_body(Some(40.0)), &[heater_slice(None)], now()).unwrap_err();
        assert!(matches!(err, RequestError::ZeroEnergy), "got {err:?}");
    }

    #[test]
    fn heater_request_with_no_target_and_no_declared_default_is_missing_target() {
        let err = create_from_body(heater_body(None), &[heater_slice(None)], now()).unwrap_err();
        assert!(
            matches!(err, RequestError::MissingTarget { .. }),
            "got {err:?}"
        );
    }

    /// R-122: a request that states energy but no power runs at the asset's own rating.
    #[test]
    fn explicit_energy_without_power_runs_at_the_heaters_rating() {
        let mut body = heater_body(Some(55.0));
        body.target_energy_kwh = Some(4.0);
        let req = create_from_body(body, &[heater_slice(None)], now()).unwrap();
        assert!((req.desired_power_kw - 6.0).abs() < 1e-9);
    }

    /// R-122: an asset with no rating and no stated power is refused, never given a guessed 1 kW.
    #[test]
    fn no_stated_power_and_no_rating_is_refused() {
        let mut s = slice("ev");
        s.max_charge_kw = None;
        let mut body = base_body();
        body.target_energy_kwh = Some(4.0);
        let err = create_from_body(body, &[s], now()).unwrap_err();
        assert!(
            matches!(&err, RequestError::NoPowerRating { asset_id } if asset_id == "ev"),
            "got {err:?}"
        );
    }

    #[test]
    fn no_deadlines_is_rejected() {
        let mut body = base_body();
        body.deadlines = vec![];
        let err = create_from_body(body, &[slice("ev")], now()).unwrap_err();
        assert!(matches!(err, RequestError::NoDeadlines));
    }

    #[test]
    fn unknown_asset_id_is_rejected() {
        let body = base_body();
        // asset_data only knows "battery", not "ev" (the body's asset_id)
        let err = create_from_body(body, &[slice("battery")], now()).unwrap_err();
        match err {
            RequestError::UnknownAsset(id) => assert_eq!(id, "ev"),
            other => panic!("expected UnknownAsset, got {other:?}"),
        }
    }

    #[test]
    fn explicit_target_energy_kwh_zero_is_rejected() {
        let mut body = base_body();
        body.target_energy_kwh = Some(0.0);
        let err = create_from_body(body, &[slice("ev")], now()).unwrap_err();
        assert!(matches!(err, RequestError::ZeroEnergy));
    }

    #[test]
    fn explicit_target_energy_kwh_negative_is_rejected() {
        let mut body = base_body();
        body.target_energy_kwh = Some(-2.5);
        let err = create_from_body(body, &[slice("ev")], now()).unwrap_err();
        assert!(matches!(err, RequestError::ZeroEnergy));
    }

    #[test]
    fn asset_already_at_or_above_target_soc_is_rejected() {
        // current_soc (0.9) already meets default_soc_target (0.8) -- resolve_request_target
        // returns None, and create_from_body must surface that as ZeroEnergy, not panic
        // or silently create a zero-energy request.
        let mut s = slice("ev");
        s.current_soc = Some(0.9);
        s.default_soc_target = Some(0.8);
        let body = base_body();
        let err = create_from_body(body, &[s], now()).unwrap_err();
        assert!(matches!(err, RequestError::ZeroEnergy));
    }

    #[test]
    fn resolves_target_energy_from_soc_gap_when_not_explicit() {
        // current_soc=0.3, target_soc=0.8, capacity=10 kWh -> 5.0 kWh needed
        let s = slice("ev");
        let body = base_body();
        let req = create_from_body(body, &[s], now()).unwrap();
        assert!((req.target_energy_kwh - 5.0).abs() < 1e-9);
        // desired_power_kw falls back to the asset's own max_charge_kw
        assert!((req.desired_power_kw - 3.7).abs() < 1e-9);
    }

    #[test]
    fn resolves_target_energy_using_explicit_target_soc_over_asset_default() {
        let s = slice("ev"); // current_soc=0.3, default_soc_target=0.8
        let mut body = base_body();
        body.target_soc_frac = Some(0.6); // overrides the asset's default_soc_target of 0.8
        let req = create_from_body(body, &[s], now()).unwrap();
        // (0.6 - 0.3) * 10.0 = 3.0 kWh, not (0.8-0.3)*10=5.0
        assert!((req.target_energy_kwh - 3.0).abs() < 1e-9);
    }

    #[test]
    fn explicit_target_energy_kwh_defaults_desired_power_to_the_assets_rating() {
        let mut body = base_body();
        body.target_energy_kwh = Some(8.0);
        body.desired_power_kw = None;
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert!((req.target_energy_kwh - 8.0).abs() < 1e-9);
        assert!(
            (req.desired_power_kw - 3.7).abs() < 1e-9,
            "the EV's max_charge_kw, not 1 kW"
        );
    }

    #[test]
    fn explicit_desired_power_kw_overrides_asset_max_charge_kw() {
        let mut body = base_body();
        body.target_energy_kwh = Some(8.0);
        body.desired_power_kw = Some(2.2);
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert!((req.desired_power_kw - 2.2).abs() < 1e-9);
    }

    #[test]
    fn completion_policy_defaults_from_asset_continue() {
        let mut s = slice("ev");
        s.completion_policy = CompletionPolicy::Continue;
        let body = base_body();
        let req = create_from_body(body, &[s], now()).unwrap();
        assert_eq!(req.completion_policy, "CONTINUE");
    }

    #[test]
    fn completion_policy_defaults_from_asset_stop() {
        let mut s = slice("ev");
        s.completion_policy = CompletionPolicy::Stop;
        let body = base_body();
        let req = create_from_body(body, &[s], now()).unwrap();
        assert_eq!(req.completion_policy, "STOP");
    }

    #[test]
    fn completion_policy_explicit_override_wins_over_asset_default() {
        let mut s = slice("ev");
        s.completion_policy = CompletionPolicy::Continue;
        let mut body = base_body();
        body.completion_policy = Some("STOP".to_string());
        let req = create_from_body(body, &[s], now()).unwrap();
        assert_eq!(req.completion_policy, "STOP");
    }

    #[test]
    fn comfort_rates_default_from_asset_when_unspecified() {
        let mut s = slice("ev");
        s.comfort_rates = vec![ComfortRate {
            fill: 0.5,
            max_marginal_price_eur_kwh: 0.3,
            max_marginal_co2: 200.0,
        }];
        let body = base_body();
        let req = create_from_body(body, &[s], now()).unwrap();
        assert_eq!(req.comfort_rates.len(), 1);
        assert!((req.comfort_rates[0].max_marginal_co2 - 200.0).abs() < 1e-9);
    }

    #[test]
    fn comfort_rates_explicit_override_replaces_asset_default_co2_defaults_to_zero_when_omitted() {
        // Explicit comfort_rates in the request body override the asset's own default curve
        // entirely (a different curve, different fill/price). When the override's `co2` field
        // is omitted, it defaults to 0.0 -- distinct from the asset default's own CO2 value,
        // proving the override genuinely replaces rather than merges with the asset default.
        let mut s = slice("ev");
        s.comfort_rates = vec![ComfortRate {
            fill: 0.5,
            max_marginal_price_eur_kwh: 0.3,
            max_marginal_co2: 200.0,
        }];
        let mut body = base_body();
        body.comfort_rates = Some(vec![ComfortRateParams {
            fill: 1.0,
            bid: 0.5,
            co2: None,
        }]);
        let req = create_from_body(body, &[s], now()).unwrap();
        assert_eq!(req.comfort_rates.len(), 1);
        assert!((req.comfort_rates[0].fill - 1.0).abs() < 1e-9);
        assert!((req.comfort_rates[0].max_marginal_price_eur_kwh - 0.5).abs() < 1e-9);
        assert!((req.comfort_rates[0].max_marginal_co2 - 0.0).abs() < 1e-9);
    }

    #[test]
    fn comfort_rates_explicit_override_co2_bid_is_passed_through_when_given() {
        // BL-17 comfort bidding: an explicit CO2 bid in the request body must actually reach
        // the resolved ComfortRate, not be silently dropped -- this is the exact gap the whole
        // CO2-comfort-bidding feature exists to close.
        let mut body = base_body();
        body.comfort_rates = Some(vec![ComfortRateParams {
            fill: 1.0,
            bid: 0.5,
            co2: Some(150.0),
        }]);
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert_eq!(req.comfort_rates.len(), 1);
        assert!((req.comfort_rates[0].max_marginal_co2 - 150.0).abs() < 1e-9);
    }

    #[test]
    fn budget_eur_backfills_first_deadline_cost_ceiling_when_unset() {
        let mut body = base_body();
        body.deadlines = vec![deadline_input(None)];
        body.budget_eur = Some(50.0);
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert_eq!(req.deadlines[0].max_total_cost_eur, Some(50.0));
        assert_eq!(req.max_total_cost_eur, Some(50.0));
    }

    #[test]
    fn budget_eur_does_not_override_an_already_set_deadline_cost_ceiling() {
        let mut body = base_body();
        body.deadlines = vec![deadline_input(Some(20.0))];
        body.budget_eur = Some(50.0); // must not clobber the explicit per-deadline ceiling
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert_eq!(req.deadlines[0].max_total_cost_eur, Some(20.0));
    }

    #[test]
    fn tier_count_reflects_number_of_deadlines() {
        let mut body = base_body();
        body.deadlines = vec![
            deadline_input(Some(20.0)),
            deadline_input(None),
            deadline_input(None),
        ];
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert_eq!(req.tier_count, 3);
        // max_total_cost_eur is API convenience for the *first* tier only
        assert_eq!(req.max_total_cost_eur, Some(20.0));
    }

    #[test]
    fn min_completion_defaults_to_0_8_when_unspecified() {
        let body = base_body(); // deadline_input(None) has min_completion: None
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert!((req.deadlines[0].min_completion - 0.8).abs() < 1e-9);
    }

    #[test]
    fn mode_defaults_to_by_deadline_when_unspecified() {
        let body = base_body();
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert_eq!(req.mode, UserRequestMode::ByDeadline);
    }

    #[test]
    fn mode_explicit_value_is_passed_through() {
        let mut body = base_body();
        body.mode = Some(UserRequestMode::Asap);
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert_eq!(req.mode, UserRequestMode::Asap);
    }

    #[test]
    fn interruptible_defaults_to_false_when_unspecified() {
        let body = base_body();
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert!(!req.interruptible);
    }

    #[test]
    fn interruptible_explicit_true_is_passed_through() {
        let mut body = base_body();
        body.interruptible = Some(true);
        let req = create_from_body(body, &[slice("ev")], now()).unwrap();
        assert!(req.interruptible);
    }
}
