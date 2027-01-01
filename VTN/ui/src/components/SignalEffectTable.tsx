import { Alert, Stack, Typography } from "@mui/material";
import { useSignalEffect } from "../api/hooks";
import type { PlanChange, SignalFreedom, VenSignalEffect } from "../api/types";
import { HourStrip } from "./HourStrip";
import { hourSlices, selectModeOf, type SelectMode, type Slices } from "../utils/dayPattern";
import type { CursorKeys } from "@lab/ui/TimeSeriesChart";
import { byVenName } from "../utils/venOrder";

const HOUR_MS = 3_600_000;

const MINUS = "−";
const signed = (n: number, digits = 1) => `${n < 0 ? MINUS : "+"}${Math.abs(n).toFixed(digits)}`;

/** "ev +7.0 / −7.0 kWh": what each asset planned more and less of. */
function assetMoves(e: VenSignalEffect): string {
  if (e.assets.length === 0) return "—";
  return e.assets
    .map((a) => `${a.asset} +${a.addedKwh.toFixed(1)} / ${MINUS}${a.removedKwh.toFixed(1)} kWh`)
    .join(", ");
}

/** A click or drag on a plan chart as the page's selection: the hours from the first to the last. */
export function hourRange(onSelect: (slices: number[], mode: SelectMode) => void) {
  return (fromMs: number, toMs: number, keys: CursorKeys) => onSelect(hourSlices(fromMs, toMs), selectModeOf(keys));
}

/** A change's shade: red for more import, green for less, stronger with size (full at 5 kW). */
export function changeShade(kw: number | null): string | undefined {
  if (kw === null || Math.abs(kw) < 0.05) return undefined;
  const alpha = Math.min(Math.abs(kw) / 5, 1) * 0.45 + 0.05;
  return kw > 0 ? `rgba(211, 47, 47, ${alpha.toFixed(2)})` : `rgba(46, 125, 50, ${alpha.toFixed(2)})`;
}

function FreedomLine({ f }: { f: SignalFreedom }) {
  const parts = [
    f.envelopeCutKwh !== null ? `envelope cut ${f.envelopeCutKwh.toFixed(1)} kWh` : null,
    `${f.venHoursTouched.toFixed(0)} VEN-hours touched`,
    f.extraCostEur !== null ? `extra cost ${signed(f.extraCostEur, 2)} EUR` : "extra cost unknown",
  ].filter(Boolean);
  return (
    <Typography variant="body2" data-testid="signal-effect-freedom">
      Freedom taken: {parts.join(" · ")}
    </Typography>
  );
}

/**
 * What one published signal did to each targeted VEN: whether it replanned, the energy its plan
 * moved and which assets moved it, and what the new plan costs more, at the tariffs each plan was
 * made with. "Before" is the plan the VEN had stored just before the signal (operator decision
 * 2026-12-28), so a replan the VEN would have made anyway is counted too. The numbers are the
 * BFF's (`signal_effect`); this only lays them out. Its hours share the page's selection: a click
 * on an hour selects it everywhere, and the selected hours are marked here. A click on a VEN shows
 * only that VEN on the page (`onPickVen`): the page's one plan chart is the per-VEN chart.
 */
export function SignalEffectTable({
  change,
  window,
  selection,
  onSelect,
  chosenVens = [],
  onPickVen,
}: {
  /** The published signal or objective switch whose effect the rows show. */
  change: PlanChange;
  /** The page's time window: only its hours are shown. */
  window?: { tMin: number; tMax: number };
  /** The page's selection of time slices; absent: the hours are not selectable. */
  selection?: Slices;
  onSelect?: (slices: number[], mode: SelectMode) => void;
  /** The VENs the page shows; a row is marked when the page shows only its VEN. */
  chosenVens?: string[];
  /** A click on a VEN's row: show only that VEN on the page. */
  onPickVen?: (ven: string) => void;
}) {
  const effect = useSignalEffect(change);
  // A failed refresh keeps the last table; only no table at all says it cannot be read.
  if (effect.isError && !effect.data) {
    return (
      <Alert severity="info" data-testid="signal-effect-unavailable">
        The per-VEN effect cannot be read: the plan store or the event is not available.
      </Alert>
    );
  }
  if (!effect.data) return null;
  const { freedom } = effect.data;
  // In number order (ven-2 before ven-10), as every VEN list on the page.
  const vens = byVenName(effect.data.vens, (e) => e.ven);
  const inWindow = (start: string) =>
    !window || (Date.parse(start) + HOUR_MS > window.tMin && Date.parse(start) < window.tMax);
  const hourStarts = [...new Set(vens.flatMap((e) => e.hours.map((h) => h.start)))].filter(inWindow).sort();
  return (
    <Stack spacing={1} data-testid="signal-effect">
      <FreedomLine f={freedom} />
      <HourStrip
        testId="signal-effect-matrix"
        minCellWidth={40}
        columns={hourStarts.map((start) => {
          const hour = hourSlices(Date.parse(start), Date.parse(start));
          return {
            start,
            testId: `signal-effect-hour-${start}`,
            selected: !!selection && hour.some((q) => selection.has(q)),
            onClick: onSelect
              ? (e: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }) => onSelect(hour, selectModeOf(e))
              : undefined,
          };
        })}
        rows={vens.map((e) => {
          const change = (i: number) => {
            const h = e.hours.find((x) => x.start === hourStarts[i]);
            return h ? h.afterKw - h.beforeKw : null;
          };
          return {
            label: e.ven,
            testId: `signal-effect-${e.ven}`,
            selected: chosenVens.length === 1 && chosenVens[0] === e.ven,
            onClick: onPickVen ? () => onPickVen(e.ven) : undefined,
            cell: (i: number) => {
              const d = change(i);
              return d === null ? "" : Math.abs(d) < 0.05 ? "·" : signed(d);
            },
            cellBackground: (i: number) => changeShade(change(i)),
          };
        })}
        trailing={[
          {
            header: "Replanned",
            cell: (r) => (vens[r].beforePlanId === null ? "no plan before" : vens[r].replanned ? "yes" : "not yet"),
          },
          { header: "Net kWh", cell: (r) => (vens[r].hours.length === 0 ? "—" : signed(vens[r].netChangeKwh)) },
          { header: "Extra EUR", cell: (r) => (vens[r].extraCostEur === null ? "—" : signed(vens[r].extraCostEur, 2)) },
          {
            header: "Assets moved",
            cell: (r) => <span data-testid={`signal-effect-${vens[r].ven}-assets`}>{assetMoves(vens[r])}</span>,
          },
        ]}
      />
      <Typography variant="caption" color="text.secondary">
        Per hour, the change of each VEN&apos;s planned net power in kW (after − before; red: more import,
        green: less).{onPickVen ? " Click a VEN to show only it on the page." : ""}{window ? " The totals count every compared hour since the signal, also those before the page's window." : ""}
      </Typography>
      {hourStarts.length === 0 && (
        <Typography variant="caption" color="text.secondary" data-testid="signal-effect-no-hours">
          No VEN has a compared hour yet: the hours appear once a targeted VEN has replanned.
        </Typography>
      )}
    </Stack>
  );
}
