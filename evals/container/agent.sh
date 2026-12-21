#!/bin/bash
# Development only: builds djehuti:shell from one commit of the djehuti
# repository next to this project, the same way its own Dockerfile does for
# the target `shell`, but with one job and without LTO, as the machine is
# shared. The checkout of djehuti is not touched.
#
#   evals/container/agent.sh <commit>
set -euo pipefail
commit=${1:?commit of djehuti}
here=$(cd "$(dirname "$0")" && pwd)
djehuti=$(cd "$here/../../.." && pwd)/djehuti
lock=/tmp/djehuti-docker.lock
mkdir "$lock" 2>/dev/null || { echo "in use: $(cat "$lock/owner" 2>/dev/null)" >&2; exit 1; }
context=$(mktemp -d)
trap 'rm -rf "$lock" "$context"' EXIT
echo "iteru evals/container agent.sh, pid $$" > "$lock/owner"
git -C "$djehuti" archive "$commit" | tar -x -C "$context"
git -C "$djehuti" rev-parse "$commit" > "$context/commit.txt"
cat > "$context/Dockerfile.evals" <<'EOF'
FROM rust:1.100-alpine AS build-shell
RUN apk add --no-cache build-base linux-headers
ENV CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_LTO=off \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY vendor ./vendor
RUN cargo build --release --locked -p djehuti-cli --bin djehuti --features proxy-tls \
 && cp target/release/djehuti /djehuti && rm -r target

FROM alpine:3.25 AS shell
RUN apk upgrade --no-cache \
 && apk add --no-cache git ca-certificates \
 && adduser -D -H -u 65532 -s /sbin/nologin agent
COPY --from=build-shell /djehuti /usr/local/bin/djehuti
COPY LICENSE-MIT LICENSE-APACHE /usr/share/licenses/djehuti/
COPY commit.txt /usr/share/djehuti-commit.txt
WORKDIR /workspace
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/djehuti"]
EOF
echo "djehuti $(cat "$context/commit.txt")"
docker build --progress plain -f "$context/Dockerfile.evals" --target shell -t djehuti:shell "$context"
