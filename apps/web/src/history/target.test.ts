afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("falls back to the stack example values", async () => {
  const { BUCKET, ORG } = await import("./target");
  expect([ORG, BUCKET]).toEqual(["home", "aquarium"]);
});

it("uses the values the server rendered", async () => {
  vi.stubGlobal("__AQUARIUM__", { influxOrg: "lab", influxBucket: "reef" });
  const { BUCKET, ORG } = await import("./target");
  expect([ORG, BUCKET]).toEqual(["lab", "reef"]);
});

it("falls back per value when one is missing or empty", async () => {
  vi.stubGlobal("__AQUARIUM__", { influxOrg: "", influxBucket: "reef" });
  const { BUCKET, ORG } = await import("./target");
  expect([ORG, BUCKET]).toEqual(["home", "reef"]);
});
