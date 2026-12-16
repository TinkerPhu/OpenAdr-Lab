import { Chip, ListItem, ListItemText } from "@mui/material";
import type { UserNotification, UserNotificationSeverity } from "../api/types";

function severityColor(s: UserNotificationSeverity): "default" | "warning" | "error" {
  switch (s) {
    case "ALERT":
      return "error";
    case "WARN":
      return "warning";
    default:
      return "default";
  }
}

/** 030: dedup-aware secondary line — single occurrences show one timestamp,
 * deduplicated rows show first-seen and last-seen. */
function occurrenceLine(n: UserNotification): string {
  const first = new Date(n.created_at).toLocaleString();
  if (n.count <= 1) return first;
  const last = new Date(n.last_seen_at).toLocaleString();
  return `first ${first} — last ${last}`;
}

/** One notification as both the app-bar bell and the Notifications page show it: severity chip,
 * message with ×N for a deduplicated row, and when it fired. */
export function NotificationListItem({ n, testId }: { n: UserNotification; testId: string }) {
  return (
    <ListItem data-testid={testId} alignItems="flex-start">
      <Chip label={n.severity} size="small" color={severityColor(n.severity)} sx={{ mr: 1, mt: 0.5 }} />
      <ListItemText
        primary={n.count > 1 ? `${n.message} ×${n.count}` : n.message}
        secondary={occurrenceLine(n)}
      />
    </ListItem>
  );
}
