import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { TextField, Typography } from "@mui/material";
import { HourStrip } from "./HourStrip";
import { fillRows, pasteRows, setValue, type DraftIssue, type SignalDraft } from "../utils/signalDraft";
import type { SeriesEntries } from "../utils/signalRegistry";
import { rowsInSlices, selectModeOf as modeOf, slicesOfRows, type SelectMode, type Slices } from "../utils/dayPattern";

export type { SelectMode };

const fmt = (v: number | null) => (v === null ? "" : String(v));
function parse(text: string): number | null {
  const t = text.trim();
  if (t === "") return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

/**
 * One editable number. It keeps its own text so that "0." survives being parsed to 0 on the way to
 * the draft; the draft's value wins again as soon as it differs from the text.
 */
function ValueCell(props: {
  testId: string;
  value: number | null;
  issue?: string;
  step: number;
  onValue: (v: number | null) => void;
  onPasteBlock: (text: string) => void;
  onFocusCell: (e: MouseEvent) => void;
  onKey: (e: KeyboardEvent<HTMLInputElement>, value: number | null) => void;
}) {
  const [text, setText] = useState(fmt(props.value));
  const [seen, setSeen] = useState(props.value);
  // Adjusted during render (react.dev "you might not need an effect"): only a change of the
  // draft's value re-syncs the text, so typing "0." is not rewritten to "0" on the way through.
  if (props.value !== seen) {
    setSeen(props.value);
    if (parse(text) !== props.value) setText(fmt(props.value));
  }
  return (
    <TextField
      size="small"
      variant="standard"
      value={text}
      error={!!props.issue}
      title={props.issue}
      onChange={(e) => {
        setText(e.target.value);
        props.onValue(parse(e.target.value));
      }}
      onMouseDown={props.onFocusCell}
      onPaste={(e) => {
        const pasted = e.clipboardData.getData("text");
        // A single number pastes as typed; a block is spread over intervals and signals.
        if (/[\n\t,;]/.test(pasted.trim())) {
          e.preventDefault();
          props.onPasteBlock(pasted);
        }
      }}
      onKeyDown={(e) => props.onKey(e as KeyboardEvent<HTMLInputElement>, parse(text))}
      inputProps={{
        "data-testid": props.testId,
        "aria-invalid": props.issue ? "true" : undefined,
        inputMode: "decimal",
        step: props.step,
        style: { width: "3.5em", textAlign: "center" },
      }}
    />
  );
}

export interface PatternRowsProps {
  draft: SignalDraft;
  /** The editor's facts per signal: label, unit and the step the operator chose. */
  entries: SeriesEntries;
  issues: DraftIssue[];
  onChange: (draft: SignalDraft) => void;
  /** The page's one selection of time slices (`dayPattern`), shared with every chart. */
  selection: Slices;
  onSelect: (slices: number[], mode: SelectMode) => void;
  /** A row edited elsewhere (a drag on the chart): its column is scrolled into view. */
  revealRow?: number | null;
  idPrefix: string;
}

/**
 * The two editable rows under the editor's chart: the day's pattern once, from the interval that
 * holds now, one column per interval and one row per signal (import above export).
 *
 * Selection works as in a spreadsheet and is the page's selection of time slices: a click on a cell
 * or its time selects that column, Shift-click extends from the last one, Ctrl-click adds or
 * removes it. Enter writes the cell's value into every selected column of its row; the arrow keys
 * move to the next cell (Shift extends); Esc clears the selection. A cell with a problem is marked
 * and says why on hover, which is also what keeps Publish disabled.
 */
export function PatternRows({
  draft,
  entries,
  issues,
  onChange,
  selection,
  onSelect,
  revealRow,
  idPrefix,
}: PatternRowsProps) {
  const anchor = useRef<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const selectedRows = new Set(rowsInSlices(draft, selection));

  const cellId = (type: string, i: number) => `${idPrefix}-cell-${type}-${i}`;
  const issueAt = (row: number, t: string) =>
    issues.find((i) => i.row === row && (i.type === t || i.type === undefined))?.message;

  // Only the strip scrolls, sideways: scrollIntoView would also scroll the page, and a row is
  // revealed when a chart handle is pressed, so the chart would move under the pointer mid-drag.
  function reveal(row: number, onlyIfHidden: boolean) {
    const strip = box.current?.querySelector<HTMLElement>(`[data-testid="${idPrefix}-rows"]`);
    const col = box.current?.querySelector<HTMLElement>(`[data-testid="${idPrefix}-col-${row}"]`);
    if (!strip || !col) return;
    const s = strip.getBoundingClientRect();
    const c = col.getBoundingClientRect();
    if (onlyIfHidden && c.left >= s.left && c.right <= s.right) return;
    strip.scrollLeft += c.left + c.width / 2 - (s.left + s.width / 2);
  }

  useEffect(() => {
    if (revealRow !== null && revealRow !== undefined) reveal(revealRow, false);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reveal reads only refs and idPrefix
  }, [revealRow, idPrefix]);

  // A selection made anywhere on the page (a chart, the effect table) is brought into view; one
  // made in the rows is already visible, so the strip stays put.
  const firstSelected = selectedRows.size > 0 ? Math.min(...selectedRows) : null;
  useEffect(() => {
    if (firstSelected !== null) reveal(firstSelected, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reveal reads only refs and idPrefix
  }, [firstSelected, idPrefix]);

  function select(row: number, mode: SelectMode) {
    if (mode === "add" && anchor.current !== null) {
      const [a, b] = [Math.min(anchor.current, row), Math.max(anchor.current, row)];
      onSelect(slicesOfRows(draft, Array.from({ length: b - a + 1 }, (_, k) => a + k)), "add");
    } else {
      anchor.current = row;
      onSelect(slicesOfRows(draft, [row]), mode);
    }
  }

  function focusCell(type: string, row: number) {
    const el = box.current?.querySelector(`[data-testid="${cellId(type, row)}"]`);
    (el as HTMLInputElement | null)?.focus();
  }

  function onKey(type: string, row: number, e: KeyboardEvent<HTMLInputElement>, value: number | null) {
    const t = draft.types.indexOf(type);
    const move = (nextType: string, nextRow: number) => {
      e.preventDefault();
      focusCell(nextType, nextRow);
      if (nextRow !== row) select(nextRow, e.shiftKey ? "add" : "replace");
    };
    if (e.key === "Enter") {
      e.preventDefault();
      const rows = selectedRows.has(row) ? [...selectedRows] : [row];
      onChange(fillRows(draft, type, rows, value));
    } else if (e.key === "Escape") {
      e.preventDefault();
      anchor.current = null;
      onSelect([], "replace");
    } else if (e.key === "ArrowRight" && row < draft.intervals.length - 1) move(type, row + 1);
    else if (e.key === "ArrowLeft" && row > 0) move(type, row - 1);
    else if (e.key === "ArrowDown" && t < draft.types.length - 1) move(draft.types[t + 1], row);
    else if (e.key === "ArrowUp" && t > 0) move(draft.types[t - 1], row);
  }

  return (
    <div ref={box}>
      <HourStrip
        testId={`${idPrefix}-rows`}
        minCellWidth={56}
        columns={draft.intervals.map((r, i) => ({
          start: r.start,
          testId: `${idPrefix}-col-${i}`,
          selected: selectedRows.has(i),
          invalid: issues.some((x) => x.row === i && x.type === undefined),
          onClick: (e) => select(i, modeOf(e)),
        }))}
        rows={draft.types.map((t, col) => ({
          label: `${entries[t]?.label ?? t} (${entries[t]?.unitLabel ?? ""})`,
          cellTestId: (i) => (issueAt(i, t) ? `${idPrefix}-cell-invalid` : undefined),
          cell: (i) => (
            <ValueCell
              testId={cellId(t, i)}
              value={draft.intervals[i].values[t]}
              issue={issueAt(i, t)}
              step={entries[t]?.step ?? 0.01}
              onValue={(v) => {
                // The edited cell stays selected, as the most recently edited cells do.
                if (!selectedRows.has(i)) select(i, "replace");
                onChange(setValue(draft, i, t, v));
              }}
              onPasteBlock={(text) => onChange(pasteRows(draft, i, col, text))}
              onFocusCell={(e) => {
                if (e.shiftKey || e.ctrlKey || e.metaKey || !selectedRows.has(i)) select(i, modeOf(e));
              }}
              onKey={(e, v) => onKey(t, i, e, v)}
            />
          ),
        }))}
      />
      <Typography variant="caption" color="text.secondary">
        The day from now, one column per interval by its start in local time; it repeats every day.
        Click to select, Shift-click to extend, Ctrl-click to add; Enter fills the selection, the
        arrow keys move, Esc clears.
      </Typography>
    </div>
  );
}
