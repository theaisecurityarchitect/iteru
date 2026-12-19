# syntax=docker/dockerfile:1
#
# Development only: the five programs, built for Linux without a libc, on top
# of an agent with a shell. build.sh gathers what is needed and starts this.
# Nothing in it is secret, and no tasks or expected results are in it.
ARG AGENT=djehuti:shell

FROM rust:1.100-alpine AS programs
RUN apk add --no-cache musl-dev
ENV CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_LTO=off \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_STRIP=symbols
WORKDIR /src
# They need each other's sources, side by side.
COPY src/ ./
RUN mkdir /bin5
RUN cd iteru && cargo build --release --locked --bin iteru && mv target/release/iteru /bin5/ && rm -r target
RUN cd medu && cargo build --release --locked --bin medu && mv target/release/medu /bin5/ && rm -r target
# Some name commits of their neighbours by the place of the repository.
ARG PROJECTS=/projects
COPY git/ ${PROJECTS}/
RUN cd hieratic && cargo build --release --locked --bin hieratic && mv target/release/hieratic /bin5/ && rm -r target
RUN cd heseb && cargo build --release --locked --bin heseb && mv target/release/heseb /bin5/ && rm -r target
RUN cd kheru && cargo build --release --locked --bin kheru && mv target/release/kheru /bin5/ && rm -r target
COPY commits.txt /bin5/

# Only to see that they run where there is nothing else.
FROM alpine:3.25 AS alone
COPY --from=programs --chmod=0555 /bin5/ /usr/local/bin/
WORKDIR /workspace
USER 65532:65532

FROM ${AGENT} AS test
COPY --from=programs --chmod=0555 /bin5/ /usr/local/bin/
