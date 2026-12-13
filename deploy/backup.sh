#!/usr/bin/env bash
# 每日备份：SQLite 在线一致性备份 + 上传 S3。由 systemd timer 或 cron 每天调用一次。
# 用法：BACKUP_S3=s3://bucket/mobot deploy/backup.sh
set -euo pipefail
data="${MOBOT_DATA_DIR:-/var/lib/mobot}"
dest="${BACKUP_S3:?请设置 BACKUP_S3，例如 s3://my-bucket/mobot}"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
sqlite3 "$data/mobot.db" ".backup '$tmp/mobot-$stamp.db'"
sqlite3 "$tmp/mobot-$stamp.db" "PRAGMA integrity_check;" | grep -qx ok
gzip "$tmp/mobot-$stamp.db"
aws s3 cp "$tmp/mobot-$stamp.db.gz" "$dest/mobot-$stamp.db.gz" --only-show-errors
echo "已备份到 $dest/mobot-$stamp.db.gz"
# 主密钥不随数据库上传，请另行离线保存 $data/master.key
