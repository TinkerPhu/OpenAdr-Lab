import { useRef, type ReactElement } from "react";
import {
  Area,
  ComposedChart,
  Line,
  XAxis,
  YAxis,
  CartesianGrid,
  Tooltip,
  Legend,
  ResponsiveContainer,
} from "recharts";
import type { ZoneDef } from "./types";
import { renderNowLine } from "./NowLine";
import { renderZoneShading } from "./ZoneShading";
import { TOOLTIP_CONTENT_STYLE, TOOLTIP_ITEM_STYLE, TOOLTIP_LABEL_STYLE } from "./tooltipStyle";
import { CELL_CHART_HEIGHT } from "./chartLayout";
import { seriesHasData, rowAccessor, type TimestampedRow } from "./mergeSeries";
import { niceAxis, tickFormatterForStep, tightSpanDomain } from "./axisDomain";
import { useLegendToggle } from "./useLegendToggle";
import { ChartLegend } from "./ChartLegend";

export interface TimeSeriesAxisSpec {
  id: string;
  orientation?: "left" | "right";
  unit?: string;
  /** The *data* domain (from `minSpanDomain`/`tightSpanDomain`). This component snaps it
   * outward to round tick values itself via `niceAxis` — there is deliberately no `ticks`
   * prop, so no chart can render un-rounded Y labels by forgetting to pass one. */
  domain: [number, number];
  /** Cut off what lies outside `domain` instead of stretching the axis to it (a faint background
   *  line far above the series the chart is about). */
  clip?: boolean;
  /** Unit-specific label formatting (e.g. `formatPowerTick`). Omit to get the step-derived
   * default from `tickFormatterForStep`, which matches the tick spacing's own precision. */
  tickFormatter?: (v: number) => string;
  width?: number;
  /** Renders with no visible axis line/ticks — carries a series (e.g. SoC, T_tank) whose
   * value should only ever appear in the tooltip, never as its own drawn axis. */
  hidden?: boolean;
  /** Opt-in: refit the domain to only the series currently *drawn* on this axis,
   * so toggling a series off in an interactive legend rescales to what is left.
   * Without it, one outlying series flattens every other into a band a few pixels
   * tall and hiding it changes nothing, which makes the legend look broken.
   *
   * This lives here rather than in the caller because the caller cannot know:
   * legend visibility is this component's own state. `domain` stays required and
   * is the fallback for when nothing visible has a value. */
  autoScale?: boolean;
  /** Narrowest span `autoScale` will produce, in axis units — stops a flat series
   * from being rendered as amplified noise. Defaults to the width of `domain`. */
  autoScaleMinSpan?: number;
}

export interface TimeSeriesSeriesSpec {
  /** React key AND the `name` recharts reports to the tooltip/legend for this series. */
  key: string;
  /** Legend text, when the key is not what a reader should see — a fleet chart
   * needs a reserved key for its total that cannot collide with a VEN's name,
   * while the legend should still say "fleet total". Defaults to the key. */
  label?: string;
  axisId: string;
  /** Reads from the single merged `data` row passed to the chart — see mergeSeries.ts.
   * A string dataKey works for plain (non-nested) row shapes; an accessor function is
   * required when the row's values live in a nested map (`row.values?.[k]`). Never point
   * this at any array/data source other than the one `data` prop every other series here
   * also reads from — that's the whole cursor-correctness invariant this component exists
   * to enforce structurally. */
  dataKey: string | ((row: TimestampedRow) => number | null | undefined);
  color: string;
  strokeWidth?: number;
  strokeDasharray?: string;
  strokeOpacity?: number;
  type?: "stepAfter" | "monotone" | "linear";
  connectNulls?: boolean;
  /** This series' own tooltip value formatter, looked up by series identity — takes
   * precedence over the chart-level `tooltipFormatter` fallback. Declaring formatting
   * alongside the series avoids a chart-level if-chain branching on the hovered series'
   * name (see `.claude/CLAUDE.md`'s `declare-dont-branch`). */
  formatter?: (value: number) => string;
}

/** A shaded min/max range around a value, e.g. a headroom/flexibility band —
 * generic per `.claude/CLAUDE.md`'s `generic-over-bespoke` rule so any future
 * band-style chart reuses this instead of a one-off `<Area>`. */
