import { useState } from "react";
import { Badge, Box, Button, IconButton, List, Popover, Typography } from "@mui/material";
import NotificationsIcon from "@mui/icons-material/Notifications";
import { Link } from "react-router-dom";
import { useNotifications } from "../api/hooks";
import { NotificationListItem } from "./NotificationListItem";

/** WP4.3 (BL-20): app-bar bell with badge + notification feed panel. */
export function NotificationsBell() {
  const { data: notifications = [] } = useNotifications();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);

  // The ring arrives oldest-first; show newest first in the panel.
  const newestFirst = [...notifications].reverse();

  return (
    <>
      <IconButton
        color="inherit"
        data-testid="notifications-bell"
        aria-label={`Notifications: ${notifications.length}`}
        onClick={(e) => setAnchor(e.currentTarget)}
      >
        <Badge badgeContent={notifications.length} color="error">
          <NotificationsIcon />
        </Badge>
      </IconButton>
      <Popover
        open={anchor !== null}
        anchorEl={anchor}
        onClose={() => setAnchor(null)}
        anchorOrigin={{ vertical: "bottom", horizontal: "right" }}
        transformOrigin={{ vertical: "top", horizontal: "right" }}
        data-testid="notifications-panel"
      >
        {newestFirst.length === 0 ? (
          <Box sx={{ p: 2 }}>
            <Typography color="text.secondary" data-testid="notifications-empty">
              No notifications
            </Typography>
          </Box>
        ) : (
          <List dense sx={{ width: 380, maxHeight: 420, overflow: "auto" }}>
            {newestFirst.map((n) => (
              <NotificationListItem key={n.id} n={n} testId={`notification-item-${n.id}`} />
            ))}
          </List>
        )}
        <Box sx={{ p: 1, textAlign: "right" }}>
          <Button
            component={Link}
            to="/notifications"
            size="small"
            data-testid="notifications-view-all"
            onClick={() => setAnchor(null)}
          >
            View all
          </Button>
        </Box>
      </Popover>
    </>
  );
}
