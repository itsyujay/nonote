FROM node:22-alpine AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-slim-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY --from=web /web/dist ./web/dist
RUN cargo build --release

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 nonote
COPY --from=build /app/target/release/nonote /usr/local/bin/nonote
USER nonote
EXPOSE 3032
ENTRYPOINT ["nonote"]
CMD ["serve", "/data", "--host", "0.0.0.0"]
