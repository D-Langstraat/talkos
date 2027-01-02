#!/bin/bash
# Snapshots of the system, for TalkOS. Runs as administrator, and only after a
# yes. The snapshots themselves are made by Timeshift, so they are plain
# folders, and Timeshift on an Ubuntu stick can put one back too when a
# computer no longer starts.
#
#   snapshot on                  one before every update from now on
#   snapshot off                 no more of them, the ones there are stay
#   snapshot make WHY [HOURS]    WHY is updates, asked, change or back. With
#                                HOURS, one that new is good enough. For
#                                updates only when there are any
#   snapshot before-updates      like "make updates", when that is switched on
#   snapshot forget NAME|all
#   snapshot back NAME           get ready to go back at the next start
#   snapshot go-back             does that, called by the system on its own
#
# What people keep in their home folders is in none of them, and stays as it
# is when the system goes back.
set -uo pipefail
export LC_ALL=C

state=${TALKOS_STATE:-/var/lib/talkos/snapshots}
settings=${TALKOS_TIMESHIFT:-/etc/timeshift}
root=${TALKOS_ROOT:-/}
mounts=${TALKOS_MOUNTS:-/proc/self/mounts}
flag=${root%/}/system-update
# As many of its own as stay before the oldest goes.
most=3
# What has to stay free, in KiB.
spare=$((2 * 1024 * 1024))
one='^[0-9]{4}(-[0-9]{2}){2}_[0-9]{2}(-[0-9]{2}){2}$'

fail() {
    echo "$1" >&2
    exit "${2:-1}"
}

is_there() {
    command -v timeshift >/dev/null || fail "Timeshift isn't installed." 3
}

# Someone who uses Timeshift already keeps their own settings.
set_up() {
    mkdir -p "$settings" "$state"
    local set="$settings/timeshift.json" id
    if grep -Eq '"btrfs_mode" *: *"true"' "$set" 2>/dev/null; then
        # Those are kept in another way, and going back to one isn't built.
        fail "Timeshift is set to Btrfs snapshots here, and I can't go back to those. In Timeshift's settings, choose RSYNC, and then I can." 4
    fi
    grep -Eq '"backup_device_uuid" *: *"[^"]+"' "$set" 2>/dev/null && return
    id=$(findmnt -no UUID "$root")
    [ -n "$id" ] || id=$(blkid -s UUID -o value "$(findmnt -no SOURCE "$root")")
    [ -n "$id" ] || fail "I can't tell which drive the system is on."
    cat > "$set" <<SET
{
  "backup_device_uuid" : "$id",
  "parent_device_uuid" : "",
  "do_first_run" : "false",
  "btrfs_mode" : "false",
  "include_btrfs_home_for_backup" : "false",
  "include_btrfs_home_for_restore" : "false",
  "stop_cron_emails" : "true",
  "schedule_monthly" : "false",
  "schedule_weekly" : "false",
  "schedule_daily" : "false",
  "schedule_hourly" : "false",
  "schedule_boot" : "false",
  "exclude" : [
    "/swap.img",
    "/var/lib/talkos/***",
    "/var/lib/systemd/coredump/***",
    "/usr/share/ollama/.ollama/models/***",
    "/root/**",
    "/home/*/**"
  ],
  "exclude-apps" : []
}
SET
}

# "2026-12-25_04-12-17 before updates", the oldest first.
own() {
    timeshift --list --scripted 2>/dev/null |
        sed -nE 's/.* ([0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{2}-[0-9]{2}-[0-9]{2}) .*TalkOS: (.*)$/\1 \2/p' |
        sed 's/ *$//' | sort
}

# For TalkOS, which can't ask Timeshift without a password.
note() {
    mkdir -p "$state"
    own > "$state/list.new" && mv "$state/list.new" "$state/list"
    # And how much they take, which only an administrator can count.
    timeout 60 du -skx "${root%/}/timeshift/snapshots" 2>/dev/null | cut -f1 > "$state/size.new"
    mv "$state/size.new" "$state/size"
}

on_this_drive() {
    [ -d "${root%/}/timeshift/snapshots" ] &&
        [ -n "$(ls -A "${root%/}/timeshift/snapshots" 2>/dev/null)" ]
}

