//! The names of the input topics a site publishes on: the weather forecast and its heartbeat, the live
//! measurements, and the PV transform's request and reply tree. One definition for the VEN and the
//! forecaster; the forecast topics are in `forecast_payload`.
//!
//! Owns: the topic layouts of `docs/architecture/weather_forecast.md` and `real_measurement_mqtt.md`.
//! Reads: root and site names handed in. Must never: validate them (the broker is the authority on what
//! it accepts) or touch a socket.

/// `<root>/weather/<site>/forecast`: the retained hourly weather forecast.
pub fn weather_forecast_topic(root: &str, site: &str) -> String {
    format!("{root}/weather/{site}/forecast")
}

/// `<root>/weather/<site>/status`: the weather source's heartbeat.
pub fn weather_status_topic(root: &str, site: &str) -> String {
    format!("{root}/weather/{site}/status")
}

/// `<root>/measurement/<site>/<signal>`: a live meter reading (`pv`, `base_load`).
pub fn measurement_topic(root: &str, site: &str, signal: &str) -> String {
    format!("{root}/measurement/{site}/{signal}")
}

/// `<root>/forecast/<site>/pv_transform/request`: requests for the PV transform (`pv_transform`).
pub fn pv_transform_request_topic(root: &str, site: &str) -> String {
    format!("{root}/forecast/{site}/pv_transform/request")
}

/// `<root>/forecast/<site>/pv_transform/reply/`: the only tree a PV transform reply may be sent to; each
/// caller names its own topic below it.
pub fn pv_transform_reply_prefix(root: &str, site: &str) -> String {
    format!("{root}/forecast/{site}/pv_transform/reply/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_topics_follow_the_documented_layout() {
        assert_eq!(
            weather_forecast_topic("openadr-lab", "hometown"),
            "openadr-lab/weather/hometown/forecast"
        );
        assert_eq!(
            weather_status_topic("openadr-lab", "hometown"),
            "openadr-lab/weather/hometown/status"
        );
    }

    #[test]
    fn pv_transform_topics_follow_the_documented_layout() {
        assert_eq!(
            pv_transform_request_topic("openadr-lab", "hometown"),
            "openadr-lab/forecast/hometown/pv_transform/request"
        );
        assert_eq!(
            pv_transform_reply_prefix("openadr-lab", "hometown"),
            "openadr-lab/forecast/hometown/pv_transform/reply/"
        );
    }

    #[test]
    fn measurement_topic_names_the_signal() {
        assert_eq!(
            measurement_topic("openadr-lab", "hometown", "pv"),
            "openadr-lab/measurement/hometown/pv"
        );
        assert_eq!(
            measurement_topic("openadr-lab", "hometown", "base_load"),
            "openadr-lab/measurement/hometown/base_load"
        );
    }
}
