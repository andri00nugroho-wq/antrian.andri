FROM rust:1.86-alpine AS builder

RUN apk add --no-cache musl-dev

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src

RUN cargo build --release

FROM alpine:3.21 AS runtime

RUN apk add --no-cache ca-certificates tzdata \
    && addgroup -S appgroup \
    && adduser -S -G appgroup appuser

WORKDIR /app
COPY --from=builder /app/target/release/antrian-rei /usr/local/bin/antrian-rei

USER appuser
EXPOSE 8080

CMD ["antrian-rei"]
