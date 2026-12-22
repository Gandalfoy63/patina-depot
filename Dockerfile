# Patina Depot: the server, its admin UI and the project website in one image.
# Build: git submodule update --init && docker build -t patina-depot .
# Add --build-arg PATINA_REPOSITORY_URL=https://github.com/<owner>/patina
# for the website's download and source links.
# Secrets never go in the image: TLS files come from Docker secrets, the owner
# password is set at run time with `patina-depot owner set`.

FROM node:26.15.1-trixie-slim AS web
WORKDIR /src
# Node 25 and later ship without corepack: install the pnpm version package.json pins.
RUN npm install --global pnpm@12.28.0
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml biome.json ./
COPY apps/depot-admin/package.json apps/depot-admin/
COPY shared/apps/website/package.json shared/apps/website/
COPY shared/packages/ui/package.json shared/packages/ui/
COPY packages/bindings/package.json packages/bindings/
RUN pnpm install --frozen-lockfile --filter @patina/depot-admin... --filter @patina/website...
COPY apps/depot-admin apps/depot-admin
COPY packages packages
COPY shared/apps/website shared/apps/website
COPY shared/packages shared/packages
ARG PATINA_REPOSITORY_URL=""
ENV ASTRO_TELEMETRY_DISABLED=1
RUN pnpm --filter @patina/depot-admin build \
    && PATINA_SITE_DEPOT=true pnpm --filter @patina/website build

FROM rust:1.100.1-trixie AS server
WORKDIR /src
# aws-lc-rs builds its C library with cmake. The Discord bot's TLS links
# the system OpenSSL (see docs/decisions.md).
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake clang libssl-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY crates crates
COPY shared/Cargo.toml shared/Cargo.toml
COPY shared/crates shared/crates
# The public profile page builds its stylesheet from the design tokens.
COPY shared/packages/ui/src/tokens.css shared/packages/ui/src/tokens.css
# Queries are checked against the committed .sqlx data, without a database.
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked -p patina-provider \
    && cp target/release/patina-depot /usr/local/bin/patina-depot

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3t64 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin patina \
    && mkdir -p /data /import && chown patina:patina /data /import
COPY --from=server /usr/local/bin/patina-depot /usr/local/bin/patina-depot
COPY --from=web /src/apps/depot-admin/dist /app/admin
COPY --from=web /src/shared/apps/website/dist /app/site
ENV PATINA_DEPOT_BIND_ADDR=0.0.0.0:8787 \
    PATINA_DEPOT_DATA_DIR=/data \
    PATINA_DEPOT_ADMIN_DIR=/app/admin \
    PATINA_DEPOT_SITE_DIR=/app/site \
    PATINA_DEPOT_LOG=info
USER patina
VOLUME ["/data", "/import"]
EXPOSE 8787
ENTRYPOINT ["patina-depot"]
