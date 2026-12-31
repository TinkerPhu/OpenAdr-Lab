import { ReferenceArea } from "recharts";

/** The colour of a selected time slice on every chart of the Steering page. */
export const SELECTION_FILL = "#1976d2";

/**
 * The page's selected time slices (`dayPattern.sliceRanges`) as shaded bands behind a chart's lines,
 * so the hour selected in the editor's rows is the hour shaded on the plan below it, on both days.
 */
export function selectionShading(axisId: string, ranges: { from: number; to: number }[]) {
  return ranges.map((r) => (
    <ReferenceArea
      key={`sel-${r.from}`}
      yAxisId={axisId}
      x1={r.from}
      x2={r.to}
      fill={SELECTION_FILL}
      fillOpacity={0.12}
      strokeOpacity={0}
      ifOverflow="hidden"
    />
  ));
}
