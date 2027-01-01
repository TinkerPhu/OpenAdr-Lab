import { Box, Stack, Typography } from "@mui/material";
import type { ReplanProgress } from "../api/types";
import { localHhmm } from "@lab/ui/localTime";
import { compareVenNames } from "../utils/venOrder";

/**
 * The bar of a change that has just happened, before its own progress arrives: the same VENs,
 * none of them replanned yet.
 */
export function startedOver(p: ReplanProgress): ReplanProgress {
  const all = [...(p.replannedVens ?? []).map((v) => v.venName), ...p.pending];
  return {
    ...p,
    replanned: 0,
    settled: false,
    pending: all,
    replannedVens: [],
    label: `0 of ${p.total} VENs replanned`,
  };
}

/**
 * How far the targeted VENs are through replanning on a change, as a bar of discrete steps: one
 * chip per VEN carrying its name, the VENs that have replanned filled from the left in the order
 * they finished, those still to replan empty after them in number order (ven-2 before ven-10), and
 * the count. While any chip is empty
 * the plan comparison beside it is part way there.
 */
export function ReplanChips({ progress }: { progress: ReplanProgress }) {
  const done = progress.replannedVens ?? [];
  const chips = [
    ...done.map((v) => ({ name: v.venName, done: true, title: `${v.venName}: replanned at ${localHhmm(v.adoptedAt)}` })),
    ...[...progress.pending]
      .sort(compareVenNames)
      .map((name) => ({ name, done: false, title: `${name}: not replanned yet` })),
  ];
  return (
    <Stack direction="row" spacing={1} alignItems="center" data-testid="replan-chips">
      <Typography variant="caption" color="text.secondary" sx={{ whiteSpace: "nowrap" }}>
        Replanned
      </Typography>
      <Box sx={{ display: "flex", gap: "2px", flex: 1, minWidth: 0 }}>
        {chips.map((c) => (
          <Box
            key={c.name}
            title={c.title}
            data-testid={`replan-chip-${c.name}`}
            data-done={c.done ? "true" : "false"}
            sx={{
              flex: 1,
              minWidth: 0,
              px: 0.25,
              py: 0.25,
              fontSize: "0.65rem",
              textAlign: "center",
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
              borderRadius: 0.5,
              border: 1,
              borderColor: c.done ? "success.main" : "divider",
              bgcolor: c.done ? "success.light" : "transparent",
              color: c.done ? "success.contrastText" : "text.secondary",
            }}
          >
            {c.name}
          </Box>
        ))}
      </Box>
      <Typography variant="body2" sx={{ whiteSpace: "nowrap" }} data-testid="plan-replan-progress">
        {progress.replanned} / {progress.total}
      </Typography>
    </Stack>
  );
}
