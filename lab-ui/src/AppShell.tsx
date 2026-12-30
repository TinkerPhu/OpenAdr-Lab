/**
 * The frame both UIs draw around their pages (R-155): a sticky top bar with the
 * title, the UI's own controls and the refresh controls at the right, then the
 * main navigation row and the routed page. What differs between the UIs (VEN
 * selector and notifications bell, which pages exist) comes in as props.
 */

import type { ReactNode } from "react";
import { BrowserRouter, useLocation } from "react-router-dom";
import { AppBar, Box, Container, Stack, Toolbar, Typography } from "@mui/material";
import { RefreshControls } from "./RefreshControls";
import { PageErrorBoundary } from "./PageErrorBoundary";

type AppShellProps = {
  /** The bar's title, e.g. "VEN Dashboard". */
  title: string;
  /** Controls after the title (selectors, health chip, bells). */
  toolbar: ReactNode;
  /** The main navigation's links and menus. */
  nav: ReactNode;
  /** The routed pages (`<Routes>`). */
  children: ReactNode;
};

export function AppShell({ title, toolbar, nav, children }: AppShellProps) {
  return (
    <BrowserRouter>
      <AppBar position="sticky">
        <Toolbar>
          <Typography variant="h6" sx={{ mr: 2 }}>
            {title}
          </Typography>

          {toolbar}

          <Box sx={{ flex: 1 }} />

          <RefreshControls />
        </Toolbar>
      </AppBar>

      <Container sx={{ py: 3 }}>
        <Stack component="nav" direction="row" spacing={2} sx={{ mb: 2 }} aria-label="Main navigation">
          {nav}
        </Stack>

        <RoutedPage>{children}</RoutedPage>
      </Container>
    </BrowserRouter>
  );
}

/** The routed page inside its error boundary, a fresh one per path so leaving a failed page clears it. */
function RoutedPage({ children }: { children: ReactNode }) {
  const { pathname } = useLocation();
  return <PageErrorBoundary key={pathname}>{children}</PageErrorBoundary>;
}
