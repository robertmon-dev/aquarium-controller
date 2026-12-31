import type { Transport } from "@aquarium/api-client";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiDocs } from "./ApiDocs";

const view = vi.hoisted(() => ({
  broken: false,
  transports: [] as (Transport | null)[],
}));

vi.mock("./SwaggerView", () => ({
  default: ({ transport }: { transport: Transport | null }) => {
    if (view.broken) throw new Error("chunk failed");
    view.transports.push(transport);
    return <div data-testid="swagger" />;
  },
}));

function renderDocs(transport: Transport | null) {
  render(
    <MemoryRouter>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <ApiDocs transport={transport} />
      </LocaleProvider>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  view.broken = false;
  view.transports = [];
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("ApiDocs", () => {
  it("shows the docs without a device and points at the settings", async () => {
    renderDocs(null);

    expect(await screen.findByTestId("swagger")).toBeTruthy();
    expect(screen.getByText(/requests are disabled/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "open settings" })).toBeTruthy();
    expect(view.transports.at(-1)).toBeNull();
  });

  it("hands the configured transport to swagger ui without the notice", async () => {
    const transport = {
      device: { host: "10.0.0.2", port: 80, token: "tok" },
      fetchImpl: vi.fn(),
    };
    renderDocs(transport);

    await screen.findByTestId("swagger");
    expect(screen.queryByText(/requests are disabled/)).toBeNull();
    expect(view.transports.at(-1)).toBe(transport);
  });

  it("offers a retry when swagger ui fails to load", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    view.broken = true;
    renderDocs(null);

    const retry = await screen.findByRole("button", { name: "try again" });
    expect(screen.getByText("the api docs failed to load.")).toBeTruthy();

    view.broken = false;
    fireEvent.click(retry);

    expect(await screen.findByTestId("swagger")).toBeTruthy();
  });
});
