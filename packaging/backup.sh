#!/bin/bash
# A backup of someone's files to another drive, for TalkOS. Everything in it
# is a plain file, so any computer can open it without TalkOS. Runs as the
# person whose files they are, never as administrator.
#
#   backup look                  the drives there are, and how the last one went
#   backup make DRIVE            the drive's folder, like /media/sam/Blue
#   backup return DRIVE          bring back what isn't here anymore
#
# On the drive, in "TalkOS backup/NAME of the computer, NAME of the person":
#   Files           everything the way it is now
#   Older/DATE      what was changed or deleted since the backup before
#   Programs        what is installed, and the settings of the desktop
set -uo pipefail
export LC_ALL=C.UTF-8

me=$(id -un)
home=${TALKOS_HOME:-$HOME}
data=${TALKOS_DATA_DIR:-${XDG_DATA_HOME:-$home/.local/share}/talkos}
state=$data/backup
lock=${XDG_RUNTIME_DIR:-$data}/talkos-backup-$me
own="TalkOS backup/$(uname -n), $me"
# What has to stay free, in KiB, and how long older versions stay.
spare=$((200 * 1024))
days=${TALKOS_KEEP_DAYS:-90}

say() {
    mkdir -p "$data"
    (umask 077 && printf '%s\n' "$1" > "$state.new") && mv "$state.new" "$state"
}

# How far it is, for whoever looks.
percent() {
    stdbuf -o0 tr '\r' '\n' | sed -unE 's/.* ([0-9]+)% .*/\1%/p' |
        while read -r now; do printf '\r%s' "$now"; done
    echo
}

# The last one that worked stays known.
fail() {
    local kept
    kept=$(grep -E '^(done|at|id|skipped|hidden|missed|names|size)=' "$state" 2>/dev/null)
    say "$(printf '%s\n' "$kept" "failed=$1" | sed '/^$/d')"
    echo "$1" >&2
    exit 1
}

# What tells one drive from every other, whatever it's called. Nothing for a
# folder on the network.
id_of() {
    [ -n "${TALKOS_DRIVES:-}" ] && { cat "$1/.id" 2>/dev/null; return; }
    findmnt -nro UUID -T "$1" 2>/dev/null | tail -n 1
}

# The hardware something is on, also through encryption and the like.
disk_of() {
    local from
    from=$(findmnt -nro SOURCE -T "$1" 2>/dev/null | tail -n 1 | sed 's/\[.*//')
    [ -b "$from" ] && lsblk -snro NAME,TYPE "$from" 2>/dev/null | awk '$2 == "disk" { print $1; exit }'
}

is_another() {
    local mine its
    [ -n "${TALKOS_SAME_DRIVE:-}" ] && return
    [ "$(stat -c %d "$1")" != "$(stat -c %d "$home")" ] || return
    mine=$(disk_of "$home")
    its=$(disk_of "$1")
    [ -z "$its" ] || [ "$mine" != "$its" ]
}

# What never goes into a backup, and so never comes back out of one either.
out=(
    --one-file-system
    --exclude=/.cache/
    --exclude=/.local/share/Trash/
    --exclude=/snap/*/*/.cache/
    --exclude=/.ollama/models/
    --exclude=/.thumbnails/
    --exclude=/.gvfs/
    # What Paco knows and what was said to him stays on this computer.
    --exclude=/.local/share/talkos/
    # Keys open doors, so they stay on this computer too.
    --exclude=/.ssh/id_*
    --exclude=/.gnupg/
    --exclude=/.local/share/keyrings/
    --exclude=cloud.key --exclude=cloud.key.new
    --exclude=search.key --exclude=search.key.new
    # Saved passwords of the browsers, with what opens them.
    --exclude=logins.json --exclude=logins-backup.json --exclude=key4.db
    "--exclude=Login Data" "--exclude=Login Data For Account"
)

