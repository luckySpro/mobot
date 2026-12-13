#!/usr/bin/env bash
# 用法：scripts/checkpoint.sh "<阶段>" "<完成了什么>" "<下一步>"
# 快速检查 → 追加进度 → 提交全部改动 → 推送（失败重试 3 次）→ 核对远端分支已指向新提交。
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "用法：$0 \"<阶段>\" \"<完成了什么>\" \"<下一步>\"" >&2
  exit 2
fi

stage="$1"; done_text="$2"; next_text="$3"
root="$(git rev-parse --show-toplevel)"
cd "$root"

branch="$(git rev-parse --abbrev-ref HEAD)"
# D17：直接在 main 上开发。推送前先跑快速检查，失败则不提交。
if [ -f Cargo.toml ]; then
  cargo fmt --all --check
  cargo clippy --locked --workspace --all-targets -- -D warnings
fi

progress="docs/v1/PROGRESS.md"
if [ ! -f "$progress" ]; then
  echo "找不到 $progress" >&2
  exit 1
fi

# 表格单元格里不能出现竖线
esc() { printf '%s' "$1" | sed 's/|/\\|/g'; }
now="$(date '+%Y-%m-%d %H:%M %:z')"
printf '| %s | %s | %s | %s |\n' "$now" "$(esc "$stage")" "$(esc "$done_text")" "$(esc "$next_text")" >> "$progress"

git add -A
git commit -m "checkpoint(${stage}): ${done_text}" -m "下一步：${next_text}"
commit="$(git rev-parse HEAD)"

pushed=0
for wait in 2 5 10; do
  if git push -u origin "$branch"; then
    pushed=1
    break
  fi
  echo "推送失败，${wait} 秒后重试…" >&2
  sleep "$wait"
done

if [ "$pushed" -ne 1 ]; then
  echo "推送失败：本次进度只保存在本地提交 ${commit}。恢复网络后先执行 git push。" >&2
  exit 1
fi

remote="$(git ls-remote origin "refs/heads/${branch}" | cut -f1)"
if [ "$remote" != "$commit" ]; then
  echo "远端分支 ${branch} 指向 ${remote:-（空）}，与本地 ${commit} 不一致。" >&2
  exit 1
fi

echo "已存档：${branch} @ ${commit}"
