# docker

InfluxDB stores telemetry history. Caddy serves the web app and proxies its
read-only queries. Iron Vox observes telemetry and queues alerts in Redis with
BullMQ. One worker process delivers them by email, SMS and push.

The same stack for Kubernetes lives in [`deploy/`](../deploy/README.md).

## Make targets

From the repo root, these wrap everything below:

| target | what |
| --- | --- |
| `make stack-env` | write `docker/.env` from the example, with generated password and admin token |
| `make stack-up` | build the web client and the images, then start the stack |
| `make stack-down` | stop the stack, keeping the data volumes |
| `make stack-ps` | what the stack is doing |
| `make stack-logs` | follow the logs |
| `make stack-tokens` | list the tokens and their permissions, values masked |
| `make stack-reset CONFIRM=yes` | destroy the containers **and** the Influx data |

`make stack-up` always rebuilds `apps/web/dist` first, because the Caddy image
(`caddy/Dockerfile`) copies that directory — otherwise it would quietly ship a
stale build. Compose builds it from the same Dockerfile as the
`aquarium-web` image a release publishes.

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
| 8080 | Caddy: the web app, `/influx/*` and the Iron Vox routes listed below |

## Iron Vox

Iron Vox watches one of two sources:

- With `DEVICE_URL` empty it reads `aquarium_health.uptime_s` from InfluxDB
  every `POLL_INTERVAL_S` (30 s) and reports only missing and restored
  telemetry.
- With `DEVICE_URL=http://<controller>` it calls `GET /api/telemetry` every
  `POLL_INTERVAL_S` (10 s), signed with `DEVICE_READ_TOKEN` (the controller's
  `API_READ_TOKEN`; Compose maps it from the root `.env`) and decrypting the
  answer, stores snapshots and also raises
  the alarms below. Give the controller a fixed address, for example with a DHCP
  reservation. InfluxDB history is unaffected.

`make stack-up` refuses to start without `IRON_VOX_TOKEN`, and without
`API_READ_TOKEN` when `DEVICE_URL` is set; both come from the repo-root `.env`
or `docker/.env` (`make env-tokens` fills the root `.env`). The Iron Vox image is built
from the repository root, because it shares the `request-signing` crate with the
controller.

It raises "telemetry missing" when, for `OUTAGE_AFTER_S` (300 s), the source has
failed, InfluxDB has held no sample, or every answer has carried the same
`uptime_s`, as when the controller still serves HTTP but stopped sampling.

It raises "telemetry restored" once new samples, each with a changed
`uptime_s`, have kept arriving for `RECOVERY_AFTER_S` (120 s). A gap between
new samples longer than 60 s or two poll intervals, whichever is greater,
restarts the count, and so does an empty or failed query. `0` reports recovery
at the first sample.

Queueing runs apart from polling, so an unreachable Redis does not slow the
polls down, and the observer starts without it. Every alert is first written to
PostgreSQL and stays there as unsent until the queue accepts it, so it survives
a Redis outage and a restart of the observer. Unsent alerts are sent in order,
with one attempt per poll interval after a failure. An interruption right after
queueing may send an alert twice. Only alerts not yet written, while PostgreSQL
is down, wait in memory and are lost on restart. A restart during an outage can
queue another "telemetry missing". Errors appear in
`docker compose logs iron-vox`.

## Alarms and snapshots

These need `DEVICE_URL`.

