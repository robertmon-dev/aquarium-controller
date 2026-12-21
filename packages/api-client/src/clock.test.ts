import { describe, expect, it } from "vitest";
import { Clocks } from "./clock";

describe("Clocks", () => {
  it("knows nothing before it learns", () => {
    expect(new Clocks(() => 0).read("http://a")).toBeNull();
  });

  it("projects the device clock forward from what it learned", () => {
    let now = 1_000;
    const clocks = new Clocks(() => now);
    expect(
      clocks.learn("http://a", { boot: "0001020304050607", now: 40 }),
    ).toEqual({
      boot: "0001020304050607",
      ts: 40,
    });
    now += 12.4;
    expect(clocks.read("http://a")).toEqual({
      boot: "0001020304050607",
      ts: 52,
    });
  });

  it("forgets an origin", () => {
    const clocks = new Clocks(() => 0);
    clocks.learn("http://a", { boot: "0001020304050607", now: 1 });
    clocks.forget("http://a");
    expect(clocks.read("http://a")).toBeNull();
  });
});
