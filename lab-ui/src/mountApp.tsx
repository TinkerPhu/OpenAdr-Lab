/**
 * How both UIs start: one theme shape, one query client policy, one render
 * tree. The two `main.tsx` files were copies that differed only in the primary
 * colour and the log prefix (R-155); those are the parameters.
 */

import React, { type ComponentType } from "react";
import ReactDOM from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createTheme, ThemeProvider, CssBaseline, type Theme } from "@mui/material";
import { debugLog } from "./debugLog";

/** Amber 800, the accent both UIs share; only the primary colour tells them apart. */
const SECONDARY_COLOR = "#ff8f00";

export function labTheme(primaryColor: string): Theme {
  return createTheme({
    palette: {
      primary: { main: primaryColor },
      secondary: { main: SECONDARY_COLOR },
    },
  });
}

/** One retry, and data counts as fresh for 5 s (the pages poll on their own intervals). */
export function labQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      queries: {
        retry: 1,
        staleTime: 5_000,
      },
    },
  });
}

type MountAppOptions = {
  /** Log prefix, e.g. "VEN-UI". */
  name: string;
  primaryColor: string;
  App: ComponentType;
  /** Where to render; the page's `#root` by default. */
  container?: HTMLElement;
};

export function mountApp({ name, primaryColor, App, container }: MountAppOptions): ReactDOM.Root {
  debugLog(`[${name}] main.tsx executing at`, new Date().toISOString());
  const root = ReactDOM.createRoot(container ?? document.getElementById("root")!);
  root.render(
    <React.StrictMode>
      <ThemeProvider theme={labTheme(primaryColor)}>
        <CssBaseline />
        <QueryClientProvider client={labQueryClient()}>
          <App />
        </QueryClientProvider>
      </ThemeProvider>
    </React.StrictMode>,
  );
  return root;
}
