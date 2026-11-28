import { focusManager, QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";
import { watchAppFocus } from "./query-focus";

const appState = vi.hoisted(() => ({
  listeners: [] as ((state: string) => void)[],
  remove: vi.fn(),
}));

vi.mock("react-native", () => ({
  AppState: {
    addEventListener: (_event: string, listener: (state: string) => void) => {
      appState.listeners.push(listener);
      return { remove: appState.remove };
    },
  },
}));

const moveApp = (state: string) =>
  appState.listeners.forEach((listener) => listener(state));

describe("watchAppFocus", () => {
  afterEach(() => {
    focusManager.setFocused(undefined);
    appState.listeners.length = 0;
  });

  it("tells the query layer when the app leaves and returns", () => {
    watchAppFocus();

    moveApp("background");
    expect(focusManager.isFocused()).toBe(false);

    moveApp("active");
    expect(focusManager.isFocused()).toBe(true);
  });

  it("refetches a mounted query once the app is back in the foreground", async () => {
    const client = new QueryClient();
    client.mount();
    const queryFn = vi.fn(() => Promise.resolve("status"));
    const observer = new QueryObserver(client, { queryKey: ["co2"], queryFn });
    const unsubscribe = observer.subscribe(() => undefined);

    watchAppFocus();
    await vi.waitFor(() =>
      expect(client.getQueryData(["co2"])).toBe("status"),
    );
    expect(queryFn).toHaveBeenCalledTimes(1);

    moveApp("background");
    moveApp("active");

    await vi.waitFor(() => expect(queryFn).toHaveBeenCalledTimes(2));

    unsubscribe();
    client.unmount();
  });
});
