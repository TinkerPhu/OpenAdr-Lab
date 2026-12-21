/** The frame both UIs draw around their pages (lab-ui AppShell, R-155). */
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Route, Routes } from "react-router-dom";
import { describe, it, expect } from "vitest";
import { AppShell } from "@lab/ui/AppShell";

describe("AppShell", () => {
  it("AppShell_draws_title_toolbar_nav_and_the_routed_page", () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AppShell
          title="VEN Dashboard"
          toolbar={<span data-testid="probe-toolbar">chip</span>}
          nav={<a href="/x" data-testid="probe-nav">X</a>}
        >
          <Routes>
            <Route path="/" element={<div data-testid="probe-page">home</div>} />
          </Routes>
        </AppShell>
      </QueryClientProvider>,
    );
    const banner = screen.getByRole("banner");
    expect(within(banner).getByText("VEN Dashboard")).toBeVisible();
    expect(within(banner).getByTestId("probe-toolbar")).toBeVisible();
    expect(within(screen.getByRole("navigation", { name: "Main navigation" })).getByTestId("probe-nav")).toBeVisible();
    expect(screen.getByTestId("probe-page")).toHaveTextContent("home");
  });
});
