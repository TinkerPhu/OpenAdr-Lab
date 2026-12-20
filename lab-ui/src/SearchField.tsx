/**
 * The search box over a list page's table: one labelled text field, wired to
 * the page's query. Every list page in both UIs (events, programs, reports,
 * VENs) had its own copy; the test id and the accessible name derive from the
 * one noun so the copies cannot drift apart.
 */

import { TextField } from "@mui/material";

type SearchFieldProps = {
  value: string;
  onChange: (query: string) => void;
  /** What the page lists, plural as shown to the user ("events", "VENs"). Test id: `<noun lowercased>-search`. */
  noun: string;
};

export function SearchField({ value, onChange, noun }: SearchFieldProps) {
  return (
    <TextField
      label="Search"
      value={value}
      onChange={(e) => onChange(e.target.value)}
      size="small"
      fullWidth
      inputProps={{
        "data-testid": `${noun.toLowerCase()}-search`,
        "aria-label": `Search ${noun}`,
      }}
    />
  );
}
