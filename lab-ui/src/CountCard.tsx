/**
 * A Dashboard tile that counts one kind of OpenADR object (programs, events,
 * reports, VENs) and optionally names the first few. Both Dashboards carried
 * their own copies of these tiles (R-155); the test ids derive from the title,
 * `dash-<title lowercased>-card` and `-count`, so the copies cannot drift apart.
 */

import { Grid, Paper, Stack, Typography } from "@mui/material";

/** How many names a tile lists under its count. */
const PREVIEW_COUNT = 3;

type CountCardProps<T> = {
  /** As shown to the user, plural ("Programs", "VENs"). */
  title: string;
  /** The objects counted; `undefined` while loading counts as 0. */
  items: T[] | undefined;
  /** When given, the first few objects are listed by this name, keyed by `id`. */
  nameOf?: (item: T) => string;
};

export function CountCard<T extends { id: string }>({ title, items, nameOf }: CountCardProps<T>) {
  const id = title.toLowerCase();
  return (
    <Grid item xs={12} md={3}>
      <Paper sx={{ p: 2 }} data-testid={`dash-${id}-card`}>
        <Typography variant="h6">{title}</Typography>
        <Typography variant="h4" data-testid={`dash-${id}-count`}>
          {items?.length ?? 0}
        </Typography>
        {nameOf && (
          <Stack spacing={0.5} mt={1}>
            {items?.slice(0, PREVIEW_COUNT).map((item) => (
              <Typography key={item.id} variant="body2">
                {nameOf(item)}
              </Typography>
            ))}
          </Stack>
        )}
      </Paper>
    </Grid>
  );
}
