/**
 * Keeps a page's render error inside the page: the top bar and navigation stay,
 * and the page shows what failed with a way to retry, instead of React
 * unmounting the whole UI to a white screen. Both UIs get it through AppShell;
 * it resets on navigation (AppShell keys it by path).
 */

import { Component, type ErrorInfo, type ReactNode } from "react";
import { Alert, AlertTitle, Button } from "@mui/material";

type Props = { children: ReactNode };
type State = { error: Error | null };

export class PageErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("page render failed", error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <Alert
        severity="error"
        data-testid="page-error"
        action={
          <Button color="inherit" size="small" onClick={() => this.setState({ error: null })}>
            Retry
          </Button>
        }
      >
        <AlertTitle>This page failed to draw</AlertTitle>
        {error.message}
      </Alert>
    );
  }
}
