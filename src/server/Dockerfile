# Production runtime image. The binary is cross-compiled in GitHub Actions
# (aarch64-unknown-linux-musl for a 64-bit Pi OS, armv7-unknown-linux-musleabihf
# for 32-bit; statically linked) and copied to server/bin/unluckystrike before
# `docker compose build`, so the Raspberry Pi
# never compiles Rust. ca-certificates is needed for outbound HTTPS
# (OpenDART, ECOS, FRED, Discord).
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY bin/unluckystrike /usr/local/bin/unluckystrike
COPY templates /app/templates

ENV TEMPLATE_DIR=/app/templates \
    STATIC_DIR=/app/static \
    MEDIA_DIR=/srv/media \
    BIND=0.0.0.0:8000 \
    RUST_LOG=info

EXPOSE 8000
ENTRYPOINT ["unluckystrike"]
CMD ["serve"]
