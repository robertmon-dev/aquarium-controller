#!/usr/bin/env bash
set -euo pipefail

CLUSTER=${CLUSTER:-aquarium-smoke}
K3S_IMAGE=${K3S_IMAGE:-rancher/k3s:v1.33.6-k3s1}
DATA=aquarium-data
APPS=aquarium
PORT=${PORT:-18080}
GEN_CARGO=${GEN_CARGO:-cargo}
LAN_SUBNET=10.250.42.0/24

KUBECONFIG=$(mktemp)
export KUBECONFIG
forward=

cleanup() {
  if [ -n "$forward" ]; then kill "$forward" 2>/dev/null || true; fi
  k3d cluster delete "$CLUSTER" >/dev/null 2>&1 || true
  rm -f "$KUBECONFIG"
}
trap cleanup EXIT

fail() {
  echo "k8s-smoke: $*" >&2
  exit 1
}

if [ "${SKIP_BUILD:-}" != 1 ]; then
  make web-build GEN_CARGO="$GEN_CARGO"
  docker build -f crates/iron-vox/Dockerfile -t iron-vox:ci .
  docker build -t iron-guard:ci crates/iron-guard
  docker build -f docker/caddy/Dockerfile -t aquarium-web:ci .
fi

k3d cluster delete "$CLUSTER" >/dev/null 2>&1 || true
k3d cluster create "$CLUSTER" --image "$K3S_IMAGE" --no-lb --subnet "$LAN_SUBNET" --wait --timeout 180s \
  --k3s-arg "--disable=traefik@server:0"
k3d image import --cluster "$CLUSTER" iron-vox:ci iron-guard:ci aquarium-web:ci

kubectl apply -k deploy/overlays/k3d

wait_for() {
  local namespace=$1 kind
  shift
  for kind in "$@"; do
    kubectl -n "$namespace" rollout status "$kind" --timeout=300s
  done
}

wait_for "$DATA" statefulset/influxdb statefulset/postgres statefulset/redis
wait_for "$APPS" deployment/iron-vox deployment/worker deployment/iron-guard deployment/web

tokens=$(scripts/k8s-influx-tokens.sh)
printf '%s\n' "$tokens" | kubectl apply -f -
[ "$(scripts/k8s-influx-tokens.sh)" = "$tokens" ] || fail "a second token run printed different tokens"
echo "ok token script is idempotent"
kubectl -n "$APPS" rollout restart deployment/web deployment/iron-vox
wait_for "$APPS" deployment/web deployment/iron-vox

kubectl -n "$APPS" port-forward service/web "$PORT:8080" >/dev/null 2>&1 &
forward=$!
for _ in $(seq 30); do
  curl -fsS -o /dev/null "http://127.0.0.1:$PORT/" 2>/dev/null && break
  sleep 1
done

expect() {
  local status=$1 path=$2 actual
  shift 2
  actual=$(curl -s -o /dev/null -w '%{http_code}' "$@" "http://127.0.0.1:$PORT$path")
  [ "$actual" = "$status" ] || fail "$path answered $actual, expected $status"
  echo "ok $status $path"
}

expect 200 /
expect 200 /iron-vox/auth/clock
expect 200 /iron-guard/status
expect 204 /influx/ping
expect 200 '/influx/api/v2/query?org=home' -X POST \
  -H 'Content-Type: application/vnd.flux' \
  --data 'from(bucket: "aquarium") |> range(start: -1m)'

config=$(curl -fsS "http://127.0.0.1:$PORT/runtime-config.js")
[ "$config" = 'window.__AQUARIUM__={"influxOrg":"home","influxBucket":"aquarium"};' ] \
  || fail "unexpected runtime config: $config"
echo "ok runtime config"

node_ip=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "k3d-$CLUSTER-server-0")
lan=
for _ in $(seq 30); do
  lan=$(curl -s -o /dev/null -w '%{http_code}' "http://$node_ip:8086/ping" || true)
  [ "$lan" = 204 ] && break
  sleep 1
done
[ "$lan" = 204 ] || fail "firmware path $node_ip:8086/ping answered $lan, expected 204"
echo "ok 204 firmware path"

kubectl -n default run policy-probe --rm -i --restart=Never --image=busybox:1.36 --command -- \
  sh -c 'nc -z -w 3 kubernetes.default.svc 443 && ! nc -z -w 3 postgres.aquarium-data.svc 5432' \
  || fail "a pod outside aquarium reached postgres (or the probe itself failed)"
echo "ok default namespace cannot reach postgres"

kubectl -n "$APPS" exec deployment/web -- \
  sh -c 'nc -z -w 3 iron-vox 8081 && ! nc -z -w 3 redis.aquarium-data.svc 6379' \
  || fail "web reached redis (or the probe itself failed)"
echo "ok web cannot reach redis"
