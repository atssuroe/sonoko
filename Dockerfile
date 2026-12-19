# Sonoko: one static binary (the web UI embedded) on a small Alpine base (bible, "Configuration, security and
# deployment"). State lives in /config; the server runs as PUID:PGID, not root.

FROM node:22-alpine AS ui
WORKDIR /src/ui
COPY ui/package.json ui/yarn.lock ./
RUN yarn install --frozen-lockfile --network-timeout 600000
COPY ui/ ./
RUN yarn build

# The companion plugin, served by the app as a Shoko plugin repository (/plugin/repository.json), so a Shoko server
# can install it from Sonoko without reaching GitHub.
FROM mcr.microsoft.com/dotnet/sdk:10.0 AS plugin
WORKDIR /src/plugin
COPY plugin/ ./
RUN cd src/Sonoko.Plugin && dotnet tool restore && dotnet shoko-build --configuration Release \
      --output "/out/Sonoko-Plugin-v{version}-{runtime}.zip" \
      --url "https://github.com/atssuroe/sonoko/releases/download/v{version}/Sonoko-Plugin-v{version}-{runtime}.zip"

FROM rust:1-alpine AS app
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates crates
COPY ui/localization ui/localization
COPY --from=ui /src/ui/dist ui/dist
RUN cargo build --release --locked -p sonoko && strip target/release/sonoko

FROM alpine:3.21
RUN apk add --no-cache su-exec tini
COPY --from=app /src/target/release/sonoko /usr/local/bin/sonoko
COPY --from=plugin /out/ /usr/share/sonoko/plugin/
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV SONOKO_CONFIG_DIR=/config SONOKO_PLUGIN_DIR=/usr/share/sonoko/plugin PUID=1000 PGID=1000
VOLUME /config
EXPOSE 8995
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD wget -qO /dev/null "http://127.0.0.1:${SONOKO_PORT:-8995}${SONOKO_URL_BASE:-}/ping" || exit 1
ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/entrypoint.sh"]
CMD ["sonoko"]

LABEL org.opencontainers.image.title="Sonoko" \
      org.opencontainers.image.description="Sonarr's web UI for the anime Shoko manages" \
      org.opencontainers.image.source="https://github.com/atssuroe/sonoko" \
      org.opencontainers.image.licenses="GPL-3.0-only"
