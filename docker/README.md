# docker

InfluxDB stores telemetry history. Caddy serves the web app and proxies its
read-only queries. Iron Vox observes telemetry and queues email alerts in
Redis with BullMQ. A separate worker delivers them through Twilio SendGrid.

## Make targets

From the repo root, these wrap everything below:

| target | what |
| --- | --- |
| `make stack-env` | write `docker/.env` from the example, with generated password and admin token |
| `make stack-up` | build the web client and Iron Vox, then start the stack |
| `make stack-down` | stop the stack, keeping the data volumes |
| `make stack-ps` | what the stack is doing |
| `make stack-logs` | follow the logs |
| `make stack-tokens` | list the tokens and their permissions, values masked |
| `make stack-reset CONFIRM=yes` | destroy the containers **and** the Influx data |

`make stack-up` always rebuilds `apps/web/dist` first, because Caddy serves that
directory — otherwise it would quietly serve a stale build.

Creating the two scoped tokens is still manual, in step 5 below: it needs the
bucket id, which only exists after the first start.

## First run

1. `make stack-env` (or `cp .env.example .env` and fill it in by hand)
2. If you filled it by hand, set `POSTGRES_PASSWORD`, `INFLUX_PASSWORD` and `INFLUX_ADMIN_TOKEN` to
   fresh secrets: `openssl rand -hex 32`
3. `make stack-up` — the empty data volume triggers Influx's setup mode,
   which consumes every `DOCKER_INFLUXDB_INIT_*` variable **once**. Changing them
   later has no effect unless the `influx-data` volume is destroyed.
4. `docker compose exec influxdb influx bucket list` — note the bucket id.
5. Create the two scoped tokens:
   - `docker compose exec influxdb influx auth create --description "aquarium firmware write" --write-bucket <ID>`
   - `docker compose exec influxdb influx auth create --description "aquarium web proxy read" --read-bucket <ID>`

   Add `--json` to either if you want to script the token out of the output.
6. Put them in `.env` as `INFLUX_WRITE_TOKEN` and `INFLUX_READ_TOKEN`.
7. `docker compose up -d --force-recreate caddy iron-vox` — Caddy reads the token at
   config-parse time, so it must be recreated, not reloaded. (`make stack-down`
   followed by `make stack-up` does the same thing.)
8. Put the firmware's values in the **repo-root** `.env`:
   `INFLUX_URL=http://<this-machine's-LAN-ip>:8086`, `INFLUX_ORG`,
   `INFLUX_BUCKET`, and `INFLUX_TOKEN=<the write token>`. Not `localhost` — the
   ESP32 resolves it on its own.

## Ports

| port | what |
| --- | --- |
| 8086 | Influx, published on the LAN because the ESP32 writes to it |
| 8080 | Caddy: the web app, plus `/influx/*` |

## Iron Vox

Iron Vox checks `aquarium_health.uptime_s` every 30 seconds. An empty
five-minute window triggers one alert. The next fresh sample triggers a
recovery message. Query failures appear in `docker compose logs iron-vox`.
The observer remembers the last observed state in memory, so a restart during
an outage can queue another alert.

The default stack collects jobs in the `iron-vox-mail` queue. To enable
delivery, set `COMPOSE_PROFILES=mail`, `SENDGRID_API_KEY` (Mail Send permission),
`MAIL_FROM` (a verified sender) and `MAIL_TO` (one recipient) in `docker/.env`.
Run `make stack-up` to start the worker. It also processes jobs queued before
delivery was enabled. Redis keeps the queue on the `mail-redis` volume.

BullMQ makes up to five delivery attempts with exponential backoff starting
at five seconds. A completed job means SendGrid accepted the message.
An interrupted attempt may result in duplicate mail. Inspect failures with
`docker compose --profile mail logs mail-worker` from the `docker` directory.

## Notification settings

Web Settings controls the two email events for the aquarium. Both start enabled.
Iron Vox reads preferences from PostgreSQL before adding each job. Changing a
preference applies to future events. Jobs already accepted by BullMQ keep their
payload. The observer applies SQL migrations on startup.

For an existing installation, add a fresh `POSTGRES_PASSWORD` to `docker/.env`
before the first upgrade (generate one with `openssl rand -hex 32`). A fresh
`make stack-env` generates it. The database uses the `notification-settings`
volume. `make stack-up` also reads the device's `API_TOKEN` from the root
`.env`. When starting Compose directly, pass the same token in the environment.

Caddy forwards `GET` and `PATCH /iron-vox/settings/notifications` to Iron Vox.
GET returns the current preferences. PATCH requires the device bearer token
and changes one event for one channel. For example:

```json
{"kind":"telemetry_missing","channel":"email","enabled":false}
```

## What the Influx proxy allows

Only `POST /influx/api/v2/query` and `GET /influx/ping`. Everything else under
`/influx/*` is 404. The injected token is read-only on one bucket, so the proxy
cannot be used to write, delete, or administer anything.

Anyone who can reach port 8080 on the LAN can read the history. There is no user
authentication, by design, for a home network.

## Three tokens, three jobs

| token | holder | permissions |
| --- | --- | --- |
| admin | local CLI only | everything |
| write | firmware, via repo-root `.env` | write to the bucket |
| read | Caddy and Iron Vox, via `docker/.env` | read the bucket |

Verify the scoping with `docker compose exec influxdb influx auth list`: each
scoped token must show exactly **one** permission. A token that cannot read a
bucket gets `404 could not find bucket`, not `401` — Influx does not reveal the
existence of buckets you may not read.

## Querying

The browser talks to `/influx/api/v2/query` on the same origin, so it sends no
credentials. Ask for annotations explicitly, with a JSON body rather than
`application/vnd.flux`, or the response carries no column types:

```bash
curl -sS -X POST "http://localhost:8080/influx/api/v2/query?org=home" \
  -H "Content-Type: application/json" \
  -H "Accept: application/csv" \
  --data '{"query":"from(bucket:\"aquarium\") |> range(start:-1h)","dialect":{"annotations":["datatype","group","default"]}}'
```

Responses are CRLF-terminated.

## Resetting

`make stack-reset CONFIRM=yes` (or `docker compose down -v`) removes queued emails, notification preferences, telemetry history
and the Influx setup, so the next start re-bootstraps and every token has to
be recreated. To keep the data, use `make stack-down`.
