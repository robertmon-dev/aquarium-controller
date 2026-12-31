interface RuntimeConfig {
  influxOrg?: string;
  influxBucket?: string;
}

const runtime = (globalThis as { __AQUARIUM__?: RuntimeConfig }).__AQUARIUM__;

export const ORG = runtime?.influxOrg || "home";
export const BUCKET = runtime?.influxBucket || "aquarium";
