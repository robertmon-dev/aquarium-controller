afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("falls back to the stack example values", async () => {
  const { BUCKET, ORG } = await import("./target");
  expect([ORG, BUCKET]).toEqual(["home", "aquarium"]);
});

it("uses the values the build was given", async () => {
  vi.stubGlobal("__INFLUX_ORG__", "lab");
  vi.stubGlobal("__INFLUX_BUCKET__", "reef");
  const { BUCKET, ORG } = await import("./target");
  expect([ORG, BUCKET]).toEqual(["lab", "reef"]);
});
