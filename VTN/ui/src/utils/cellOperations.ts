/**
 * What the editor can do to the selected cells at once: set them to a value, add a value, or
 * multiply them by a gain.
 *
 * Each operation is declared once, as data, in `CELL_OPERATIONS`; the toolbar under the value rows
 * renders from the table and `applyCellOperation` is the only way to run one. The result is snapped
 * to the signal's step and range (`snapValue`, the same rule a drag on the chart uses), so 0.2 × 1.1
 * is 0.22 and not 0.22000000000000003. An empty cell stays empty unless it is set.
 */
import { snapValue } from "./chartEdit";
import { mapRows, type EditableSeries } from "./signalDraft";
import type { SeriesEntries } from "./signalRegistry";

export interface CellOperation {
  label: string;
  /** The operand's default in the toolbar. */
  defaultOperand: number;
  /** The new value of a cell holding `old`, given the operand `x`. */
  apply: (old: number | null, x: number | null) => number | null;
}

export const CELL_OPERATIONS = {
  set: { label: "Set", defaultOperand: 0.2, apply: (_old, x) => x },
  add: { label: "Add", defaultOperand: 0.01, apply: (old, x) => (old === null || x === null ? old : old + x) },
  gain: { label: "Gain ×", defaultOperand: 1.1, apply: (old, x) => (old === null || x === null ? old : old * x) },
} satisfies Record<string, CellOperation>;

export type CellOperationId = keyof typeof CELL_OPERATIONS;

/** Runs `op` with operand `x` over `rows` of each signal in `types`, snapped per signal. */
export function applyCellOperation<S extends EditableSeries>(
  draft: S,
  types: string[],
  rows: number[],
  op: CellOperationId,
  x: number | null,
  entries: SeriesEntries,
): S {
  const operation: CellOperation = CELL_OPERATIONS[op];
  return types.reduce((d, type) => {
    const entry = entries[type];
    return mapRows(d, type, rows, (old) => {
      const v = operation.apply(old, x);
      return v === null || !entry ? v : snapValue(v, entry);
    });
  }, draft);
}