| alarm | raised | cleared |
| --- | --- | --- |
| leak | at once, on `leak_detected` or a latched flood lockout | after `RECOVERY_AFTER_S` dry |
| water temperature | tank or sump outside `TEMP_MIN_C`..`TEMP_MAX_C` (24..29) for `ALERT_AFTER_S` (60 s); no second message while the other probe already reports the same | once no probe is left in alarm, each after `RECOVERY_AFTER_S` at least 0.3 °C inside the range |
| temperature probes | the tank probe, the sump probe or both (the 1-Wire bus) report no reading after `ALERT_AFTER_S`; probes disabled with `components.temperature` raise nothing | no message |
| CO2 pH latch | each time the latch trips | no message |
| heaters | probe divergence (both heaters), or per heater a lost probe (unless that zone's temperature probe alert already covers it), the cutoff or a failed output, after `ALERT_AFTER_S` | "working again" once that heater has had no fault for `RECOVERY_AFTER_S`; a divergence holds the message back for both |
| water circulation | a dry return pump or a silent level expander after `ALERT_AFTER_S`; a return pump held after a drain or implausible level sensors at once | no message |
| automation | a barrel fill fault or a failed CO2 valve output, at once | no message |
| controller storage | each unreadable or damaged NVS record, at once | no message |
| Debug mode | the controller enters Debug (circulation, heaters and CO2 are not controlled), at once; then a reminder with the time spent in Debug every `DEBUG_REMIND_AFTER_H` (2) hours, `0` turns the reminders off | "back in Normal mode", at once |

An alarm without a message can be raised again once it has been gone for
`RECOVERY_AFTER_S`. A disabled heater (`unavailable`) raises nothing.

While the controller is in Debug, device fault alerts (heaters, water
circulation, temperature probes, automation, storage) are held: no new alert
and no "working again" message, and the fault timing starts over when Normal
resumes. Leak, water
temperature and pH latch alerts keep working. Notifications raised in Debug are
stored with `run_mode: debug`, and the apps add "· Debug" to their titles. After
an Iron Vox restart in Debug, "entered" is sent again. InfluxDB as a source has
no run mode, so it always counts as Normal.

A probe that disappears while in alarm holds back the all-clear, not new alarms
from the other probe. Only answers with a new `uptime_s` count, and the
placeholder with `uptime_s` 0 that a booting controller serves is ignored. A
single failed poll does not restart the waits above; a gap between new samples
longer than 60 s or two poll intervals, whichever is greater, does.

Alarms are a notification layer: the controller's own interlocks act without
the stack, and nothing is sent while the stack or the network is down. An alarm
still active when the observer restarts is sent again.

The controller's answer is stored as received in the PostgreSQL table
`telemetry_snapshots` (`observed_at`, `payload jsonb`) every `SNAPSHOT_EVERY_S`
(60 s) and at once when the leak, the pH latch or the set of faults changes. Rows older than
`SNAPSHOT_KEEP_DAYS` (30) are removed hourly. Snapshots missed while the stack
is down are not recovered. For example:

```bash
docker compose exec postgres psql -U iron_vox -c \
  "select observed_at, payload->'temperature' from telemetry_snapshots order by observed_at desc limit 5"
```

## Delivery

One `worker` service delivers every channel listed in `WORKERS`, a
comma-separated list:

| channel | needs |
| --- | --- |
| `mail` | `SENDGRID_API_KEY` (Mail Send permission), `MAIL_FROM` (a verified sender), `MAIL_TO` (one recipient) |
| `sms` | `TWILIO_ACCOUNT_SID`, `TWILIO_AUTH_TOKEN`, `SMS_FROM`, `SMS_TO` |
| `push` | nothing for phones (`EXPO_ACCESS_TOKEN` if the Expo project requires it); browsers also need `VAPID_PUBLIC_KEY`, `VAPID_PRIVATE_KEY` and `VAPID_SUBJECT` (a `mailto:` address) |

Generate the VAPID keys once with `npx web-push generate-vapid-keys`. Replacing
them means pressing "Enable" under "This browser" again in every browser. Set all
three variables or none. `VAPID_PRIVATE_KEY` must be 32 bytes in unpadded
base64url.

`MAIL_CONCURRENCY`, `SMS_CONCURRENCY` and `PUSH_CONCURRENCY` set how many jobs
of a channel run at once (default 1).

Only channels with a worker are queued: with `WORKERS` empty, an alert is not
stored for later. An unknown name in `WORKERS` or an invalid number stops the
service that reads it at start. The worker also refuses to start when a listed
channel lacks a credential or the VAPID settings are invalid; one message names
every problem. A panic exits the process with code 101 and Compose restarts it.

A failed delivery is attempted up to `DELIVERY_ATTEMPTS` (12) times in total.
The delay doubles from 5 s, with random jitter over its upper half, which
spreads 12 attempts over roughly 1.4 to 2.8 hours. HTTP 4xx answers other than
408 and 429 are not retried. A completed job means the provider accepted the
message, or that the push subscription no longer exists. An interrupted attempt
may deliver twice. A message sent 2 minutes or more after its alert says how
long ago the alert was raised. Redis keeps the queues on the `mail-redis`
volume. Inspect failures with `docker compose logs worker`.

## Notification settings

Web Settings controls ten topics for each channel: telemetry missing, telemetry
restored, leak, water temperature, CO2 pH latch, heaters, water circulation,
automation faults, controller storage and Debug mode. The mobile app controls them
for phone push. Email, phone push and browser push start enabled, SMS starts
disabled. A channel without a worker is shown greyed out; browser push also
counts as unavailable while `VAPID_PUBLIC_KEY` is empty. Browser push requires
HTTPS or `localhost`.

Iron Vox reads the preferences from PostgreSQL before queueing an alert. Jobs
already queued are not affected by a later change. The preferences and push
subscriptions live on the `notification-settings` volume, and SQL migrations
are applied on startup.

Every alert is also written to the `notifications` table, whether or not a
channel delivers it, and is linked to the incident it opens, closes or belongs to, when there is one, in the `incidents` table. An
incident has a `kind`, a `severity` (`critical`, `warning` or `info`),
`started_at` and, once the condition ends, `ended_at`; temperature incidents
keep their peak. The `status` of the PostgreSQL enum `notification_status`
(`unread`, `read` or `archived`) belongs to the incident. The web page
Notifications and the mobile device screen list active and closed incidents and
mark them as read; archived incidents are hidden from the history but kept.
After a restart Iron Vox resumes the open incidents instead of alerting again.
The first start after the upgrade may send a genuine "resolved" notice for an
incident whose condition ended while Iron Vox was not running.

`GET /iron-vox/incidents?limit=50` returns `unread`, `active` (every open
incident) and `history` (closed, not archived; `limit` defaults to 100, at most
200). `PATCH /iron-vox/incidents/<id>` with `{"status":"read"}` and
`POST /iron-vox/incidents/read-all` need an `AQ1` signature, see below.

Caddy forwards those routes, `GET` and `PATCH /iron-vox/settings/notifications`,
`GET /iron-vox/push/key`, `GET /iron-vox/auth/clock` and `PUT`/`DELETE /iron-vox/push/subscriptions`.
Reads are open. Writes (`PATCH`, `POST`, `PUT`, `DELETE`) need an `AQ1`
signature made with `IRON_VOX_TOKEN`, checked against the clock at
`GET /iron-vox/auth/clock`: the same scheme as the controller's (signature
headers, `Content-Digest`, a 30 s window and single-use nonces; see
[Authentication](../README.md#authentication) in the root README), except that
the responses are not encrypted. With `IRON_VOX_TOKEN` empty, writes answer
`503`; Iron Vox no longer reads `API_TOKEN` at all. The web and mobile apps take
the token in the device settings, as "Iron Vox token", and without it their
write buttons say it is missing. `make stack-up` reads `IRON_VOX_TOKEN` from
the repo-root `.env`, and when starting Compose directly, pass it in the
environment. `make stack-up` also rebuilds the Caddy image, which carries the
Caddyfile, so that changes to it, such as the clock route, take effect. A change
looks like:

```json
{"kind":"telemetry_missing","channel":"email","enabled":false}
```

## Upgrading

- Iron Vox no longer reads `API_TOKEN`. Set `API_READ_TOKEN` (the controller's
  read key, reaching Iron Vox as `DEVICE_READ_TOKEN`) and a new
  `IRON_VOX_TOKEN` in the repo-root `.env`, reflash the controller, and enter
  the Iron Vox token in each app's device settings. Old clients get `401`.
- Add a `POSTGRES_PASSWORD` to `docker/.env` if it has none
  (`openssl rand -hex 32`).
- Replace `COMPOSE_PROFILES` with `WORKERS`, listing the same channels, for
  example `WORKERS=mail`.
- Run `make stack-up`, which removes the old worker containers. When starting
  Compose directly, add `--remove-orphans`.
- Migration `0003` converts existing preferences to one row per channel and
  topic. Rebuild the observer and the worker together: an older worker rejects
  the new alert kinds and fields, and refuses to start on a database with newer
  migrations.
- Migration `0005` adds the unsent mark. Alerts already in the history count as
  sent.
- Migration `0006` adds the four device fault topics, enabled except for SMS.
- Migration `0007` adds the `debug` topic, enabled except for SMS, and the
  `run_mode` of each notification.
- A database that already applied an earlier draft of migration `0002` must be
  dropped: remove the `notification-settings` volume. This also discards the
  preferences and push subscriptions.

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

The web app takes the org and bucket of its history queries from
`/runtime-config.js`, which Caddy answers itself from `INFLUX_ORG` and
`INFLUX_BUCKET` in its environment (`Cache-Control: no-store`). A change in
`docker/.env` needs `docker compose up -d --force-recreate caddy`, not a
rebuild. The Vite dev server serves an empty default, and the client falls
back to `home` and `aquarium`.

Caddy proxies `/influx` to `INFLUX_UPSTREAM`, `influxdb:8086` unless set; the
Kubernetes base points it at the data namespace.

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

`make stack-reset CONFIRM=yes` (or `docker compose down -v`) removes queued
notifications, notification preferences, push subscriptions, telemetry history
and the Influx setup, so the next start re-bootstraps and every Influx token has
to be recreated. To keep the data, use `make stack-down`.

## Health checks

Both services answer two probes, for Kubernetes or anything else that watches
them. Caddy does not forward them.

| service | port | `/readyz` is 200 when |
| --- | --- | --- |
| `iron-vox` | 8081 | PostgreSQL answers within 2 s |
| `worker` | 8083 | every worker listed in `WORKERS` has started |
| `iron-guard` | 8082 | the process serves; a failing backup does not change it |

`/healthz` is 200 whenever the process serves, whatever its dependencies do, so
a database outage never causes restarts. `iron-vox` listens only once it has
reached PostgreSQL, so give it a startup probe. A `worker` that loses Redis
after starting stays ready.

## Backups

`iron-guard` copies PostgreSQL (`pg_dump`) and InfluxDB (`influx backup`) into a
[restic](https://restic.net) repository, which encrypts and deduplicates them.
It is off while `RESTIC_PASSWORD` is empty. Redis is not copied: alerts it has
not taken yet are in PostgreSQL. `docker/.env` is not copied either; keep your
own safe copy of it, with its VAPID keys.

1. In `docker/.env` set `RESTIC_PASSWORD`, and `BACKUP_DIR` to an existing
   directory on a different disk than Docker, or `RESTIC_REPOSITORY` to an
   `s3:` or `b2:` repository with its keys. Keep the password somewhere else
   too: without it the backups cannot be read.
2. `make backup-init` creates the repository. The guard never does this on its
   own, so an unmounted disk makes backups fail instead of filling another one.
3. `make stack-up`. A backup is taken at once and then every `BACKUP_EVERY_H`
   (24) hours; a failed one is retried after an hour.

| command | does |
| --- | --- |
| `make backup` | one backup now |
| `make backup-list` | the stored backups |
| `make restore SNAPSHOT=<id or latest> CONFIRM=yes` | overwrites both databases |

`BACKUP_KEEP_DAILY` (7) and `BACKUP_KEEP_WEEKLY` (4) set what is kept. A backup
needs `WORK_MIN_FREE_MB` (500) free for its working files.

`GET /iron-guard/status` returns `configured`, `last_success_epoch_s`,
`last_attempt_epoch_s`, `snapshots` and `last_failure`: `space`,
`postgres_dump`, `influx_dump`, `repository`, `retention` or `null`. Details are
in `docker compose logs iron-guard`. Nothing alerts on a failing backup yet.

### Restoring on a new machine

`make restore` stops `iron-vox` and `worker`, restores PostgreSQL over the
existing tables and replaces InfluxDB, including its organisation and tokens, so
use the same `docker/.env`. It refuses while InfluxDB holds points older than an
hour: remove the `influx-data` and `influx-config` volumes first, start the
stack, and restore before an hour of new telemetry has arrived. If a restore
fails, `iron-vox` and `worker` stay stopped.

