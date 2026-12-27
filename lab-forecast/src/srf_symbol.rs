//! SRF Meteo's weather symbol -> the shared `SkyCondition`: the table for consumers that hold SRF's raw
//! `symbol_id` instead of the translated `sky_condition` (the PV transform's callers, the PV fit).
//!
//! Owns: the one copy of the weather publisher's SRF table in this repo (source: the publisher's
//! `SrfWeatherToMqtt.py`, which translates the live forecast; history read from its store carries only the
//! raw code). Must never: guess a code it does not know (that is `Unknown`, as the publisher sends it).

use crate::weather::SkyCondition;

/// The sky condition of an SRF symbol. A negative symbol is the night variant of the same weather; a code
/// outside the table is `Unknown`.
pub fn sky_condition_from_srf_symbol(symbol_id: i64) -> SkyCondition {
    use SkyCondition::*;
    match symbol_id.unsigned_abs() {
        1 => Clear,
        10 => MostlyClear,
        3 => PartlyCloudy,
        19 => Overcast,
        4 | 20 | 25 => Rain,
        5 => Thunderstorm,
        6 | 21 => Snow,
        8 | 22 => Sleet,
        2 | 17 => Fog,
        _ => Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_condition_from_srf_symbol_follows_the_publishers_table() {
        let table = [
            (1, SkyCondition::Clear),
            (10, SkyCondition::MostlyClear),
            (3, SkyCondition::PartlyCloudy),
            (19, SkyCondition::Overcast),
            (20, SkyCondition::Rain),
            (4, SkyCondition::Rain),
            (25, SkyCondition::Rain),
            (5, SkyCondition::Thunderstorm),
            (21, SkyCondition::Snow),
            (6, SkyCondition::Snow),
            (22, SkyCondition::Sleet),
            (8, SkyCondition::Sleet),
            (2, SkyCondition::Fog),
            (17, SkyCondition::Fog),
        ];
        for (code, sky) in table {
            assert_eq!(sky_condition_from_srf_symbol(code), sky, "symbol {code}");
        }
    }

    #[test]
    fn sky_condition_from_srf_symbol_drops_the_night_sign() {
        assert_eq!(
            sky_condition_from_srf_symbol(-3),
            SkyCondition::PartlyCloudy
        );
        assert_eq!(sky_condition_from_srf_symbol(-1), SkyCondition::Clear);
    }

    #[test]
    fn sky_condition_from_srf_symbol_reads_an_unlisted_code_as_unknown() {
        for code in [0, 11, 23, 26, 27, 99] {
            assert_eq!(sky_condition_from_srf_symbol(code), SkyCondition::Unknown);
        }
    }
}
