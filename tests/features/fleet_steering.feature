Feature: Steering the fleet from one page (fleet steering)
  The VTN UI's Steering page sets the conditions the lab fleet plans under: objectives go to a
  ticked group of VENs, and a tariff or a capacity limit is drafted and published to them; the page
  then shows how each VEN replanned against its plan from before.

  Background:
    Given I have a VTN token as "bl-client"

  Scenario: A group objective command reaches only the listed VENs
    When the fleet switches the group "ven-2" to "opportunistic"
    Then the fleet switch goes only to "ven-2"
    And within 45 seconds VEN-2 reports "opportunistic" set by "fleet"

  Scenario: The cockpit knows the tariff each VEN plans with
    Given I wait for the fleet plan to carry the plan the VEN is working to
    Then the fleet's assumed tariffs give "ven-1" an import price from now on

  Scenario: A capacity limit published through the BFF reaches the VEN declared and is the limit it plans with
    Given I create a rate-system program and save its ID
    When I publish a 30 kW import limit for "ven-1" over the next hour through the BFF
    Then within 60 seconds the fleet signals show "ven-1" an import limit of 30 kW declared by the event
    And within 120 seconds the planned signals give "ven-1" the import limit of 30 kW it planned with

  Scenario: A tariff published to a tag reaches the VENs carrying the tag and no other
    Given I create a rate-system program and save its ID
    And "ven-1" carries the tag "bdd-feeder"
    Then tagging "ven-1" with the name "ven-2" is refused
    When I publish a tariff of 0.77 EUR/kWh to the tag "bdd-feeder" over the next 2 hours through the BFF
    Then the VTN gives "ven-1" that tariff event and not "ven-2"
    And within 60 seconds the fleet signals show "ven-1" that tariff and not "ven-2"

  Scenario: A repeating tariff is named where receivers stop unrolling it, counted from now
    Given I create a rate-system program and save its ID
    When I publish an hourly tariff that began 2001 hours ago and repeats for 9999 years, to no VEN
    Then the fleet signals over the next hour do not name that tariff
    And the fleet signals over the next 2001 hours say receivers reach that tariff for 2000 intervals from the current one

  Scenario: A published tariff's effect shows how the targeted VEN replanned and the freedom it took
    Given I create a rate-system program and save its ID
    When I publish a tariff of 0.95 EUR/kWh for "ven-1" over the next 3 hours through the BFF
    Then within 120 seconds the signal's effect shows "ven-1" replanned against its plan from before
    And the signal's effect counts 3 VEN-hours touched and no envelope

  Scenario: Publishing from the Steering editor replaces the tariff in force for the chosen VENs and keeps their limits
    Given I create a rate-system program and save its ID
    When I publish a tariff of 0.61 EUR/kWh for "ven-2" over the next 3 hours through the BFF
    And I publish a 30 kW import limit for "ven-2" over the next hour through the BFF
    And the Steering editor publishes a daily tariff of 0.42 EUR/kWh to "ven-2"
    Then the publish removed the earlier tariff for "ven-2" and kept the limit
    And the published tariffs list that publish first, for "ven-2"

  Scenario: A published tariff saved by name keeps its tile under that name, with the lowest peak planned with it
    # ven-1, as in the effect scenario above: published to ven-2, no plan of it ever counted as made
    # after the tariff in the test stack (GB-82).
    Given I create a rate-system program and save its ID
    When the Steering editor publishes a daily tariff of 0.42 EUR/kWh to "ven-1"
    And I save that published tariff as a draft named "bdd balance"
    Then the published tariffs list that publish first, named "bdd balance"
    And within 180 seconds the published tariffs give that publish a lowest peak import

  Scenario: A tariff draft saved by name is listed with its pattern and can be deleted
    When I save a tariff draft named "bdd evening" through the BFF
    Then the saved tariff drafts list "bdd evening" with its 24 intervals
    When I delete the tariff draft "bdd evening"
    Then the saved tariff drafts do not list "bdd evening"
