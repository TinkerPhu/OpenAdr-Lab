import { useState } from "react";
import { Button, Stack, TextField, Typography } from "@mui/material";
import { CELL_OPERATIONS, applyCellOperation, type CellOperationId } from "../utils/cellOperations";
import type { EditableSeries } from "../utils/signalDraft";
import type { SeriesEntries } from "../utils/signalRegistry";

const ALL = "*";

/**
 * The operations on the selected cells, under the value rows: Set, Add or Gain × an operand, on
 * one signal's row or on every row, for the columns the page has selected. Rendered from
 * `CELL_OPERATIONS`; a new operation is a row in that table, not a change here.
 */
export function CellOperations<S extends EditableSeries>({
  draft,
  entries,
  rows,
  onChange,
  idPrefix,
}: {
  draft: S;
  entries: SeriesEntries;
  /** The selected columns (pattern rows). */
  rows: number[];
  onChange: (draft: S) => void;
  idPrefix: string;
}) {
  const [op, setOp] = useState<CellOperationId>("add");
  const [signal, setSignal] = useState<string>(draft.types[0]);
  const [operand, setOperand] = useState(String(CELL_OPERATIONS.add.defaultOperand));
  const x = operand.trim() === "" ? NaN : Number(operand);
  const valid = Number.isFinite(x);
  const types = signal === ALL ? draft.types : draft.types.includes(signal) ? [signal] : [draft.types[0]];
  const chooseOp = (next: CellOperationId) => {
    setOp(next);
    setOperand(String(CELL_OPERATIONS[next].defaultOperand));
  };
  return (
    <Stack direction="row" spacing={1} alignItems="center" flexWrap="wrap" useFlexGap sx={{ mt: 1 }} data-testid={`${idPrefix}-ops`}>
      <Typography variant="caption" color="text.secondary" data-testid={`${idPrefix}-ops-count`} sx={{ minWidth: 140 }}>
        {rows.length === 0 ? "Select columns to change them" : `${rows.length} column${rows.length === 1 ? "" : "s"} selected`}
      </Typography>
      {draft.types.length > 1 && (
        <TextField
          select
          SelectProps={{ native: true }}
          size="small"
          label="Row"
          value={signal}
          onChange={(e) => setSignal(e.target.value)}
          inputProps={{ "data-testid": `${idPrefix}-ops-signal` }}
        >
          {draft.types.map((t) => (
            <option key={t} value={t}>
              {entries[t]?.label ?? t}
            </option>
          ))}
          <option value={ALL}>All rows</option>
        </TextField>
      )}
      <TextField
        select
        SelectProps={{ native: true }}
        size="small"
        label="Operation"
        value={op}
        onChange={(e) => chooseOp(e.target.value as CellOperationId)}
        inputProps={{ "data-testid": `${idPrefix}-ops-op` }}
      >
        {(Object.keys(CELL_OPERATIONS) as CellOperationId[]).map((k) => (
          <option key={k} value={k}>
            {CELL_OPERATIONS[k].label}
          </option>
        ))}
      </TextField>
      <TextField
        size="small"
        label={op === "gain" ? "factor" : "value"}
        value={operand}
        error={!valid}
        onChange={(e) => setOperand(e.target.value)}
        inputProps={{ "data-testid": `${idPrefix}-ops-operand`, inputMode: "decimal" }}
        sx={{ width: 100 }}
      />
      <Button
        size="small"
        variant="outlined"
        disabled={!valid || rows.length === 0}
        onClick={() => onChange(applyCellOperation(draft, types, rows, op, x, entries))}
        data-testid={`${idPrefix}-ops-apply`}
      >
        Apply
      </Button>
    </Stack>
  );
}
