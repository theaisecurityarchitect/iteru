#!/bin/bash
# Development only: lets djehuti in iteru-evals:test work on the tasks that
# are prepared in a folder, one fresh container for each task, with the
# model reached only through djehuti's own proxy, which alone holds the key.
#
#   evals/container/run.sh FOLDER LOGS [task folder ...]
#
# FOLDER holds one folder for each task with its task.txt, as the checks of
# the five projects prepare them. The proxy has to run already (egress.sh).
# Each folder is checked afterwards, outside of any container.
set -euo pipefail
folder=$(cd "${1:?folder of the tasks}" && pwd)
logs=${2:?folder of the logs}
mkdir -p "$logs"
logs=$(cd "$logs" && pwd)
shift 2
# More rules for a run, such as EXTRA_RULES="bash(head:*) bash(wc:*)".
EXTRA=()
for rule in ${EXTRA_RULES:-}; do EXTRA+=(--allow "$rule"); done
if [ $# -eq 0 ]; then set -- "$folder"/*/; fi
for task in "$@"; do
  task=$(cd "$task" && pwd)
  name=$(basename "$task")
  [ -f "$task/task.txt" ] || { echo "no task.txt in $task" >&2; continue; }
  ask=$(cat "$task/task.txt")
  # The model may write in its folder, nothing else.
  chmod -R a+rwX "$task"
  start=$(date +%s)
  docker run --rm --network evals-net \
    --read-only --user 65532:65532 --cap-drop ALL --security-opt no-new-privileges:true \
    --pids-limit 256 --memory 2g --cpus 2 \
    --tmpfs /tmp:rw,noexec,nosuid,nodev,size=256m \
    --mount type=bind,src="$task",dst=/workspace -w /workspace \
    -e HOME=/tmp/home -e XDG_CONFIG_HOME=/tmp/home/.config \
    -e XDG_STATE_HOME=/tmp/home/.state -e XDG_CACHE_HOME=/tmp/home/.cache \
    -e DJEHUTI_API_KEY=unused \
    -e DJEHUTI_BASH_MAX_OUTPUT_LENGTH=200000 \
    iteru-evals:test \
    --provider openai --base-url http://evals-egress:8080/qwen --model qwen4 \
    --body '{"reasoning_effort":"high"}' \
    --permission-mode accept-edits \
    --tools read,glob,grep,write,edit,bash \
    --allow 'bash(medu:*)' --allow 'bash(hieratic:*)' --allow 'bash(heseb:*)' \
    --allow 'bash(kheru:*)' --allow 'bash(iteru:*)' \
    --allow 'bash(ls:*)' --allow 'bash(cat:*)' \
    ${EXTRA[@]+"${EXTRA[@]}"} \
    --max-turns 40 \
    --output jsonl "$ask" > "$logs/$name.jsonl" 2> "$logs/$name.err" || true
  echo "$name $(( $(date +%s) - start )) s"
done
