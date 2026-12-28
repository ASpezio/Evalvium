# syntax=docker/dockerfile:1
# Keep the development tools pinned and out of end-user packages. Both bases are
# official multi-arch images; refreshing digests is an explicit reviewed change.
FROM node:22.24.0-bookworm-slim@sha256:c88745c2d38bc82ba20d2bdfdb18423b1d2b8968dbcfc6dbae140044ed14b31e AS node
FROM rust:1.100.1-bookworm@sha256:ee8a3230f0354f37138a93947f3e75893448215e160623e125340aa2da114b1d
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
 && apt-get update \
 && apt-get install -y --no-install-recommends git python3 pkg-config gcc g++ make \
      ca-certificates curl libssl-dev libsecret-tools libglib2.0-bin \
      dbus-x11 file imagemagick \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --shell /bin/bash evalvium
USER evalvium
ENV HOME=/home/evalvium CARGO_HOME=/home/evalvium/.cargo CARGO_INCREMENTAL=0 \
    PATH=/home/evalvium/.cargo/bin:/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
WORKDIR /workspaces/Evalvium
