Feature: Steering the fleet from one page (fleet steering)
  The VTN UI's Steering page sets the conditions the lab fleet plans under and states the fleet
  curve wanted. Objectives go to a ticked group of VENs; a capacity limit is drafted and published
  like a tariff; the target curve is kept by the BFF, versioned, and set against the summed plan
  of the steered VENs hour by hour. The advisor tunes the price toward the target round by round,
  updating one event of its own and measuring each round only after the steered VENs replanned.

  Background:
    Given I have a VTN token as "bl-client"

  Scenario: A group objective command reaches only the listed VENs
    When the fleet switches the group "ven-2" to "opportunistic"
    Then the fleet switch goes only to "ven-2"
    And within 45 seconds VEN-2 reports "opportunistic" set by "fleet"

  Scenario: The target is kept by the BFF and a stale save is refused
    Given the steering target is cleared
    When I save a steering target of 3 hours at 5 kW from the next hour
    Then the steering target has 3 hours at 5 kW
    And saving over the version before is refused with 409

  Scenario: A target started from the plan has no gap to it
    Given the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    When I start the steering target from the plan of "ven-1" for 3 hours
    Then the steering gap for "ven-1" has 3 complete hours within 1 kW of the target

  Scenario: The cockpit has the plan of the next 48 hours before any target exists
    Given the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    Then the steering gap for "ven-1" carries its plan hour by hour for 48 hours from the next full hour

  Scenario: With no target stored the cockpit offers the plan as an unsaved target, beside the tariff the VEN plans with
    Given the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    Then the steering gap for "ven-1" offers its plan as an unsaved 48-hour target
    And the fleet's assumed tariffs give "ven-1" an import price from now on

  Scenario: A capped target keeps the plan's energy below the cap as far as there is room
    Given the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    When I start the steering target from the plan of "ven-1" for 48 hours capped 1 kW below its peak
    Then no target hour is above the cap and the target holds the plan's energy, less what has no room below the cap, within 2.5 kWh

  Scenario: A flattened target holds the plan's mean in every planned hour
    Given the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    When I start the steering target flattened from the plan of "ven-1" for 48 hours
    Then every target hour the plan covers holds the same value

  Scenario: A capacity limit published as the workbench publishes it reaches the VEN declared
    Given I create a rate-system program and save its ID
    When I publish a 30 kW import limit for "ven-1" over the next hour, as the workbench does
    Then within 60 seconds the fleet signals show "ven-1" an import limit of 30 kW declared by the event

  Scenario: A tariff published to a tag reaches the VENs carrying the tag and no other
    Given I create a rate-system program and save its ID
    And "ven-1" carries the tag "bdd-feeder"
    Then tagging "ven-1" with the name "ven-2" is refused
    When I publish a tariff of 0.77 EUR/kWh to the tag "bdd-feeder" over the next 2 hours, as the workbench does
    Then the VTN gives "ven-1" that tariff event and not "ven-2"
    And within 60 seconds the fleet signals show "ven-1" that tariff and not "ven-2"

  Scenario: A repeating tariff that receivers stop early is named in the fleet signals
    Given I create a rate-system program and save its ID
    When I publish an hourly tariff that began 2001 hours ago and repeats for 9999 years, to no VEN
    Then the fleet signals say that tariff stopped repeating 2000 intervals after it began

  Scenario: A published tariff's effect shows how the targeted VEN replanned and the freedom it took
    Given I create a rate-system program and save its ID
    When I publish a tariff of 0.95 EUR/kWh for "ven-1" over the next 3 hours, as the workbench does
    Then within 120 seconds the signal's effect shows "ven-1" replanned against its plan from before
    And the signal's effect counts 3 VEN-hours touched and no envelope

  Scenario: One advisor round is published in place and measured after the VEN replanned
    Given I create a rate-system program and save its ID
    And the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    And I start the steering target from the plan of "ven-1" for 3 hours
    And I lower the steering target 5 kW below the plan
    And I publish the advisor's starting tariff of 0.30 EUR/kWh over the target for "ven-1"
    When I start the advisor on that event for "ven-1" with a threshold of 0.1 kW
    And I accept the advisor's suggestion
    Then within 300 seconds the advisor's round 1 is measured with every steered VEN replanned
    And the advisor's event on the VTN carries that round's prices
    When I undo the advisor run
    Then the advisor's event is gone from the VTN

  Scenario: A frozen advisor run pins its VEN's forecasts until it is undone, and its rounds export as CSV
    Given I create a rate-system program and save its ID
    And the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    And I start the steering target from the plan of "ven-1" for 3 hours
    And I lower the steering target 5 kW below the plan
    And I publish the advisor's starting tariff of 0.30 EUR/kWh over the target for "ven-1"
    When I start the advisor on that event for "ven-1" with a threshold of 0.1 kW, freezing its forecasts
    Then within 60 seconds the Weather page of "VEN-1" says its forecasts are pinned
    And within 60 seconds the fleet shows "ven-1" with its forecasts pinned
    When I undo the advisor run
    Then within 60 seconds the Weather page of "VEN-1" says its forecasts are live
    And the advisor run log lists the run as frozen, and its CSV has the baseline row

  Scenario: A common-limit run writes one cap on one limit event, and its undo deletes it
    Given I create a rate-system program and save its ID
    And the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    And within 120 seconds the BFF knows how far "ven-1" could go
    And I start the steering target from the plan of "ven-1" for 3 hours
    And I lower the steering target 5 kW below the plan
    And I publish the advisor's starting tariff of 0.30 EUR/kWh over the target for "ven-1"
    And I publish the starting import limit of "ven-1" over the target, at the most it could import
    When I start the advisor on those events for "ven-1" with a threshold of 0.1 kW, steering with one common limit
    And I accept the advisor's suggestion
    Then within 300 seconds the advisor's round 1 is measured with its limits and their unserved energy
    And the limit event on the VTN carries that round's limits
    When I undo the advisor run
    Then the limit event is gone from the VTN

  Scenario: A limits run holds the VEN to its share of the target with an import limit, and its undo deletes the limit
    Given I create a rate-system program and save its ID
    And the steering target is cleared
    And I wait for the fleet plan to carry the plan the VEN is working to
    And within 120 seconds the BFF knows how far "ven-1" could go
    And I start the steering target from the plan of "ven-1" for 3 hours
    And I lower the steering target 5 kW below the plan
    And I publish the advisor's starting tariff of 0.30 EUR/kWh over the target for "ven-1"
    And I publish the starting import limit of "ven-1" over the target, at the most it could import
    When I start the advisor on those events for "ven-1" with a threshold of 0.1 kW, steering with limits
    And I accept the advisor's suggestion
    Then within 300 seconds the advisor's round 1 is measured with its limits and their unserved energy
    And the limit event on the VTN carries that round's limits
    When I undo the advisor run
    Then the advisor's event is gone from the VTN
    And the limit event is gone from the VTN