room() {
    local free need
    free=$(df -Pk "$root" | awk 'NR == 2 { print $4 }')
    need=$spare
    if ! on_this_drive; then
        # The first one is a whole copy.
        need=$((need + $(du -sxk --exclude=/home --exclude=/root --exclude=/timeshift \
            --exclude=/swap.img --exclude=/usr/share/ollama --exclude=/var/cache/apt \
            "$root" 2>/dev/null | cut -f1)))
    fi
    [ "$free" -ge "$need" ] ||
        fail "There isn't enough room: it needs $((need / 1024 / 1024 + 1)) GB, and $((free / 1024 / 1024)) GB are free." 4
}

# Passes on what Timeshift says, and shows how far it is while that takes.
how_far() {
    local line now last=
    stdbuf -oL tr '\r' '\n' | while IFS= read -r line; do
        printf '%s\n' "$line"
        [[ $line =~ ([0-9]+)(\.[0-9]+)?%\ complete ]] || continue
        now=${BASH_REMATCH[1]}
        [ "$now" = "$last" ] || printf '\r%s%%' "$now" >&2
        last=$now
    done
    [ -z "$last" ] || printf '\r    \r' >&2
}

something_new() {
    apt-get -s dist-upgrade 2>/dev/null | grep -q "^Inst "
}

