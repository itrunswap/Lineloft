#!/usr/bin/env sh
set -eu

if [ "$#" -ne 1 ] || [ "${1:-}" = "--help" ]; then
    echo "Usage: script/install.sh <unpacked Lineloft application directory>"
    echo "For Linux installation from the source checkout, run ./script/install-linux."
    exit 0
fi

if [ "$(uname -s)" != Linux ]; then
    echo "Use the Lineloft Windows installer or macOS disk image on this platform." >&2
    exit 1
fi

bundle=$(cd "$1" && pwd)
if [ ! -x "$bundle/bin/lineloft" ] || [ ! -x "$bundle/libexec/lineloft-editor" ]; then
    echo "The directory does not contain a Linux Lineloft package." >&2
    exit 1
fi
destination="$HOME/.local/opt/lineloft"
command_link="$HOME/.local/bin/lineloft"
if [ -e "$destination" ] || [ -L "$destination" ] || [ -e "$command_link" ] || [ -L "$command_link" ]; then
    echo "An installation already exists. Run the unpacked bundle directly, or remove the old installation first." >&2
    exit 1
fi
mkdir -p "$HOME/.local/opt" "$HOME/.local/bin" "$HOME/.local/share/applications"
cp -R -- "$bundle" "$destination"
ln -s -- "$destination/bin/lineloft" "$command_link"
for desktop in "$destination"/share/applications/*.desktop; do
    [ -f "$desktop" ] || continue
    app_id=$(basename "$desktop" .desktop)
    icon="$destination/share/icons/hicolor/1024x1024/apps/$app_id.png"
    awk -v cli="$destination/bin/lineloft" -v icon="$icon" '
        /^Exec=/ {print "Exec=\"" cli "\" %U"; next}
        /^Icon=/ {print "Icon=" icon; next}
        {print}
    ' "$desktop" > "$HOME/.local/share/applications/$app_id.desktop"
done
printf 'Lineloft installed. Run %s\n' "$command_link"
