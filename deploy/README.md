# deploy

Kustomize manifests for the whole stack. `base/` is what a cluster runs;
overlays add the environment: `overlays/k3d` is the throwaway cluster of the
smoke test, the homelab's overlay lives in its own repository and references
`base` at a release tag:

    resources:
      - https://github.com/robertmon-dev/aquarium-controller//deploy/base?ref=vX.Y.Z

At a release tag `base` already names that release's images
(`make release`); on `main` it names the previous release's, and `v0.0.0`
means there was none yet.

An overlay must not set a top-level `namespace:`. It would fold
`aquarium-data` and `aquarium` into one namespace and break the
`*.aquarium-data.svc` addresses and the cross-namespace policy selectors;
give generators and patches their own `namespace` instead.

## Namespaces and budgets

| namespace | service | kind | replicas | port | CPU | memory |
| --- | --- | --- | --- | --- | --- | --- |
| aquarium-data | influxdb | StatefulSet | 1 | 8086 (also `influxdb-lan`, LoadBalancer) | 500m | 512Mi |
| aquarium-data | postgres | StatefulSet | 1 | 5432 | 250m | 256Mi |
| aquarium-data | redis | StatefulSet | 1 | 6379 | 100m | 128Mi |
| aquarium | iron-vox | Deployment, Recreate | 1 | 8081 | 100m | 64Mi |
| aquarium | worker | Deployment | 2 | 8083 (health) | 100m | 64Mi |
| aquarium | iron-guard | Deployment, Recreate | 1 | 8082 | 250m | 512Mi |
| aquarium | web | Deployment | 2 | 8080 | 100m | 64Mi |

Every pod is Guaranteed: CPU and memory requests equal limits. The databases
run with PriorityClass `aquarium-data`, the apps with `aquarium-apps`, so
under pressure the apps go first. Each namespace has a ResourceQuota
`budget` of 1 CPU and 1Gi; an overlay that raises a pod's budget raises the
quota with it. Disk I/O cannot be isolated inside Kubernetes: give Influx its
own disk through a StorageClass in the overlay.

`web` and `worker` have a PodDisruptionBudget with `minAvailable: 1` and roll
one pod at a time without taking one away first. iron-vox polls the
controller and raises alerts in the same process as its API, so it runs once;
iron-guard holds a repository lock. Worker concurrency (`MAIL_CONCURRENCY`,
`SMS_CONCURRENCY`, `PUSH_CONCURRENCY`) is per pod: a channel has
replicas × concurrency deliveries in flight.

## Network policies

Both namespaces deny all ingress and egress by default. Allowed:

| from | to | port |
| --- | --- | --- |
| iron-vox, worker, iron-guard | postgres | 5432 |
| iron-vox, worker | redis | 6379 |
| web, iron-vox, iron-guard | influxdb | 8086 |
| web | iron-vox | 8081 |
| web | iron-guard | 8082 |
| every pod in `aquarium` | kube-dns | 53 |
| worker, iron-guard | public internet (not the private ranges) | 443 |

`aquarium-data` has no egress (Influx runs with
`INFLUXD_REPORTING_DISABLED=true`). The quotas reject pods without CPU and
memory requests and limits, so a debug pod in either namespace needs
`--overrides` with resources; `kubectl exec` into an existing pod is
unaffected. An overlay adds the rules that describe its platform and network:

- ingress to `influxdb` on 8086 from the firmware, as an `ipBlock` with the
  controller's address (`/32`). ServiceLB keeps the client address, so the
  rule can name the device itself; `overlays/k3d/influxdb-lan-ingress.yaml`
  is a working example that admits only the k3d host (`10.250.42.1/32`),
- ingress to `web` on 8080 from its ingress controller,
- egress from `iron-vox` to the controller (`DEVICE_URL`) on port 80,
- egress from `iron-guard` to a restic repository on the LAN (a REST server
  or a NAS), if the overlay uses one instead of a public 443 endpoint.

