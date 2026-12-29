import { Paper, Stack, Typography } from "@mui/material";
import { useFleetPower } from "../api/hooks";
import { SignalWorkbench } from "../components/SignalWorkbench";
import { VenPicker } from "../components/VenPicker";
import { TARIFF_KIND } from "../utils/signalKinds";
import { useSteeringScope } from "../utils/useSteeringScope";

/**
 * The tariff editor: the signal workbench for import and export price, publishing to the VENs
 * chosen above it (the whole fleet, a tag, or single VENs), the same choice as on Steering.
 */
export function TariffPage() {
  const live = useFleetPower();
  const { scope, setScope, tagged, audience } = useSteeringScope(
    (live.data?.vens ?? []).map((v) => v.venName),
  );
  return (
    <Stack spacing={2}>
      <Typography variant="h5" data-testid="tariff-heading">
        Tariff editor
      </Typography>
      <Paper sx={{ p: 2 }} data-testid="tariff-audience-card">
        <Typography variant="h6">Publish to</Typography>
        <VenPicker vens={tagged} scope={scope} onChange={setScope} />
      </Paper>
      <SignalWorkbench kind={TARIFF_KIND} audience={audience} />
    </Stack>
  );
}
