FROM rust:1-slim-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY templates ./templates
COPY migrations ./migrations
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /app/target/release/digital-workforce /app/digital-workforce
COPY static ./static
COPY ontology ./ontology
ENV RUST_LOG=info,sqlx=warn
EXPOSE 8080
CMD ["/app/digital-workforce"]
