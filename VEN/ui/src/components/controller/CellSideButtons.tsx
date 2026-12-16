import { Box, IconButton, Tooltip } from "@mui/material";
import PushPinIcon from "@mui/icons-material/PushPin";
import PushPinOutlinedIcon from "@mui/icons-material/PushPinOutlined";
import UnfoldMoreIcon from "@mui/icons-material/UnfoldMore";
import UnfoldLessIcon from "@mui/icons-material/UnfoldLess";

interface CellSideButtonsProps {
  /** The cell's test id; the buttons are `<prefix>-pin-btn` and `<prefix>-tall-expand-btn`. */
  testIdPrefix: string;
  pinned: boolean;
  onTogglePin: () => void;
  tall: boolean;
  onToggleTall: () => void;
}

/** The right-hand column of a controller cell: pin it to the top, and expand or collapse its chart. */
export function CellSideButtons({ testIdPrefix, pinned, onTogglePin, tall, onToggleTall }: CellSideButtonsProps) {
  return (
    <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center" }}>
      <Tooltip title={pinned ? "Unpin" : "Pin to top"}>
        <IconButton size="small" data-testid={`${testIdPrefix}-pin-btn`} onClick={onTogglePin} sx={{ m: 0.5 }}>
          {pinned ? <PushPinIcon fontSize="small" /> : <PushPinOutlinedIcon fontSize="small" />}
        </IconButton>
      </Tooltip>
      <Tooltip title={tall ? "Collapse chart" : "Expand chart"}>
        <IconButton
          size="small"
          data-testid={`${testIdPrefix}-tall-expand-btn`}
          onClick={onToggleTall}
          sx={{ m: 0.5 }}
        >
          {tall ? <UnfoldLessIcon fontSize="small" /> : <UnfoldMoreIcon fontSize="small" />}
        </IconButton>
      </Tooltip>
    </Box>
  );
}
