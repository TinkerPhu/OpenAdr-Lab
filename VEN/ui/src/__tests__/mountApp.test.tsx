/** How both UIs start (lab-ui mountApp, R-155). */
import { act } from "react";
import { screen } from "@testing-library/react";
import { useQueryClient } from "@tanstack/react-query";
import { useTheme } from "@mui/material";
import { describe, it, expect } from "vitest";
import { labQueryClient, labTheme, mountApp } from "@lab/ui/mountApp";

describe("labTheme", () => {
  it("labTheme_sets_the_primary_colour_and_keeps_the_shared_accent", () => {
    const theme = labTheme("#00695c");
    expect(theme.palette.primary.main).toBe("#00695c");
    expect(theme.palette.secondary.main).toBe("#ff8f00");
  });
});

describe("labQueryClient", () => {
  it("labQueryClient_retries_once_and_keeps_data_fresh_for_5_s", () => {
    const q = labQueryClient().getDefaultOptions().queries;
    expect(q?.retry).toBe(1);
    expect(q?.staleTime).toBe(5_000);
  });
});

describe("mountApp", () => {
  it("mountApp_renders_the_app_inside_the_theme_and_query_client", () => {
    function Probe() {
      const theme = useTheme();
      const client = useQueryClient();
      return <div data-testid="probe">{`${theme.palette.primary.main} ${client ? "client" : "none"}`}</div>;
    }
    const container = document.createElement("div");
    document.body.appendChild(container);
    let root: ReturnType<typeof mountApp> | undefined;
    act(() => {
      root = mountApp({ name: "TEST-UI", primaryColor: "#283593", App: Probe, container });
    });
    expect(screen.getByTestId("probe")).toHaveTextContent("#283593 client");
    act(() => root?.unmount());
    container.remove();
  });
});
