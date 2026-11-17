Feature: Forecast feed — a VEN plans on the lab-forecaster's retained forecasts and falls back on its own
  A VEN with FORECAST_MQTT_HOST subscribes to the forecast topics of its site
  (docs/architecture/forecast_publication.md, "The VEN as a consumer"). It plans on a received series
  while that series is before its valid_until, refuses a message that does not declare what its numbers
  mean, and computes the series itself otherwise. GET /weather names the source of every series.

  The VEN under test is test-ven-forecast-feed, on its own site `forecast-feed`, so the retained
  forecasts of these scenarios never reach test-ven-1 (whose weather scenarios expect the in-process
  forecast). Its messages are copies of what the real test-forecaster published for VEN-1's site.

  @forecast-feed
  Scenario: A fresh PV forecast from the forecaster is planned on
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    When that PV forecast is published for the forecast-feed VEN's site
    Then the forecast-feed VEN plans its "pv/pv" series on the forecaster's forecast

  @forecast-feed
  Scenario: A fresh base-load forecast from the forecaster is planned on
    Given a base-load measurement of 0.5 kW is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained base-load forecast for VEN-1's site
    When that base-load forecast is published for the forecast-feed VEN's site
    Then the forecast-feed VEN plans its "base_load" series on the forecaster's forecast

  @forecast-feed
  Scenario: A message without its unit is refused and the last valid forecast stays in use
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    When that PV forecast is published for the forecast-feed VEN's site
    Then the forecast-feed VEN plans its "pv/pv" series on the forecaster's forecast
    When a copy of that PV forecast without its "unit" is published for the forecast-feed VEN's site
    Then the forecast-feed VEN shows its "pv/pv" message refused, naming "unit"
    And the forecast-feed VEN plans its "pv/pv" series on the forecaster's forecast

  @forecast-feed
  Scenario: An expired forecast is not planned on; the VEN computes the series itself
    Given a weather forecast message is published to the test Mosquitto broker for VEN-1
    Then the lab-forecaster has published a retained PV forecast for the array "pv" of VEN-1's site
    When a copy of that PV forecast that expired 30 minutes ago is published for the forecast-feed VEN's site
    Then the forecast-feed VEN plans its "pv/pv" series on its own computation, naming the expired model
