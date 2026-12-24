# Spec Delta

## Purpose

States how far the summed fleet plan has been from the measured fleet power, by how far ahead the plan was
made, so an operator knows how far to trust the forecast they steer by.

## ADDED Requirements

### Requirement: Plan accuracy is measured from stored history by lead time
The BFF SHALL compare stored plans with measured power hour by hour, per VEN, for these lead-time bands:
- under 1 hour;
- 1–6 hours;
- 6–24 hours;
- 24–48 hours.

The lead time is the time from a plan's adoption to the hour it covers. For any chosen set of VENs it SHALL
report:
- the mean absolute error of the summed plan, in kW;
- its bias, in kW;
- the number of hours behind each figure.

Only hours in which every chosen VEN has both a plan and a measurement SHALL count. The window SHALL be the
last 30 days of stored hourly comparisons. The plans themselves are kept 7 days, so the window fills up to
30 days as comparisons accumulate.

#### Scenario: Accuracy for the whole fleet
- **WHEN** the operator asks for plan accuracy with no VEN filter
- **THEN** the BFF returns, for each lead-time band, the fleet mean absolute error and bias in kW, the hour
  count, and the window it covers

#### Scenario: A subset of VENs
- **WHEN** the chosen VENs are all except ven-1
- **THEN** the figures are computed over the sum of those VENs only

#### Scenario: Too little history
- **WHEN** a band has fewer than 24 qualifying hours
- **THEN** that band is reported as not enough history, not as zero error

### Requirement: The fleet plan shows the error band
The fleet plan chart on the Steering page SHALL draw a band of plus/minus the mean absolute error around the
plan. Each slot SHALL use the error of its own lead-time band, so the band widens further ahead. A legend
SHALL name the window and the hour count behind it. When no band has enough history, the chart SHALL say so
instead of drawing a band.

#### Scenario: The band widens with lead time
- **WHEN** the error is 2.8 kW under 1 hour and 4.3 kW at 24–48 hours
- **THEN** the band is ±2.8 kW around the next hour and ±4.3 kW around hours a day or more ahead
