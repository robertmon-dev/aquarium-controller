import type { Transport } from "@aquarium/api-client";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Co2SettingsPanel } from "./Co2SettingsPanel";

describe("Co2SettingsPanel in Debug mode", () => {
  it("shows the notice and never asks the device for CO2 settings", async () => {
    const fetchImpl = vi.fn<Transport["fetchImpl"]>(() =>
      Promise.resolve(new Response("", { status: 404 })),
    );
    const transport: Transport = {
      device: { host: "10.0.0.2", port: 80, token: "tok" },
      fetchImpl,
    };
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });

    render(
      <QueryClientProvider client={client}>
        <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
          <Co2SettingsPanel transport={transport} locked />
        </LocaleProvider>
      </QueryClientProvider>,
    );

    expect(
      await screen.findByText("unavailable in Debug mode; use the Debug screen"),
    ).toBeTruthy();
    expect(screen.getByText("CO2")).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
    expect(fetchImpl).not.toHaveBeenCalled();
  });
});
