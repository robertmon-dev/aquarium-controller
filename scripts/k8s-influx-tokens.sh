#!/usr/bin/env bash
set -euo pipefail

DATA_NAMESPACE=${DATA_NAMESPACE:-aquarium-data}
APP_NAMESPACE=${APP_NAMESPACE:-aquarium}
WRITE_DESCRIPTION="aquarium firmware write"
READ_DESCRIPTION="aquarium web proxy read"

in_influx() {
  kubectl -n "$DATA_NAMESPACE" exec statefulset/influxdb -c influxdb -- "$@"
}

bucket=$(in_influx printenv DOCKER_INFLUXDB_INIT_BUCKET)
bucket_id=$(in_influx influx bucket list --name "$bucket" --json | jq -r '.[0].id // empty')
if [ -z "$bucket_id" ]; then
  echo "k8s-influx-tokens: bucket $bucket not found" >&2
  exit 1
fi

token_for() {
  in_influx influx auth list --json \
    | jq -r --arg description "$1" '[.[] | select(.description == $description)][0].token // empty'
}

ensure() {
  local description=$1 permission=$2 token
  token=$(token_for "$description")
  if [ -z "$token" ]; then
    in_influx influx auth create --description "$description" "$permission" "$bucket_id" --json >/dev/null
    token=$(token_for "$description")
  fi
  if [ -z "$token" ]; then
    echo "k8s-influx-tokens: could not create \"$description\"" >&2
    exit 1
  fi
  printf '%s' "$token"
}

write=$(ensure "$WRITE_DESCRIPTION" --write-bucket)
read=$(ensure "$READ_DESCRIPTION" --read-bucket)

kubectl create secret generic influx-scoped-tokens \
  --namespace "$APP_NAMESPACE" \
  --from-literal=write="$write" \
  --from-literal=read="$read" \
  --dry-run=client -o yaml
