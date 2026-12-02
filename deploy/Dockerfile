# Runtime image only: deploy.sh builds the binary on the host (same arch) and copies it in.
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends libdbus-1-3 ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/*
COPY smartring /usr/local/bin/smartring
ENV SMARTRING_DB=/data/smartring.db SMARTRING_ADDR=0.0.0.0:8787 SMARTRING_BACKUP_DIR=/backups
CMD ["smartring"]
