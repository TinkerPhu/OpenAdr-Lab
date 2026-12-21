import { useState } from "react";
import { IconButton, Stack } from "@mui/material";
import DeleteIcon from "@mui/icons-material/Delete";
import type { Report } from "../api/types";
import { useReports, useDeleteReport } from "../api/hooks";
import { ReportsTable } from "@lab/ui/ReportsTable";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { PageHeading } from "@lab/ui/PageHeading";

export function ReportsPage() {
  const { data: reports = [], dataUpdatedAt } = useReports();
  const deleteMut = useDeleteReport();

  const [deleteTarget, setDeleteTarget] = useState<Report | null>(null);


  function handleDeleteConfirm() {
    if (deleteTarget) {
      deleteMut.mutate(deleteTarget.id, { onSuccess: () => setDeleteTarget(null) });
    }
  }

  return (
    <Stack spacing={2}>
      <PageHeading title="Reports" id="reports" dataUpdatedAt={dataUpdatedAt} />

      <ReportsTable
        reports={reports}
        extraColumns={[{
          header: "Actions",
          align: "right",
          cell: (r) => (
            <IconButton
              size="small"
              onClick={(ev) => { ev.stopPropagation(); setDeleteTarget(r); }}
              data-testid={`delete-report-${r.id}`}
              aria-label={`Delete report ${r.reportName ?? r.id}`}
            >
              <DeleteIcon fontSize="small" />
            </IconButton>
          ),
        }]}
      />

      <ConfirmDialog
        open={!!deleteTarget}
        title="Delete Report"
        message={`Delete report "${deleteTarget?.reportName ?? deleteTarget?.id}"? This cannot be undone.`}
        onConfirm={handleDeleteConfirm}
        onCancel={() => setDeleteTarget(null)}
        loading={deleteMut.isPending}
      />
    </Stack>
  );
}
