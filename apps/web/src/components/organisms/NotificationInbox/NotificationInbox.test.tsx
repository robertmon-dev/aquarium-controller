import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { NotificationInbox } from "./NotificationInbox";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("marks an unread alert as read", async () => {
  let status = "unread";
  const fetchImpl = vi.fn<typeof fetch>(async (_url, init) => {
    if (init?.method === "PATCH") status = "read";
    const entry = { id: 3, created_at_epoch_s: 1_750_000_000, kind: "leak_detected", celsius: null, status };
    return Response.json(init?.method ? entry : { unread: status === "unread" ? 1 : 0, items: [entry] });
  });
  vi.stubGlobal("fetch", fetchImpl);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <NotificationInbox token="token" />
      </LocaleProvider>
    </QueryClientProvider>,
  );
  await screen.findByText("Leak detected");
  fireEvent.click(screen.getByRole("button", { name: "Mark as read" }));
  await screen.findByText(/· read$/);
  expect(screen.queryByRole("button", { name: "Mark as read" })).toBeNull();
  const write = fetchImpl.mock.calls.find(([, init]) => init?.method === "PATCH");
  expect(write?.[0]).toBe("/iron-vox/notifications/3");
});