export interface TimeSeriesBandSpec {
  key: string;
  axisId: string;
  lower: (row: TimestampedRow) => number | null | undefined;
  upper: (row: TimestampedRow) => number | null | undefined;
  color: string;
  fillOpacity?: number;
  /** This band's own tooltip value formatter, given the hovered row's [lower, upper]
   * pair — takes precedence the same way a series' own `formatter` does. Without one,
   * the tooltip falls back to a plain dash-joined pair (not `String([lo, hi])`, which
   * recharts/JS render as a bare comma-joined "lo,hi" — unreadable and, worse, easy to
   * misread as a single long number). */
  formatter?: (lower: number, upper: number) => string;
}

/** What the tooltip shows for one hovered value: the band's or series' own formatter, else the
 * chart's fallback. A value the hovered row does not have (null, as a line with gaps holds, or a
 * band with a missing edge) reads as a dash: no formatter ever sees null, so none can crash the
 * page on it. */
export function tooltipValue(
  value: unknown,
  name: string,
  series: Pick<TimeSeriesSeriesSpec, "formatter"> | undefined,
  band: Pick<TimeSeriesBandSpec, "formatter"> | undefined,
  fallback?: (value: number, name: string) => [string, string],
): [string, string] {
  const missing = (v: unknown) => typeof v !== "number" || !Number.isFinite(v);
  if (band && Array.isArray(value)) {
    const [lower, upper] = value as unknown[];
    if (missing(lower) || missing(upper)) return [NO_VALUE, name];
    const [lo, hi] = [lower as number, upper as number];
    return [band.formatter ? band.formatter(lo, hi) : `${lo} – ${hi}`, name];
  }
  if (missing(value)) return [NO_VALUE, name];
  const v = value as number;
  if (series?.formatter) return [series.formatter(v), name];
  if (fallback) return fallback(v, name);
  return [String(v), name];
}

/** The tooltip's text for a value the hovered row does not have. */
export const NO_VALUE = "–";

interface TimeSeriesChartProps {
  /** Pre-merged, timestamp-keyed rows — build with `mergeTimestampedSeries`/`locfFillKeys`
   * before passing in. This component never accepts a second, independent data array for
   * any individual series (see `TimeSeriesSeriesSpec.dataKey`'s doc comment). */
  data: TimestampedRow[];
  /** Omit both to let recharts auto-fit the X domain to the data (for charts with no
   * live "now" concept, e.g. a planned-rates viewer) instead of a fixed window. */
  tMin?: number;
  tMax?: number;
  xAxisTickFormatter: (ts: number) => string;
  xAxisTicks?: number[];
  axes: TimeSeriesAxisSpec[];
  series: TimeSeriesSeriesSpec[];
  /** Shaded min/max bands, rendered under every `series` line. */
  bands?: TimeSeriesBandSpec[];
  /** Omit to render no NOW line — only meaningful for charts with a live "now" concept. */
  nowMs?: number;
  /** Which axis the NOW line and zone shading are drawn against — any axis id works,
   * they only need one to map x-coordinates. Required whenever `nowMs` or `zones` is set. */
  referenceAxisId?: string;
  zones?: ZoneDef[];
  /** Fallback used only for series that don't declare their own `formatter`. */
  tooltipFormatter?: (value: number, name: string) => [string, string];
  /** Chart-specific overlay `<ReferenceArea>`/`<ReferenceLine>` elements (e.g.
   * AssetTimelineChart's PV curtailment shading, SiteHeadroomChart's commitment-start
   * marker) that don't fit the generic zone-shading primitive — rendered
   * after zones, before the NOW line, same stacking order every consumer used before
   * migration. */
  extraReferenceAreas?: ReactElement[];
  /** Elements painted UNDER everything — before the grid, the bands and the
   * series (e.g. a day/night wash). Recharts paints in child order, so this is
   * the only way to get a real background: `extraReferenceAreas` above renders
   * *after* the lines, which is right for an overlay and wrong for a backdrop.
   * Anything passed here must be a `<ReferenceArea>`/`<ReferenceLine>` so
   * recharts still sees a type it knows at that position. */
  backgroundAreas?: ReactElement[];
  /** Passed straight to recharts' `<XAxis interval>`. Unset keeps its default
   * `preserveEnd` thinning, which every existing caller relies on to keep a
   * dense tick array readable. Pass `0` to mean "render exactly the ticks I
   * gave you" — needed when two stacked charts must label the same instants,
   * because the default can otherwise drop different members from identical
   * arrays on plots whose widths differ by a pixel. */
  xAxisInterval?: number;
  height?: number;
  testId?: string;
  legend?: boolean;
  /** Opt-in: renders the legend with a checkbox per series, live-toggling that series'
   * visibility (and removing it from the tooltip) — see chart_diagrams.md's "Interactive
   * legend" section. Unset/false: legend is unchanged from before this capability
   * existed. Toggle state is local to this chart instance, not persisted. */
  interactiveLegend?: boolean;
  margin?: { top: number; right: number; left: number; bottom: number };
  /** Opt-in: the `ts` of the row clicked (the same row the tooltip shows). Generic, so any
   * chart can drive something off a clicked time (SiteHeadroomChart's "Move commitment
   * start" mode). Unset: no click handler is registered at all. */
  onCursorClick?: (tsMs: number) => void;
  /** Opt-in: a press and release on the plot, as the `ts` of the rows under each (equal for a
   * click), lowest first, with the modifier keys held, so a page can select a span of time
   * (the Steering page's time slices). Unset: no handler is registered. */
  onCursorRange?: (fromMs: number, toMs: number, keys: CursorKeys) => void;
}

