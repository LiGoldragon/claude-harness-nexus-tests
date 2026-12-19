#!/usr/bin/env bash
# The live proof of the Claude Harness Nexus 1.1.1: a herdr session of its own,
# a Capsule Nexus pair on it, this Nexus's pair, and one Claude session
# started, listed, subscribed to, stopped, resumed and ended.
#
#   proof/live-claude.sh <bin-dir> <capsule-bin-dir> <herdr> [<directory>]
#
# <bin-dir> holds claude-harness, claude-harness-meta,
# claude-harness-configuration, claude-harness-pair, claude-harness-nexus and
# claude-harness-translator: the bin/ of the Claude Harness package of the
# pinned rev (`nix build --no-link --print-out-paths .#claude-harness`);
# <capsule-bin-dir> holds the Capsule's capsule,
# capsule-configuration, capsule-pair, capsule-nexus-daemon and
# capsule-translator, at Capsule Nexus 1.1.2 or later (its signal comes in
# nothing wrapped); <herdr> is the herdr program. <directory> is where Claude
# works (a temporary directory when not given).
#
# The Herdr session is its own: four random letters, a server this script
# starts under a configuration home of a temporary directory, so no session of
# the living's is touched. That server's environment holds CLAUDE_CONFIG_DIR,
# a fresh directory under the temporary base, and herdr passes its server's
# environment to what it starts, so any Claude it starts writes only there.
# Claude is started on Haiku.Low; its transcripts are read where it keeps
# them, under CLAUDE_PROJECTS ($CLAUDE_CONFIG_DIR/projects when not given). On
# exit, whatever happened, both pairs are stopped and the session is stopped
# and deleted.
set -euo pipefail

bin=${1:?usage: live-claude.sh <bin-dir> <capsule-bin-dir> <herdr> [<directory>]}
capsule_bin=${2:?capsule-bin-dir}
herdr=${3:?herdr}
base=$(mktemp -d)
directory=${4:-$base/work}
mkdir -p "$directory"
export CLAUDE_CONFIG_DIR=$base/claude-config
mkdir -p "$CLAUDE_CONFIG_DIR"
projects=${CLAUDE_PROJECTS:-$CLAUDE_CONFIG_DIR/projects}
mkdir -p "$projects"

export XDG_RUNTIME_DIR=$base/run
export XDG_STATE_HOME=$base/state
export XDG_CONFIG_HOME=$base/config
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_STATE_HOME" "$XDG_CONFIG_HOME/nexus"

# A session name no session holds: four random lowercase letters, never
# `default`, and one whose server is not running. The configuration home above
# is a temporary directory, so no session of the living's is visible here.
session=
for _ in $(seq 1 20); do
  candidate=$(LC_ALL=C tr -dc 'a-z' </dev/urandom | head -c 4 || true)
  [[ $candidate != default ]] || continue
  if [[ $("$herdr" --session "$candidate" status server) == *'status: not running'* ]]; then
    session=$candidate
    break
  fi
done
[[ -n $session ]] || { echo "no free session name" >&2; exit 1; }

place_name=proof
runtime_place=$XDG_RUNTIME_DIR/nexus/$place_name
state_place=$XDG_STATE_HOME/nexus/$place_name
mkdir -p "$runtime_place" "$state_place"
printf '{ %s }\n' "$place_name" >"$XDG_CONFIG_HOME/nexus/capsule.datom"
printf '{ %s }\n' "$place_name" >"$XDG_CONFIG_HOME/nexus/claude-harness.datom"
place="{ $place_name $runtime_place $state_place }"

capsule_pid=
pair_pid=
subscribe_pid=
server_pid=
cleanup() {
  status=$?
  set +e
  for pid in "$subscribe_pid" "$pair_pid" "$capsule_pid"; do
    [[ -z $pid ]] || { kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null; }
  done
  "$herdr" session stop "$session" >/dev/null 2>&1
  [[ -z $server_pid ]] || wait "$server_pid" 2>/dev/null
  "$herdr" session delete "$session" >/dev/null 2>&1
  rm -rf "$base"
  exit "$status"
}
trap cleanup EXIT

say() { printf '%s\n' "$*"; }
ask() { # ask <command> <datom>: runs it, prints the datom and its answer, keeps the answer
  reply=$("$1" "$2")
  say "$(basename "$1") '$2'"
  say "  $reply"
}
waits_for() { # waits_for <pid> <socket>...
  local pid=$1
  shift
  for _ in $(seq 1 200); do
    local all=yes
    for socket in "$@"; do [[ -S $socket ]] || all=; done
    [[ -n $all ]] && return 0
    kill -0 "$pid" 2>/dev/null || return 1
    sleep .05
  done
  return 1
}

# The Herdr of its own, its server holding CLAUDE_CONFIG_DIR.
"$herdr" --session "$session" server >"$base/herdr.log" 2>&1 &
server_pid=$!
server_running() {
  [[ $("$herdr" --session "$session" status server 2>/dev/null) == *'status: running'* ]]
}
for _ in $(seq 1 100); do
  server_running && break
  sleep .1
done
server_running || { echo "the herdr server did not start" >&2; cat "$base/herdr.log" >&2; exit 1; }

# The Capsule, on the herdr, in the same place.
"$capsule_bin/capsule-configuration" "$state_place/capsule-configuration.signal" \
  "{ { $herdr 60000 } [ Fable.claude-fable-5-2 Opus.claude-opus-5-5 Sonnet.claude-sonnet-5-5 Haiku.claude-haiku-5-5 Astra.gpt-6.3-astra Sol.gpt-6.2-sol Luna.gpt-6-luna Terra.gpt-6.1-terra ] }"
"$capsule_bin/capsule-pair" "$place" >"$base/capsule.log" 2>&1 &
capsule_pid=$!
waits_for "$capsule_pid" "$runtime_place/capsule.sock" || { cat "$base/capsule.log" >&2; exit 1; }

# This Nexus, in the same place.
"$bin/claude-harness-configuration" "$state_place/claude-harness-matrix.signal" \
  "{ $projects $session 60000 }"
"$bin/claude-harness-pair" "$place" >"$base/pair.log" 2>&1 &
pair_pid=$!
waits_for "$pair_pid" "$runtime_place/claude-harness.sock" "$runtime_place/claude-harness-translator.sock" ||
  { cat "$base/pair.log" >&2; exit 1; }

ask "$bin/claude-harness-meta" "Configure.Session.$session"
ask "$bin/claude-harness-meta" "Configure.Transcripts.$projects"
ask "$bin/claude-harness-meta" "Configure.FollowTime.5000"

"$bin/claude-harness" Subscribe >"$base/subscribe.log" 2>&1 &
subscribe_pid=$!

ask "$bin/claude-harness" "Start.{ { Proof Somatic.Code } Haiku.Low $directory }"
[[ $reply == Started.* ]] || { echo "no session started" >&2; cat "$base/pair.log" "$base/capsule.log" >&2; exit 1; }
id=${reply#Started.}
ask "$bin/claude-harness" List
[[ $reply == *"$id"* && $reply == *Some* ]] || { echo "the session is not listed up" >&2; exit 1; }
sleep 5
ask "$bin/claude-harness" "Stop.$id"
ask "$bin/claude-harness" List
[[ $reply == *"$id"* && $reply == *None* ]] || { echo "the session is not listed down" >&2; exit 1; }
ask "$bin/claude-harness" "Resume.$id"
ask "$bin/claude-harness" "End.$id"
ask "$bin/claude-harness" List
sleep 1
say "Subscribe saw:"
sed 's/^/  /' "$base/subscribe.log"