make() {
    local why=${1:-asked} hours=${2:-} words last age
    case $why in
    updates) words="before updates" ;;
    change) words="before a change" ;;
    back) words="before going back" ;;
    asked) words="asked for" ;;
    *) fail "what for?" ;;
    esac
    # Nothing to update, nothing to keep.
    if [ "$why" = updates ] && ! something_new; then
        echo "Nothing is new, so there is no snapshot to make."
        return
    fi
    is_there
    set_up
    if [[ $hours =~ ^[0-9]+$ ]]; then
        last=$(own | tail -1 | cut -d' ' -f1)
        if [ -n "$last" ]; then
            age=$(($(date +%s) - $(date -d "${last%_*} $(tr - : <<<"${last#*_}")" +%s)))
            if [ "$age" -lt $((hours * 3600)) ]; then
                echo "There is a snapshot from $last already."
                return
            fi
        fi
    fi
    room
    local said
    said=$(timeshift --create --scripted --comments "TalkOS: $words" 2>&1 | how_far | tail -n 15)
    last=$(own | tail -1 | cut -d' ' -f1)
    if [ -z "$last" ] || [ "$last" = "${before:-}" ]; then
        fail "$said"
    fi
    echo "Made the snapshot $last."
    # Those someone asked for stay until they say otherwise.
    own | grep -v ' asked for$' | head -n "-$most" | cut -d' ' -f1 |
        while read -r old; do
            [ "$old" = "${keep:-}" ] || timeshift --delete --snapshot "$old" --scripted </dev/null >/dev/null 2>&1
        done
    note
}

forget() {
    is_there
    local doomed old stay=()
    if [ "${1:-}" = all ]; then
        doomed=$(own | cut -d' ' -f1)
    else
        [[ ${1:-} =~ $one ]] || fail "which one?"
        doomed=$(own | cut -d' ' -f1 | grep -Fx "$1") || fail "There is no snapshot $1 of mine."
    fi
    for old in $doomed; do
        if timeshift --delete --snapshot "$old" --scripted </dev/null >/dev/null 2>&1; then
            echo "Removed $old."
        else
            stay+=("$old")
        fi
    done
    note
    [ ${#stay[@]} = 0 ] || fail "I couldn't remove ${stay[*]}."
}

# Where the snapshots are. On another drive, that one is mounted to read.
folder() {
    local id here
    id=$(sed -nE 's/.*"backup_device_uuid" *: *"([^"]+)".*/\1/p' "$settings/timeshift.json" 2>/dev/null)
    here=$(findmnt -no UUID "$root")
    if [ -z "$id" ] || [ -z "$here" ] || [ "$id" = "$here" ]; then
        echo "${root%/}/timeshift/snapshots"
        return
    fi
    mkdir -p /run/talkos/snapshots
    mountpoint -q /run/talkos/snapshots || mount -o ro "UUID=$id" /run/talkos/snapshots || return 1
    echo /run/talkos/snapshots/timeshift/snapshots
}

back() {
    [[ ${1:-} =~ $one ]] || fail "which one?"
    local at
    at=$(folder) || fail "I can't reach the drive with the snapshots."
    [ -d "$at/$1/localhost/usr" ] && [ -s "$at/$1/exclude.list" ] ||
        fail "The snapshot $1 isn't there, or it isn't whole."
    # The way back from going back.
    keep=$1 make back
    mkdir -p "$state"
    echo "$1" > "$state/back"
    rm -f "$state/went"
    ln -sfn "$state" "$flag"
    # Without either of these the next start is one like any other, and nobody
    # would know why nothing went back.
    if [ "$(cat "$state/back" 2>/dev/null)" != "$1" ] || [ "$(readlink "$flag")" != "$state" ]; then
        rm -f "$flag" "$state/back"
        fail "I couldn't write down where to go back to, so nothing changes. The disk may be full."
    fi
    sync
    echo "Ready to go back at the next start."
}

# Runs alone, before anyone can sign in, so nothing is in use.
go_back() {
    [ "$(readlink "$flag")" = "$state" ] || exit 0
    # First of all, so a start can never end up here twice.
    rm -f "$flag"
    local name at
    name=$(cat "$state/back" 2>/dev/null)
    rm -f "$state/back"
    [[ $name =~ $one ]] || exit 1
    plymouth change-mode --updates 2>/dev/null
    plymouth display-message --text="Going back to how the system was. Please leave the computer on." 2>/dev/null
    if ! at=$(folder) || [ ! -d "$at/$name/localhost/usr" ] || [ ! -s "$at/$name/exclude.list" ]; then
        echo "$name missing" > "$state/went"
        exit 1
    fi
    # Another drive that has a place in here, now or whenever it's there, and
    # wasn't part of the system when this snapshot was made. All on it stays.
    local -a others=()
    local place
    while read -r place; do
        place=$(printf '%b' "$place")
        [ "$place" != / ] || continue
        case $place in
        /boot | /usr | /usr/* | /var | /var/* | /opt)
            [ -z "$(ls -A "$at/$name/localhost$place" 2>/dev/null)" ] || continue
            ;;
        esac
        # What rsync would read as a pattern is meant as it stands here.
        others+=("--exclude=$(sed 's/[][*?\\]/\\&/g' <<< "$place")/***")
    done < <(awk '$1 !~ /^#/ && $2 ~ /^\// { print $2 }' "$mounts" "${root%/}/etc/fstab" 2>/dev/null | sort -u)
    # The folder of someone who came later stays, also while it's empty.
    rsync -a --force --delete --delete-before "--filter=protect /home/*" \
        --exclude="$state/***" --exclude=/boot/efi/*** --exclude=/timeshift/*** \
        --exclude=/home/*/** --exclude=/root/** "${others[@]}" \
        --exclude-from="$at/$name/exclude.list" \
        "$at/$name/localhost/" "$root" > "$state/last.log" 2>&1
    local how=$?
    sync
    # 23 and 24: a file or two couldn't be read or went meanwhile.
    case $how in
    0 | 23 | 24) echo "$name done" > "$state/went" ;;
    *) echo "$name failed $how" > "$state/went" ;;
    esac
    sync
}

case ${1:-} in
on)
    is_there
    set_up
    touch "$state/on"
    ;;
off) rm -f "$state/on" ;;
make)
    before=$(own | tail -1 | cut -d' ' -f1)
    make "${2:-}" "${3:-}"
    ;;
before-updates)
    [ -e "$state/on" ] || exit 0
    something_new || exit 0
    before=$(own | tail -1 | cut -d' ' -f1)
    if said=$(make updates 12 2>&1); then
        rm -f "$state/problem"
    else
        # Read out later. Without a snapshot there are no updates.
        echo "$said" | tail -1 | tee "$state/problem" >&2
        exit 1
    fi
    ;;
forget) forget "${2:-}" ;;
back)
    before=$(own | tail -1 | cut -d' ' -f1)
    back "${2:-}"
    ;;
go-back) go_back ;;
*) fail "snapshot on|off|make|before-updates|forget|back" ;;
esac