/** The modifier keys of a cursor gesture: Shift extends a selection, Ctrl (or Cmd) toggles. */
export interface CursorKeys {
  shiftKey: boolean;
  ctrlKey: boolean;
}

/** The clicked row's `ts` from recharts' chart-level mouse state — its `activeLabel`
 * on this component's numeric time axis. */
function activeTs(state: unknown): number | null {
  const label = (state as { activeLabel?: unknown } | null | undefined)?.activeLabel;
  return typeof label === "number" ? label : null;
}

/**
 * Shared composition for every multi/single-series, time-X-axis chart in VEN/ui — see
 * docs/architecture/chart_diagrams.md for the duplication this replaces. Renders
 * purely from the declarative `axes`/`series` config plus the pre-merged `data`; holds no
 * chart-specific domain/formatting logic itself (that lives in each caller, using the
 * shared axisDomain.ts/unitFormat.ts/mergeSeries.ts primitives).
 */
export function TimeSeriesChart({
  data,
  tMin,
  tMax,
  xAxisTickFormatter,
  xAxisTicks,
  axes,
  series,
  bands,
  nowMs,
  referenceAxisId,
  zones,
  tooltipFormatter,
  extraReferenceAreas,
  backgroundAreas,
  xAxisInterval,
  height = CELL_CHART_HEIGHT,
  testId,
  legend = true,
  interactiveLegend = false,
  // The top tick label is centred on the plot's edge: room above it keeps it from being cut.
  margin = { top: 10, right: 4, left: 0, bottom: 0 },
  onCursorClick,
  onCursorRange,
}: TimeSeriesChartProps) {
  const pressedAt = useRef<number | null>(null);
  const { isHidden, toggle } = useLegendToggle();
  const visibleSeries = series.filter((s) => seriesHasData(data, s.dataKey));
  // What is actually drawn: `hide` below uses exactly this condition, so an
  // auto-scaled axis and the lines on it can never disagree about what is on
  // screen.
  const shownSeries = visibleSeries.filter((s) => !(interactiveLegend && isHidden(s.key)));

  const domainFor = (axis: TimeSeriesAxisSpec): [number, number] => {
    if (!axis.autoScale) return axis.domain;
    const values: Array<number | null | undefined> = [];
    for (const s of shownSeries) {
      if (s.axisId !== axis.id) continue;
      const read = rowAccessor(s.dataKey);
      for (const row of data) {
        const v = read(row);
        if (typeof v === "number") values.push(v);
      }
    }
    // Nothing drawn on this axis: keep the declared domain rather than collapse
    // to an arbitrary one, so unchecking every series leaves a readable frame.
    if (values.length === 0) return axis.domain;
    return tightSpanDomain(values, axis.autoScaleMinSpan ?? axis.domain[1] - axis.domain[0]);
  };

  // The single Y-axis tick rule for every chart built on this composition: each axis' data
  // domain is snapped to round tick values here, so no caller can forget it (`niceAxis`).
  const resolvedAxes = axes.map((axis) => ({
    axis,
    nice: axis.hidden ? null : niceAxis(domainFor(axis)),
  }));
  const seriesByName = new Map(visibleSeries.map((s) => [s.key, s]));
  const bandsByName = new Map((bands ?? []).map((b) => [b.key, b]));
  const resolveTooltipValue = (value: unknown, name: string): [string, string] =>
    tooltipValue(value, name, seriesByName.get(name), bandsByName.get(name), tooltipFormatter);
  return (
    <div
      data-testid={testId}
      style={{
        width: "100%",
        height,
        // A clickable chart invites a double-click out of habit, and that selects the text
        // under the cursor — here the marker label the click just placed, painted in the
        // browser's selection blue (reported from the live page as a "blue square").
        ...(onCursorClick || onCursorRange ? { userSelect: "none" as const } : {}),
      }}
    >
      <ResponsiveContainer width="100%" height="100%">
        <ComposedChart
          data={data}
          margin={margin}
          onClick={
            onCursorClick &&
            ((state: unknown) => {
              const ts = activeTs(state);
              if (ts !== null) onCursorClick(ts);
            })
          }
          onMouseDown={
            onCursorRange &&
            ((state: unknown) => {
              pressedAt.current = activeTs(state);
            })
          }
          onMouseUp={
            onCursorRange &&
            ((state: unknown, e?: { shiftKey?: boolean; ctrlKey?: boolean; metaKey?: boolean }) => {
              const from = pressedAt.current;
              const to = activeTs(state);
              pressedAt.current = null;
              if (from === null || to === null) return;
              onCursorRange(Math.min(from, to), Math.max(from, to), {
                shiftKey: !!e?.shiftKey,
                ctrlKey: !!(e?.ctrlKey || e?.metaKey),
              });
            })
          }
        >
          {backgroundAreas}
          <CartesianGrid strokeDasharray="3 3" opacity={0.3} />
          <XAxis
            dataKey="ts"
            scale="time"
            type="number"
            domain={tMin !== undefined && tMax !== undefined ? [tMin, tMax] : ["auto", "auto"]}
            allowDataOverflow
            ticks={xAxisTicks}
            interval={xAxisInterval}
            tickFormatter={xAxisTickFormatter}
            tick={{ fontSize: 10 }}
          />
          {resolvedAxes.map(({ axis, nice }) =>
            nice === null ? (
              <YAxis
                key={axis.id}
                yAxisId={axis.id}
                axisLine={false}
                tickLine={false}
                tick={false}
                width={0}
                domain={axis.domain}
              />
            ) : (
              <YAxis
                key={axis.id}
                yAxisId={axis.id}
                orientation={axis.orientation ?? "left"}
                tick={{ fontSize: 10 }}
                width={axis.width ?? 46}
                // recharts appends `unit` to every tick text, so it would double the unit a
                // declared tickFormatter already prints ("150 kWkW").
                unit={axis.tickFormatter ? undefined : axis.unit}
                tickFormatter={axis.tickFormatter ?? tickFormatterForStep(nice.step)}
                domain={nice.domain}
                ticks={nice.ticks}
                allowDataOverflow={axis.clip}
              />
            )
          )}
          <Tooltip
            contentStyle={TOOLTIP_CONTENT_STYLE}
            itemStyle={TOOLTIP_ITEM_STYLE}
            labelStyle={TOOLTIP_LABEL_STYLE}
            labelFormatter={(v) => new Date(v as number).toLocaleTimeString()}
            formatter={resolveTooltipValue}
          />
          {legend && interactiveLegend && (
            <Legend
              content={
                <ChartLegend
                  entries={visibleSeries.map((s) => ({
                    key: s.key,
                    label: s.label ?? s.key,
                    color: s.color,
                  }))}
                  isHidden={isHidden}
                  toggle={toggle}
                  interactive={true}
                />
              }
            />
          )}
          {legend && !interactiveLegend && <Legend iconSize={10} wrapperStyle={{ fontSize: 10 }} />}

          {bands?.map((b) => (
            <Area
              key={b.key}
              yAxisId={b.axisId}
              type="monotone"
              dataKey={(row: TimestampedRow) => {
                const lo = b.lower(row);
                const hi = b.upper(row);
                return lo == null || hi == null ? [null, null] : [lo, hi];
              }}
              name={b.key}
              stroke="none"
              fill={b.color}
              fillOpacity={b.fillOpacity ?? 0.15}
              isAnimationActive={false}
              connectNulls={false}
            />
          ))}

          {visibleSeries.map((s) => (
            <Line
              key={s.key}
              yAxisId={s.axisId}
              type={s.type ?? "stepAfter"}
              dataKey={s.dataKey}
              name={s.key}
              stroke={s.color}
              strokeWidth={s.strokeWidth ?? 1.5}
              strokeDasharray={s.strokeDasharray}
              strokeOpacity={s.strokeOpacity}
              dot={false}
              connectNulls={s.connectNulls ?? false}
              isAnimationActive={false}
              hide={interactiveLegend && isHidden(s.key)}
            />
          ))}

          {referenceAxisId && renderZoneShading(referenceAxisId, zones)}
          {extraReferenceAreas}
          {referenceAxisId && nowMs !== undefined && renderNowLine(referenceAxisId, nowMs)}
        </ComposedChart>
      </ResponsiveContainer>
    </div>
  );
}
