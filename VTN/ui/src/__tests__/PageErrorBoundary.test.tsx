import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { QueryClientProvider } from "@tanstack/react-query";
import { AppShell } from "@lab/ui/AppShell";
import { labQueryClient } from "@lab/ui/mountApp";

function Broken(): never {
  throw new TypeError("Cannot read properties of null (reading 'toFixed')");
}

describe("PageErrorBoundary", () => {
  it("PageErrorBoundary_keeps_the_navigation_and_names_the_error_when_a_page_fails_to_draw", () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <QueryClientProvider client={labQueryClient()}>
        <AppShell
          title="VTN"
          toolbar={null}
          nav={<a href="/steering">Steering</a>}
        >
          <Broken />
        </AppShell>
      </QueryClientProvider>,
    );
    expect(screen.getByText("Steering")).toBeTruthy();
    expect(screen.getByTestId("page-error").textContent).toContain(
      "reading 'toFixed'",
    );
    quiet.mockRestore();
  });
});