drives() {
    local -a all=(/media/"$me"/* /run/media/"$me"/* /mnt/*)
    [ -n "${TALKOS_DRIVES:-}" ] && all=("$TALKOS_DRIVES"/*)
    local one has last
    last=$(sed -n 's/^id=//p' "$state" 2>/dev/null)
    for one in "${all[@]}"; do
        [ -d "$one" ] && [ -w "$one" ] || continue
        [ -n "${TALKOS_DRIVES:-}" ] || mountpoint -q "$one" || continue
        is_another "$one" || continue
        has=new
        [ -d "$one/$own/Files" ] && has=has
        # A folder can have the right name on any drive, so the drive itself
        # has to be the one that was used the last time.
        [ "$has" = has ] && [ -n "$last" ] && [ "$(id_of "$one")" = "$last" ] && has=last
        printf 'drive=%s\t%s\t%s\n' "$has" "$(df -Pk "$one" | awk 'NR == 2 { print $4 }')" "$one"
    done
}

look() {
    echo "own=$own"
    drives
    cat "$state" 2>/dev/null
    ! [ -e "$lock" ] || flock -n "$lock" true || echo "working=yes"
}

# Drives from Windows and cameras know no rights and no links.
how_to_copy() {
    case $(findmnt -nro FSTYPE -T "$1" 2>/dev/null | tail -n 1) in
    msdos | exfat | fuseblk | ntfs* | vfat | smb* | cifs | fuse.exfat* | fuse.ntfs*)
        keep=(-rt --modify-window=2 --no-links --info=nonreg0)
        # Every file looks like a program there.
        plain=(--chmod=D755,F644)
        ;;
    *) keep=(-a --no-devices --no-specials) plain=() ;;
    esac
}

room_on() {
    df -Pk "$1" | awk 'NR == 2 { print $4 }'
}

# "350 MB" for KiB.
in_words() {
    numfmt --from-unit=1024 --to=si --format=%.0f "$1" | sed -E 's/([kKMGT])$/ \1B/'
}

# Older versions go when the new ones need their place, the oldest first, and
# none at all when even that isn't enough.
make_room() {
    local drive=$1 older=$2 need=$3 all old
    [ "$need" -le "$(room_on "$drive")" ] && return
    all=$(du -sk "$older" 2>/dev/null | cut -f1)
    [ "$need" -le $(($(room_on "$drive") + ${all:-0})) ] || return 1
    for old in "$older"/????-??-??\ ??.??; do
        [ -d "$old" ] || continue
        rm -rf -- "$old"
        [ "$need" -le "$(room_on "$drive")" ] && return
    done
    return 1
}

make() {
    local drive=$1 base files now need free how skipped
    local -a keep plain
    # The folders and lists on the drive are for nobody else. What gets copied
    # keeps the rights that it has here.
    umask 077
    # First of all, and without a word about it in what is known of the last
    # one: that belongs to the one that is running.
    mkdir -p "$(dirname "$lock")"
    exec 9> "$lock" && flock -n 9 || {
        echo "A backup is running already." >&2
        exit 1
    }
    [ -d "$drive" ] || fail "The drive isn't there."
    is_another "$drive" || fail "That's on the same drive as your files, so it would go down with them."
    [ -w "$drive" ] || fail "I may not write to that drive."
    # Nothing to copy means that something is wrong here, not that all of it
    # should go from the backup too. Programs make these three by themselves.
    [ -n "$(ls -A "$home" 2>/dev/null | grep -vxE '\.(local|cache|config)')" ] ||
        fail "Your home folder looks empty, so I left the backup alone."
    base=$drive/$own
    files=$base/Files
    mkdir -p "$files" "$base/Older" "$base/Programs" || fail "I couldn't make a folder on the drive."
    now=$(date '+%Y-%m-%d %H.%M')
    how_to_copy "$drive"
    need=$(rsync "${keep[@]}" "${out[@]}" --dry-run --stats "$home/" "$files/" 2>/dev/null |
        sed -nE 's/^Total transferred file size: ([0-9,.]+).*/\1/p' | tr -d ',.')
    need=$((${need:-0} / 1024 + spare))
    make_room "$drive" "$base/Older" "$need" || {
        free=$(room_on "$drive")
        fail "There isn't enough room on the drive: it takes $(in_words $((need - spare))), and $(in_words "$free") are free."
    }

    local errors
    errors=$(mktemp) || fail "I couldn't write to the disk of this computer."
    rsync "${keep[@]}" "${out[@]}" --delete --backup --backup-dir="$base/Older/$now" \
        --no-inc-recursive --info=progress2 "$home/" "$files/" 2> "$errors" | percent
    how=${PIPESTATUS[0]}
    local last=''
    last=$(tail -n 1 "$errors")
    rm -f "$errors"
    case $how in
    0 | 23 | 24) ;;
    *) fail "It stopped in the middle: $last" ;;
    esac
    # What would still have to be copied is what couldn't be.
    local missed=''
    if [ "$how" != 0 ]; then
        missed=$(rsync "${keep[@]}" "${out[@]}" --dry-run --out-format=%n "$home/" "$files/" 2>/dev/null |
            grep -v '/$')
    fi
    # What programs keep for themselves is counted, and nobody knows its names.
    local hidden
    hidden=$(grep -c '^\.' <<<"$missed")
    missed=$(grep -v '^\.' <<<"$missed")

    apt-mark showmanual > "$base/Programs/from Ubuntu.txt" 2>/dev/null
    snap list > "$base/Programs/from the App Center.txt" 2>/dev/null
    dconf dump / > "$base/Programs/settings of the desktop.txt" 2>/dev/null

    # Named by the day, so the name says how old it is.
    local last_kept old
    last_kept=$(date -d "-$days days" '+%Y-%m-%d')
    for old in "$base/Older"/????-??-??\ ??.??; do
        [ -d "$old" ] || continue
        [[ ${old##*/} < $last_kept ]] && rm -rf -- "$old"
    done
    sync -f "$drive"
    skipped=$(grep -c . <<<"$missed")
    mkdir -p "$data"
    {
        printf 'done=%s\nskipped=%s\nhidden=%s\nat=%s\n' \
            "$(date -Iseconds)" "$skipped" "$hidden" "$drive"
        printf 'id=%s\n' "$(id_of "$drive")"
        printf 'size=%s\n' "$(timeout 60 du -sk "$base" 2>/dev/null | cut -f1)"
        [ -z "$missed" ] || head -n 3 <<<"$missed" | sed 's/^/missed=/'
        # Those drives don't take every name.
        [ "${keep[0]}" = -a ] || ! grep -q '[:?*"<>|\\]' <<<"$missed" || echo names=yes
    } > "$data/backup.new"
    mv "$data/backup.new" "$state"
    echo "The backup is done."
}

# Nothing that is here gets changed, so there is nothing to lose by it.
bring_back() {
    local drive=$1 files said how
    local -a keep plain
    files=$drive/$own/Files
    [ -n "$(ls -A "$files" 2>/dev/null)" ] || { echo "There is no backup of this computer on that drive." >&2 && exit 1; }
    how_to_copy "$drive"
    said=$(rsync "${keep[@]}" "${plain[@]}" "${out[@]}" --ignore-existing --stats "$files/" "$home/" 2>&1)
    how=$?
    case $how in
    0 | 23 | 24) ;;
    *) tail -n 1 <<<"$said" >&2 && exit 1 ;;
    esac
    echo "back=$(sed -nE 's/^Number of regular files transferred: ([0-9,.]+).*/\1/p' <<<"$said" | tr -d ',.')"
}

case ${1:-} in
look) look ;;
make) make "${2:?which drive?}" ;;
return) bring_back "${2:?which drive?}" ;;
*) echo "backup look | make DRIVE | return DRIVE" >&2 && exit 1 ;;
esac
