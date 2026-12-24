# Spec Delta

## Purpose

One VTN UI page from which an operator sets the conditions the lab fleet plans under (prices, capacity
limits, VEN objectives) and states the total fleet curve they want, seeing the summed fleet plan and the gap
to that curve per hour.

## ADDED Requirements

### Requirement: Signals are edited and published from the Steering page
The Steering page SHALL let the operator draft import price, export price, import capacity limit and export
capacity limit, preview them against the live signals on one time axis, and publish them, with the same
validation, preview and publish rules as the Tariff page. A published event SHALL carry the payload
descriptors of every signal it contains.

#### Scenario: A capacity limit is drafted and published
- **WHEN** the operator adds an import capacity limit of 30 kW for 17:00–20:00 and publishes it
- **THEN** the VTN holds a new event with an `IMPORT_CAPACITY_LIMIT` payload of 30 in that interval,
  declared in kW in its payload descriptors, and the page shows it among the live signals

#### Scenario: An undeclared signal cannot be published
- **WHEN** a draft carries a signal type the lab's wire profile does not define
- **THEN** the page refuses to publish it and names the type

### Requirement: VEN objectives are set for one VEN, a group, or all
The Steering page SHALL let the operator command an objective for one VEN, for a ticked group of VENs, or
for all VENs, and release the command for the same choices. Each VEN SHALL show its reported objective, who
set it, and whether a command is still pending. A group command SHALL follow the fleet command's rule: all
or nothing. A listed VEN that does not accept the objective, or is unknown, refuses the command and is named.
A listed VEN that has not declared its objectives is skipped and named.

#### Scenario: A group switches objective
- **WHEN** the operator ticks ven-4, ven-5 and ven-6, chooses the objective `opportunistic` and applies it
- **THEN** exactly those three VENs receive the command, and each shows `pending` until it reports the new
  objective

#### Scenario: A VEN that does not accept the objective refuses the group command
- **WHEN** the group includes a VEN whose declared objectives do not contain the chosen one
- **THEN** no VEN is commanded, and the page shows the refusal naming that VEN

### Requirement: A target fleet curve is held and edited
The page SHALL let the operator define a target net fleet power curve (kW, positive = import) over a window
of the coming hours. It SHALL be editable by dragging on the chart and by per-hour up and down controls with
a fixed step. The curve SHALL be stored by the BFF, so a reload or another device shows the same curve, and
it SHALL be cleared only by the operator.

#### Scenario: Nudging one hour
- **WHEN** the operator presses the up control of the 18:00 hour once, with a step of 5 kW, and the target
  there was 40 kW
- **THEN** the target for 18:00–19:00 becomes 45 kW, the other hours are unchanged, and after a reload the
  page still shows 45 kW

#### Scenario: Starting from the current plan
- **WHEN** the operator creates a target with no curve yet
- **THEN** the target starts as the current fleet plan over the window, so editing starts from what the
  fleet will do

### Requirement: The gap between plan and target is shown per hour
The page SHALL draw the target curve over the fleet plan and show, for every hour of the window, the
planned mean, the target and their difference in kW, and the mean absolute gap over the window. The gap SHALL
be computed in one place (the BFF) and used by both the page and the advisor. Hours in which not every
targeted VEN has a plan SHALL be marked, not counted as zero.

#### Scenario: The gap after a replan
- **WHEN** the fleet plan for 18:00 is 52 kW and the target is 45 kW
- **THEN** the page shows a gap of +7 kW for 18:00, and the advisor reads the same +7 kW

#### Scenario: An hour past some VENs' horizon
- **WHEN** 3 of 19 targeted VENs have no plan covering 23:00
- **THEN** the 23:00 row is marked incomplete with "16 of 19 VENs" and is left out of the mean gap
