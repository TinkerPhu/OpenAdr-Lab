/**
 * A list page's title and when its data was last fetched, as every page of
 * both UIs shows it (R-155). Test ids: `<id>-heading` and `<id>-last-updated`.
 */

import type { ReactNode } from "react";
import { Typography } from "@mui/material";
import { formatDateTimeOrDash } from "./unitFormat";

type PageHeadingProps = {
  title: string;
  /** Test id prefix, e.g. "capacity-forecast". */
  id: string;
  /** React Query's `dataUpdatedAt`: epoch ms of the last fetch, 0 = never. */
  dataUpdatedAt: number;
  /** How the page refreshes, shown in brackets after the time ("auto-refresh 10s", "live"). */
  refresh?: string;
  /** What the page answers, shown under the heading. */
  children?: ReactNode;
};

export function PageHeading({ title, id, dataUpdatedAt, refresh, children }: PageHeadingProps) {
  return (
    <div>
      <Typography variant="h5" data-testid={`${id}-heading`}>
        {title}
      </Typography>
      <Typography variant="body2" color="text.secondary" data-testid={`${id}-last-updated`}>
        Last updated: {formatDateTimeOrDash(dataUpdatedAt)}
        {refresh ? ` (${refresh})` : ""}
      </Typography>
      {children}
    </div>
  );
}
