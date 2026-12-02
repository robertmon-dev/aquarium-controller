import { beforeEach, describe, expect, it, vi } from "vitest";
import { readRegistration, registerPhone, unregisterPhone } from "./registration";

const { storage, update, issue } = vi.hoisted(() => {
  vi.stubEnv("EXPO_PUBLIC_IRON_VOX_URL", "https://stack.test/");
  return {
    storage: new Map<string, string>(),
    update:
      vi.fn<
        (
          base: string,
          bearer: string,
          registration: { token: string },
          method: "PUT" | "DELETE",
        ) => Promise<void>
      >(),
    issue: vi.fn<() => Promise<{ data: string }>>(),
  };
});

vi.mock("@aquarium/api-client", () => ({ updatePushSubscription: update }));
vi.mock("react-native", () => ({ Platform: { OS: "android" } }));
vi.mock("expo-constants", () => ({
  default: { easConfig: { projectId: "project" } },
}));
vi.mock("expo-notifications", () => ({
  AndroidImportance: { HIGH: 6 },
  setNotificationChannelAsync: async () => null,
  requestPermissionsAsync: async () => ({ granted: true }),
  getExpoPushTokenAsync: issue,
}));
vi.mock("expo-secure-store", () => ({
  getItemAsync: async (key: string) => storage.get(key) ?? null,
  setItemAsync: async (key: string, value: string) => {
    storage.set(key, value);
  },
  deleteItemAsync: async (key: string) => {
    storage.delete(key);
  },
}));

const key = "iron-vox.push-token";
const stack = "https://stack.test";

const save = (record: unknown) => storage.set(key, JSON.stringify(record));
const saved = () => JSON.parse(storage.get(key)!) as unknown;
const deleted = () =>
  update.mock.calls
    .filter((call) => call[3] === "DELETE")
    .map((call) => call[2].token);

const failDeleting = (...tokens: string[]) =>
  update.mockImplementation(async (_base, _bearer, { token }, method) => {
    if (method === "DELETE" && tokens.includes(token)) throw new Error("down");
  });

beforeEach(() => {
  storage.clear();
  update.mockReset();
  update.mockResolvedValue();
  issue.mockReset();
  issue.mockResolvedValue({ data: "new" });
});

describe("registering a phone", () => {
  it("has the new token saved before the previous one is removed", async () => {
    save({ stack, token: "old" });
    let during: unknown;
    update.mockImplementation(async (_base, _bearer, _registration, method) => {
      if (method === "DELETE") during = saved();
    });

    await registerPhone("bearer");

    expect(during).toEqual({ stack, token: "new", stale: ["old"] });
    expect(saved()).toEqual({ stack, token: "new", stale: [] });
  });

  it("succeeds and remembers a token it could not remove", async () => {
    save({ stack, token: "old" });
    failDeleting("old");

    await expect(registerPhone("bearer")).resolves.toBeUndefined();

    expect(await readRegistration()).toBe("new");
    expect(saved()).toEqual({ stack, token: "new", stale: ["old"] });
  });

  it("retries stale tokens and keeps only those still failing", async () => {
    save({ stack, token: "new", stale: ["first", "second"] });
    failDeleting("second");

    await registerPhone("bearer");

    expect(deleted()).toEqual(["first", "second"]);
    expect(saved()).toEqual({ stack, token: "new", stale: ["second"] });
  });

  it("keeps the old record when the new token is refused", async () => {
    save({ stack, token: "old" });
    update.mockRejectedValue(new Error("refused"));

    await expect(registerPhone("bearer")).rejects.toThrow("refused");

    expect(saved()).toEqual({ stack, token: "old" });
  });
});

describe("unregistering a phone", () => {
  it("removes the current and every stale token", async () => {
    save({ stack, token: "current", stale: ["first", "second"] });

    await unregisterPhone("bearer");

    expect(deleted()).toEqual(["current", "first", "second"]);
    expect(storage.has(key)).toBe(false);
  });

  it("tries every token and stays registered if one fails", async () => {
    save({ stack, token: "current", stale: ["first", "second"] });
    failDeleting("first");

    await expect(unregisterPhone("bearer")).rejects.toThrow();

    expect(deleted()).toEqual(["current", "first", "second"]);
    expect(await readRegistration()).toBe("current");
  });
});

describe("an unreadable record", () => {
  it.each([
    "not json",
    "null",
    "42",
    JSON.stringify({ stack }),
    JSON.stringify({ stack, token: 5 }),
    JSON.stringify({ stack, token: "old", stale: "older" }),
  ])("reads %s as not registered and can be overwritten", async (record) => {
    storage.set(key, record);

    expect(await readRegistration()).toBeNull();
    await registerPhone("bearer");

    expect(await readRegistration()).toBe("new");
  });
});
