#!/bin/bash
# Development only: starts or stops djehuti's proxy, the only way out of the
# network the tasks run in. The key is read from the keychain into a file
# that only the proxy sees, never onto a command line or into a log.
#
#   evals/container/egress.sh up | down
set -euo pipefail
secrets=$HOME/.cache/iteru-evals/secret
case ${1:?up or down} in
up)
  docker network inspect evals-net >/dev/null 2>&1 || docker network create --internal evals-net >/dev/null
  mkdir -p "$secrets"
  chmod 700 "$secrets"
  ( umask 077
    { printf 'Bearer '; security find-generic-password -s ki-gateway-api-key -w; } > "$secrets/key" )
  # The proxy runs as 65532 and has to read it.
  chmod 644 "$secrets/key"
  docker run -d --name evals-egress --network bridge --read-only --cap-drop ALL \
    --security-opt no-new-privileges:true \
    -v "$secrets/key:/run/secrets/key:ro" djehuti:shell proxy --allow-private --quiet \
    --route qwen=http://192.168.178.197:8000/v1 \
    --route-header 'qwen:Authorization=@/run/secrets/key' >/dev/null
  docker network connect evals-net evals-egress
  echo up ;;
down)
  docker rm -f evals-egress >/dev/null 2>&1 || true
  docker network rm evals-net >/dev/null 2>&1 || true
  rm -rf "$secrets"
  echo down ;;
esac