Redis requires a password (`REDIS_PASSWORD`); the apps build `REDIS_URL` from
it, so it must be URL safe (`openssl rand -hex 32`).

## Volumes

| claim | namespace | mounted at | size |
| --- | --- | --- | --- |
| `data-influxdb-0` | aquarium-data | `/var/lib/influxdb2` | 10Gi |
| `config-influxdb-0` | aquarium-data | `/etc/influxdb2` (CLI config with the admin token) | 64Mi |
| `data-postgres-0` | aquarium-data | `/var/lib/postgresql/data` | 5Gi |
| `data-redis-0` | aquarium-data | `/data` (AOF) | 1Gi |
| `guard-backups` | aquarium | iron-guard `/backups` (unused with a remote `RESTIC_REPOSITORY`) | 20Gi |
| `guard-work` | aquarium | iron-guard `/work` | 10Gi |

## Settings

`aquarium-settings` exists in both namespaces, generated from
`base/settings/settings.env`, which mirrors the non-secret part of
`docker/.env.example` with the same defaults, plus `WORK_MIN_FREE_MB` (empty:
iron-guard's built-in default). The name has a content hash, so
a change rolls every pod that reads it. What each setting does is described
in [`docker/README.md`](../docker/README.md). An overlay changes values per
namespace:

    configMapGenerator:
      - name: aquarium-settings
        namespace: aquarium
        behavior: merge
        literals:
          - DEVICE_URL=http://192.168.1.50

`INFLUX_ORG` and `INFLUX_BUCKET` are read in both namespaces; change them in
both.

## Secrets

The base references Secrets and creates none. Both namespaces use the name
`aquarium-secrets`.

`aquarium-data`: `INFLUX_PASSWORD`, `INFLUX_ADMIN_TOKEN`, `POSTGRES_PASSWORD`
(the first three take effect only on an empty volume), `REDIS_PASSWORD`.

`aquarium`:

| key | required | used by |
| --- | --- | --- |
| `POSTGRES_PASSWORD`, `REDIS_PASSWORD` | yes, same values as in `aquarium-data` | iron-vox, worker (Postgres also iron-guard) |
| `INFLUX_ADMIN_TOKEN` | yes, same value as in `aquarium-data` | iron-guard |
| `IRON_VOX_TOKEN` | yes | iron-vox |
| `API_READ_TOKEN` | with `DEVICE_URL` | iron-vox (as `DEVICE_READ_TOKEN`) |
| `SENDGRID_API_KEY`, `TWILIO_ACCOUNT_SID`, `TWILIO_AUTH_TOKEN`, `EXPO_ACCESS_TOKEN`, `VAPID_PRIVATE_KEY` | per channel | worker |
| `RESTIC_PASSWORD` | for backups | iron-guard |
| `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `B2_ACCOUNT_ID`, `B2_ACCOUNT_KEY` | per restic backend | iron-guard |

`influx-scoped-tokens` (`aquarium`, keys `read`, `write`) is optional; until
it exists the web's `/influx` proxy and iron-vox's Influx source have no
token. Influx generates token values itself, so they are derived from the
running cluster:

    make k8s-influx-tokens | kubectl apply -f -      # or | kubeseal
    kubectl -n aquarium rollout restart deployment/web deployment/iron-vox

The script finds the tokens by description and creates only the missing ones,
so a rerun, or a run after a restore, prints the same values. Put `write`
into the repo-root `.env` as the firmware's `INFLUX_TOKEN`, with
`INFLUX_URL=http://<node IP>:8086`.

## Checks

* `make k8s-check` renders `base` and every overlay and validates them with
  kubeconform (part of `make ci`).
* `make k8s-test` builds the three images, starts a throwaway k3d cluster,
  applies `overlays/k3d`, creates the scoped tokens, probes every route
  through Caddy and the firmware path, and checks that the policies block a
  pod outside the stack from Postgres and the web pod from Redis. It is
  heavy; run it on its own.
