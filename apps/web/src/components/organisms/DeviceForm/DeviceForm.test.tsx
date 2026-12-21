import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { DeviceForm } from "./DeviceForm";

vi.mock("@aquarium/view-model", () => ({
  useDeviceProbe: () => ({
    state: { status: "idle" },
    probing: false,
    run: async () => true,
    dismiss: () => undefined,
  }),
}));

afterEach(cleanup);

function form(device: Parameters<typeof DeviceForm>[0]["device"]) {
  const onConnected = vi.fn(async () => undefined);
  render(
    <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
      <DeviceForm device={device} onConnected={onConnected} />
    </LocaleProvider>,
  );
  return onConnected;
}

it("keeps the Iron Vox token as a hidden field", async () => {
  const onConnected = form({
    host: "aquarium.local",
    port: 80,
    token: "abc",
    ironVoxToken: "ivt",
  });
  const field = screen.getByLabelText<HTMLInputElement>("Iron Vox token");
  expect(field.type).toBe("password");
  expect(field.value).toBe("ivt");
  screen.getByText(
    "Needed to change notifications. IRON_VOX_TOKEN from the stack's .env.",
  );
  fireEvent.change(field, { target: { value: " next " } });
  fireEvent.click(screen.getByRole("button", { name: "save and connect" }));
  await waitFor(() =>
    expect(onConnected).toHaveBeenCalledWith({
      host: "aquarium.local",
      port: 80,
      token: "abc",
      ironVoxToken: "next",
    }),
  );
});

it("reveals each token with its own button", () => {
  form({ host: "aquarium.local", port: 80, token: "abc", ironVoxToken: "ivt" });
  const token = screen.getByLabelText<HTMLInputElement>("token");
  const ironVox = screen.getByLabelText<HTMLInputElement>("Iron Vox token");
  fireEvent.click(screen.getByRole("button", { name: "show Iron Vox token" }));
  expect(ironVox.type).toBe("text");
  expect(token.type).toBe("password");
  screen.getByRole("button", { name: "hide Iron Vox token" });
  fireEvent.click(screen.getByRole("button", { name: "show token" }));
  expect(token.type).toBe("text");
});

it("saves no Iron Vox token when the field is empty", async () => {
  const onConnected = form({ host: "aquarium.local", port: 80, token: "abc" });
  expect(screen.getByLabelText<HTMLInputElement>("Iron Vox token").value).toBe(
    "",
  );
  fireEvent.click(screen.getByRole("button", { name: "save and connect" }));
  await waitFor(() =>
    expect(onConnected).toHaveBeenCalledWith({
      host: "aquarium.local",
      port: 80,
      token: "abc",
    }),
  );
});
