import { Stack, Typography } from "@mui/material";
import { SignalWorkbench } from "../components/SignalWorkbench";
import { TARIFF_KIND } from "../utils/signalKinds";

/** The tariff editor: the signal workbench for import and export price. */
export function TariffPage() {
  return (
    <Stack spacing={2}>
      <Typography variant="h5" data-testid="tariff-heading">
        Tariff editor
      </Typography>
      <SignalWorkbench kind={TARIFF_KIND} />
    </Stack>
  );
}
