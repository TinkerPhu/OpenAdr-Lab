# Spec Delta

## Purpose

A tuning loop, run by the BFF, that brings the summed fleet plan toward the operator's target curve by
adjusting the published import and export price round by round, using the fleet itself as the model.

## ADDED Requirements

### Requirement: A round suggests per-hour price changes from the gap
Each advisor round SHALL read the gap per hour between the fleet plan and the target. It SHALL suggest a change
of import and export price for each hour with a gap: up where the plan is above the target, down where it is
below. The change SHALL stay inside the signal's range, on its step, and within a per-round limit. Hours
without a gap, and hours marked incomplete, SHALL keep their price. The suggestion SHALL be shown hour by
hour before it is published.

#### Scenario: Plan above target
- **WHEN** the plan for 18:00 is 7 kW above the target and the import price there is 0.30 EUR/kWh
- **THEN** the suggestion raises the 18:00 import and export price, and leaves hours with no gap unchanged

#### Scenario: The range is respected
- **WHEN** a suggested change would take a price above the signal's maximum
- **THEN** the suggestion stops at the maximum and marks that hour as limited

### Requirement: A round is published on acceptance or automatically
The operator SHALL be able to accept a single suggestion, or start an automatic run of N rounds (N chosen,
at most 10). Publishing SHALL update one event owned by the advisor run in place, so a run never adds more than
one event to the VTN. The event SHALL target the VENs the operator chose for the run.

#### Scenario: Accepting one suggestion
- **WHEN** the operator accepts a suggestion
- **THEN** the advisor's event on the VTN carries the suggested prices, and no other event was created or
  changed

#### Scenario: Three automatic rounds
- **WHEN** the operator starts an automatic run of 3 rounds
- **THEN** the same event is updated three times, once per round, each after the previous round was measured

### Requirement: A round is measured only after the targeted VENs replanned on it
After publishing, a round SHALL wait until every targeted VEN has adopted a plan after it saw the updated
event, or until a timeout. It SHALL then record the gap. A round that timed out SHALL record how many VENs
had replanned and be marked partial.

#### Scenario: All VENs replanned
- **WHEN** all 19 targeted VENs replan after the update
- **THEN** the round records the new gap per hour and its mean, with "19 of 19 VENs replanned"

#### Scenario: A VEN does not replan
- **WHEN** one VEN has not replanned when the timeout is reached
- **THEN** the round is recorded as partial with "18 of 19 VENs replanned", and an automatic run continues
  with the next round

### Requirement: A run stops by itself and can be stopped and undone
An automatic run SHALL stop when:
- its rounds are used up;
- the mean gap falls below the operator's threshold;
- or the mean gap has not improved for two rounds in a row.

It SHALL record which of these happened. The operator SHALL be able to stop a run at any time. The operator
SHALL also be able to undo it, which deletes the advisor's event. Undo leaves the VTN as it was before the run.

#### Scenario: Converged
- **WHEN** after round 2 the mean gap is 1.5 kW and the threshold is 2 kW
- **THEN** the run stops with "target reached" and does not publish round 3

#### Scenario: Undo
- **WHEN** the operator undoes a finished run
- **THEN** the advisor's event is deleted from the VTN and the run is shown as undone

### Requirement: Every run and round is visible and survives a reload
The BFF SHALL store each run (target, chosen VENs, settings, state) and each round (prices published, time,
replan count, gap per hour, mean gap). The page SHALL show them as a round table and the gap trend. A run
SHALL continue when no browser is open, and SHALL be resumed or closed visibly after a BFF restart.

#### Scenario: Reload during a run
- **WHEN** the operator reloads the page while round 2 of 3 is waiting for replans
- **THEN** the page shows round 1's result and round 2 as waiting, and the run continues

#### Scenario: BFF restart during a run
- **WHEN** the BFF restarts while a run is waiting
- **THEN** after the restart the run is shown as interrupted at that round, with its event still on the VTN
  and Undo available
