import { useState, type PointerEvent as ReactPointerEvent } from "react";
import type { SignalBand } from "../api/types";
import { patternIndexOfBand, snapValue } from "../utils/chartEdit";
import { setValue, type EditableSeries } from "../utils/signalDraft";
import type { SeriesEntries } from "../utils/signalRegistry";

/** What recharts hands a `<Customized>` component; only the scales and plot area are used. */
type Scale = ((v: number) => number) & { invert: (p: number) => number };
export interface ChartGeometry {
  xAxisMap: Record<string, { scale: Scale }>;
  yAxisMap: Record<string, { scale: Scale }>;
  offset: { left: number; top: number; width: number; height: number };
}

/** The geometry is injected by recharts when it renders the layer, so it is absent from the caller's props. */
export interface DraftEditLayerProps<S extends EditableSeries = EditableSeries>
  extends Partial<ChartGeometry> {
  /** The y axis the series is drawn against. */
  axisId: string;
  /** Any editable series: a signal draft, or the steering target. */
  draft: S;
  /** The entry of each column the series carries (the signal registry for a draft). */
  registry: SeriesEntries;
  /** The series as drawn: one band per drawn interval, repetitions included (for a draft, the
   *  BFF's preview). */
  bands: Pick<SignalBand, "payloadType" | "from" | "to" | "value">[];
  onChange: (draft: S) => void;
  /** The pattern row a handle was pressed on, so the page selects it and brings its cell into view. */
  onRowTouched?: (row: number, mode: "replace" | "add" | "toggle") => void;
}

/** A pointer position in the chart's own svg coordinates, which is what its scales speak. */
function svgPoint(target: Element, clientX: number, clientY: number) {
  const svg = (target as SVGElement).ownerSVGElement ?? (target as SVGSVGElement);
  const ctm = svg.getScreenCTM?.();
  if (ctm && svg.createSVGPoint) {
    const p = svg.createSVGPoint();
    p.x = clientX;
    p.y = clientY;
    const q = p.matrixTransform(ctm.inverse());
    return { x: q.x, y: q.y };
  }
  const r = svg.getBoundingClientRect();
  return { x: clientX - r.left, y: clientY - r.top };
}

const decimalsOf = (step: number) => (String(step).split(".")[1] ?? "").length;

/**
 * Pointer editing of the draft, drawn over the chart's plot area.
 *
 * Every band of the previewed draft gets a handle to drag its value. It does not edit the band it
 * sits on: it is mapped back to the row of the draft's pattern it is a drawing of
 * (`patternIndexOfBand`), so a drag on the second day of a daily tariff changes the day, and both
 * days move with it. The edit itself is `setValue`, the function the rows use. Pressing a handle
 * tells the page which row it is (`onRowTouched`), so the edited cell is the selected one.
 */
export function DraftEditLayer<S extends EditableSeries>(props: DraftEditLayerProps<S>) {
  const { xAxisMap, yAxisMap, offset, axisId, draft, registry, bands, onChange, onRowTouched } = props;
  const [active, setActive] = useState<{ id: string; label: string; x: number; y: number } | null>(
    null,
  );

  const xScale = xAxisMap && Object.values(xAxisMap)[0]?.scale;
  const yScale = yAxisMap?.[axisId]?.scale;
  if (!xScale || !yScale || !offset || draft.intervals.length === 0) return null;

  const begin = (id: string, row: number) => (e: ReactPointerEvent<SVGElement>) => {
    e.currentTarget.setPointerCapture?.(e.pointerId);
    setActive({ id, label: "", x: 0, y: 0 });
    onRowTouched?.(row, e.ctrlKey || e.metaKey ? "toggle" : e.shiftKey ? "add" : "replace");
  };
  const end = () => setActive(null);

  return (
    <g data-testid="draft-edit-layer">
      {bands.map((band, i) => {
        const entry = registry[band.payloadType];
        const fromMs = Date.parse(band.from);
        const row = patternIndexOfBand(draft, fromMs);
        if (band.value === null || !entry || !draft.types.includes(band.payloadType) || row === null) {
          return null;
        }
        const x1 = xScale(fromMs);
        const x2 = xScale(Date.parse(band.to));
        const y = yScale(band.value);
        const id = `value-${i}`;

        return (
          <g key={i}>
            <line
              data-testid={`handle-value-${i}`}
              x1={x1}
              x2={x2}
              y1={y}
              y2={y}
              stroke={active?.id === id ? "#1976d2" : "transparent"}
              strokeWidth={active?.id === id ? 3 : 14}
              style={{ cursor: "ns-resize", touchAction: "none" }}
              onPointerDown={begin(id, row)}
              onPointerMove={(e) => {
                if (active?.id !== id) return;
                const p = svgPoint(e.currentTarget, e.clientX, e.clientY);
                const next = snapValue(yScale.invert(p.y), entry);
                setActive({
                  id,
                  label: `${next.toFixed(decimalsOf(entry.step))} ${entry.unitLabel}`,
                  x: p.x,
                  y: p.y,
                });
                onChange(setValue(draft, row, band.payloadType, next));
              }}
              onPointerUp={end}
              onPointerCancel={end}
            />
          </g>
        );
      })}
      {active && active.label && (
        <text
          data-testid="drag-readout"
          x={active.x + 8}
          y={active.y - 8}
          fontSize={12}
          fill="#1976d2"
          style={{ pointerEvents: "none" }}
        >
          {active.label}
        </text>
      )}
    </g>
  );
}
