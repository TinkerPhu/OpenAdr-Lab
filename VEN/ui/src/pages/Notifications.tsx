import { useState } from "react";
import { Box, Chip, List, Stack, Typography } from "@mui/material";
import { useNotificationHistory } from "../api/hooks";
import type { UserNotificationSeverity } from "../api/types";
import { NotificationListItem } from "../components/NotificationListItem";

const SEVERITIES: UserNotificationSeverity[] = ["INFO", "WARN", "ALERT"];

/** 030: full persisted notification history with severity filter and
 * ×N rendering for deduplicated rows. The bell shows only the live ring;
 * this page serves everything the store kept. */
export function NotificationsPage() {
  const [severity, setSeverity] = useState<UserNotificationSeverity | undefined>();
  const { data: notifications = [], isLoading } = useNotificationHistory(severity);

  // The endpoint returns oldest-first; the page reads newest-first.
  const newestFirst = [...notifications].reverse();

  return (
    <Box>
      <Typography variant="h5" sx={{ mb: 2 }}>
        Notifications
      </Typography>
      <Stack direction="row" spacing={1} sx={{ mb: 2 }} aria-label="Severity filter">
        <Chip
          label="ALL"
          data-testid="severity-filter-all"
          color={severity === undefined ? "primary" : "default"}
          onClick={() => setSeverity(undefined)}
        />
        {SEVERITIES.map((s) => (
          <Chip
            key={s}
            label={s}
            data-testid={`severity-filter-${s.toLowerCase()}`}
            color={severity === s ? "primary" : "default"}
            onClick={() => setSeverity(s)}
          />
        ))}
      </Stack>
      {newestFirst.length === 0 ? (
        <Typography color="text.secondary" data-testid="notifications-history-empty">
          {isLoading ? "Loading…" : "No notifications"}
        </Typography>
      ) : (
        <List dense data-testid="notifications-history-list">
          {newestFirst.map((n) => (
            <NotificationListItem key={n.id} n={n} testId={`notification-history-item-${n.id}`} />
          ))}
        </List>
      )}
    </Box>
  );
}
