import type { ReactNode } from "react";

/** A page-specific column of a shared table (`ReportsTable`, `EventsTable`): its header and the cell it draws per row. */
export type TableColumn<R> = {
  header: string;
  align?: "right";
  cell: (row: R) => ReactNode;
};
