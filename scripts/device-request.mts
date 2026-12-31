import { ApiError, openSealed, signedFetch } from "../packages/api-client/src/transport";
import type { Transport } from "../packages/api-client/src/transport";
import { streamTelemetry } from "../packages/api-client/src/events";
import { EVENTS_PATH } from "../packages/api-client/src/config";

const USAGE = `usage: IP=<host[:port]> API_TOKEN=<key> device-request [--status] [METHOD] [PATH] [JSON_BODY]
  DEVICE_KEY overrides API_TOKEN; --status prints only the HTTP status`;

const args = process.argv.slice(2);
if (args.includes("--help") || args.includes("-h")) {
  console.log(USAGE);
  process.exit(0);
}

const statusOnly = args[0] === "--status";
const [method = "GET", path = "/api/telemetry", body] = statusOnly
  ? args.slice(1)
  : args;
const address = process.env.IP;
const token = process.env.DEVICE_KEY ?? process.env.API_TOKEN;
if (!address || !token) {
  console.error("set IP and API_TOKEN (or DEVICE_KEY)");
  process.exit(2);
}

const colon = address.lastIndexOf(":");
const host = colon === -1 ? address : address.slice(0, colon);
const port = colon === -1 ? 80 : Number(address.slice(colon + 1));
const transport: Transport = {
  device: { host, port, token },
  fetchImpl: (input, init) => fetch(input, init),
};

const decoder = new TextDecoder();

try {
  if (path === EVENTS_PATH) {
    for await (const snapshot of streamTelemetry(transport)) {
      console.log(JSON.stringify(snapshot));
    }
  } else {
    const { response, nonce } = await signedFetch(transport, path, {
      method,
      ...(body ? { body } : {}),
    });
    const opened = await openSealed(transport, response, nonce);
    if (!opened) {
      console.error("response did not decrypt");
      process.exit(1);
    }
    if (statusOnly) {
      console.log(opened.status);
    } else {
      console.error(`HTTP ${opened.status}`);
      process.stdout.write(decoder.decode(opened.body));
      process.exit(opened.status >= 200 && opened.status < 300 ? 0 : 1);
    }
  }
} catch (error) {
  if (error instanceof ApiError && error.kind === "unauthorized") {
    if (statusOnly) {
      console.log(401);
      process.exit(0);
    }
    console.error(`401 ${error.detail ?? error.message}`.trim());
    process.exit(1);
  }
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
}
