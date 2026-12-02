#!/bin/sh
# Run from the project directory. The original image is only copied, never opened for writing.
set -eu

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
    echo "Usage: sh tests/check-image.sh IMAGE [EXECUTABLE]" >&2
    exit 1
fi

binary=${2:-./bin/filesys}
for tool in fsck.fat mtype mdir; do
    command -v "$tool" >/dev/null || {
        echo "Missing validation tool: $tool" >&2
        exit 1
    }
done
test -x "$binary" || { echo "Build filesys first with make" >&2; exit 1; }

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT HUP INT TERM
cp "$1" "$scratch/test.img"
fsck.fat -n "$scratch/test.img"

# Exercise fragmentation, overwrite across a boundary, and enough entries to grow a directory.
awk 'BEGIN { for (i = 0; i < 512; i++) printf "A" }' > "$scratch/first"
awk 'BEGIN { for (i = 0; i < 1800; i++) printf "b" }' > "$scratch/rest"
{
    echo 'mkdir ZCHECK'
    echo 'cd ZCHECK'
    echo 'creat DATA'
    echo 'open DATA -rw'
    printf 'write DATA "%s"\n' "$(cat "$scratch/first")"
    echo 'creat BLOCK'
    echo 'open BLOCK -w'
    echo 'write BLOCK "occupied"'
    printf 'write DATA "%s"\n' "$(cat "$scratch/rest")"
    echo 'lseek DATA 506'
    echo 'write DATA "0123456789ABCDEF"'
    echo 'lseek DATA 0'
    echo 'read DATA 30'
    echo 'lsof'
    echo 'close DATA'
    echo 'close BLOCK'
    echo 'dump BLOCK'
    index=0
    while [ "$index" -lt 40 ]; do
        echo "creat F$index"
        index=$((index + 1))
    done
    echo 'mkdir CHILD'
    echo 'mv DATA CHILD'
    echo 'cd CHILD'
    echo 'mv DATA SAVED'
    echo 'cd ..'
    echo 'mkdir EMPTY'
    echo 'rmdir EMPTY'
    echo 'rm BLOCK'
    echo 'cd ..'
    echo 'exit'
} > "$scratch/commands"

"$binary" "$scratch/test.img" < "$scratch/commands" > "$scratch/output"
case "$(cat "$scratch/output")" in
    *"Error:"*) cat "$scratch/output"; exit 1 ;;
esac
awk 'BEGIN {
    for (i = 0; i < 506; i++) printf "A";
    printf "0123456789ABCDEF";
    for (i = 0; i < 1790; i++) printf "b";
}' > "$scratch/expected"
mtype -i "$scratch/test.img" ::/ZCHECK/CHILD/SAVED > "$scratch/actual"
cmp "$scratch/expected" "$scratch/actual"
mdir -i "$scratch/test.img" ::/ZCHECK/CHILD
fsck.fat -n "$scratch/test.img"

# A second process checks persistence and then reclaims the whole test subtree.
printf 'cd ZCHECK\ncd CHILD\nopen SAVED -r\nread SAVED 10\nclose SAVED\n' \
    > "$scratch/commands"
printf 'cd ..\ncd ..\nrm -r ZCHECK\nexit\n' >> "$scratch/commands"
"$binary" "$scratch/test.img" < "$scratch/commands" > "$scratch/output"
case "$(cat "$scratch/output")" in
    *"Error:"*) cat "$scratch/output"; exit 1 ;;
esac
fsck.fat -n "$scratch/test.img"
echo "Image checks passed: data matches, changes persist, and both fsck checks are clean."
