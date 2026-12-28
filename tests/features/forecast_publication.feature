Feature: Forecast publication — the lab-forecaster publishes retained PV forecasts
  The lab-forecaster container turns the weather forecast into retained MQTT messages
  (docs/architecture/forecast_publication.md): one PV series per array, their site total, and a status,
  each declaring what its numbers mean. A reader needs only the broker.

  @forecast-publication
  Scenario: A weather forecast becomes a retained, declared PV forecast
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    And that forecast declares power in kW, positive for generation, natural, as the average over each step
    And that forecast is valid for 90 minutes and covers 24 hours
    And the retained site total equals the PV forecast of the array "pv"

  @forecast-publication
  Scenario: The status names its producer and inputs, and says cold start while the base-load history is short
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    And the lab-forecaster's status is "cold_start" and names its producer and the age of its inputs

  @forecast-publication
  Scenario: A stale weather forecast is reported and the forecast is not refreshed
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    Given a weather forecast message older than the staleness threshold is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster's status becomes "weather_stale"
    And the retained PV forecast of the array "pv" is not refreshed while the weather stays stale

  @forecast-publication
  Scenario: The base load is published from the first measurement on, declared as consumption
    Given a base-load measurement of 0.5 kW is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained base-load forecast for VEN-1's site
    And that base-load forecast declares power in kW, positive for consumption, with no curtailment
    And that base-load forecast covers 48 hours in 1-hour steps and names its model

  @forecast-publication
  Scenario: The three-hour weather samples become a far PV forecast beside the hourly one
    Given a weather forecast message with 16 three-hour samples is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    And that forecast is valid for 90 minutes and covers 24 hours
    And the lab-forecaster has published a retained far PV forecast for VEN-1's site
    And that forecast declares power in kW, positive for generation, natural, as the average over each step
    And that forecast is valid for 90 minutes and covers 48 hours
    And that forecast starts at the first three-hour sample in 3-hour steps and names the model "pv-far-2026-12-27"

  @forecast-publication
  Scenario: A PV transform request is answered with the live model's PV for the past hours it names
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    When a PV transform request for 3 past hours with SRF symbols is published for VEN-1's site
    Then the reply names the model by its fit "pv-2026-12-27" and carries the location guard
    And the reply has 3 hours, PV in daylight and a null kW for the hour without irradiance
