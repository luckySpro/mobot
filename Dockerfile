# mobot 单文件服务镜像：构建阶段编译，运行阶段只有一个二进制。
FROM node:22-bookworm-slim AS web
WORKDIR /web
RUN corepack enable
COPY web/package.json web/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1.97-bookworm AS build
WORKDIR /src
COPY . .
COPY --from=web /web/dist web/dist
RUN cargo build --locked --release -p mobot-server && strip target/release/mobot

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata && rm -rf /var/lib/apt/lists/* \
 && useradd --system --home /data --shell /usr/sbin/nologin mobot && mkdir -p /data && chown mobot /data
COPY --from=build /src/target/release/mobot /usr/local/bin/mobot
USER mobot
ENV MOBOT_DATA_DIR=/data MOBOT_BIND=0.0.0.0:8080 RUST_LOG=info,sqlx=warn
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s CMD ["/bin/sh", "-c", "exec 3<>/dev/tcp/127.0.0.1/8080 || exit 1"]
ENTRYPOINT ["/usr/local/bin/mobot"]
CMD ["serve"]
