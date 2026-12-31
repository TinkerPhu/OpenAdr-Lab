import { Box, Paper, Stack, Typography } from "@mui/material";
import { useSteeringPublished } from "../api/hooks";
import type { FleetSignals, PublishedPattern } from "../api/types";
import type { SignalDraft } from "../utils/signalDraft";
import type { SignalKind } from "../utils/signalKinds";
import { localStamp } from "@lab/ui/localTime";

const W = 96;
const H = 22;

/** The pattern's first signal over its 24 h as a small line: the tile's picture. */
export function sparkPoints(draft: SignalDraft): string {
  const type = draft.types[0];
  const values = draft.intervals.map((r) => r.values[type]).filter((v): v is number => typeof v === "number");
  if (values.length === 0) return "";
  const lo = Math.min(...values);
  const span = Math.max(...values) - lo || 1;
  const n = draft.intervals.length;
  return draft.intervals
    .map((r, i) => {
      const v = r.values[type];
      return v === null || v === undefined ? null : `${((i / Math.max(n - 1, 1)) * W).toFixed(1)},${(H - ((v - lo) / span) * H).toFixed(1)}`;
    })
    .filter(Boolean)
    .join(" ");
}

/** The events in force for any VEN now: the ids of the bands that hold `nowMs`. */
export function eventsInForce(signals: FleetSignals | undefined, nowMs: number): Set<string> {
  const ids = new Set<string>();
  for (const v of signals?.vens ?? []) {
    for (const b of v.bands) {
      if (Date.parse(b.from) <= nowMs && nowMs < Date.parse(b.to) && b.eventID) ids.add(b.eventID);
    }
  }
  return ids;
}

/**
 * The thin card of the last published patterns of the editor's open tab (newest first, the BFF keeps
 * 10 per kind): one tile each, with its 24 h line, name, time and audience. A tile still in force for
 * some VEN has a green border. A click loads its draft into the editor.
 */
export function PublishedTiles({
  kind,
  signals,
  nowMs,
  onLoad,
}: {
  kind: SignalKind;
  signals?: FleetSignals;
  nowMs: number;
  onLoad: (draft: SignalDraft) => void;
}) {
  const published = useSteeringPublished(kind.id);
  const all: PublishedPattern[] = [...(published.data ?? [])].sort(
    (a, b) => Date.parse(b.publishedAt) - Date.parse(a.publishedAt),
  );
  const inForce = eventsInForce(signals, nowMs);
  return (
    <Paper sx={{ px: 1.5, py: 1 }} data-testid="steering-published-card">
      <Stack direction="row" spacing={1} alignItems="center" sx={{ overflowX: "auto" }}>
        <Typography variant="subtitle2" sx={{ mr: 1, whiteSpace: "nowrap" }}>
          Published {kind.id === "tariff" ? "tariffs" : "limits"}
        </Typography>
        {all.length === 0 && (
          <Typography variant="caption" color="text.secondary" data-testid="steering-published-none">
            Nothing published from this page yet{published.isError ? " (the BFF's store is not connected)" : ""}.
          </Typography>
        )}
        {all.map((p) => {
          const draft = p.draft as SignalDraft;
          const live = inForce.has(p.eventID);
          return (
            <Box
              key={`${p.kind}-${p.id}`}
              role="button"
              tabIndex={0}
              title={`${p.eventName ?? p.eventID}: ${p.audience}, published ${localStamp(p.publishedAt)}${live ? ", in force" : ""}. Click to load it into the editor.`}
              data-testid={`published-tile-${p.eventID}`}
              data-live={live ? "true" : "false"}
              onClick={() => onLoad(draft)}
              onKeyDown={(e) => e.key === "Enter" && onLoad(draft)}
              sx={{
                cursor: "pointer",
                flex: "0 0 auto",
                width: 128,
                p: 0.5,
                border: 2,
                borderRadius: 1,
                borderColor: live ? "success.main" : "divider",
              }}
            >
              <svg width={W} height={H} style={{ display: "block" }}>
                <polyline points={sparkPoints(draft)} fill="none" stroke={kind.colors[0]} strokeWidth={1.5} />
              </svg>
              <Typography variant="caption" component="div" noWrap>
                {p.eventName ?? p.eventID}
              </Typography>
              <Typography variant="caption" component="div" color="text.secondary" noWrap>
                {localStamp(p.publishedAt)} · {p.audience}
              </Typography>
            </Box>
          );
        })}
      </Stack>
    </Paper>
  );
}
