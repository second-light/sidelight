#!/bin/sh
# linuxdeploy's library options for Sidelight's AppImage (the Makefile's `linux APPIMAGE=1`): the tray's libraries
# go in, found wherever this system keeps them; the desktop's own (GLib, X11, xkbcommon) stay out, as each system has
# its own. Usage: appimage-libraries.sh <architecture>
arch=${1:?architecture}

find_library() {
	ldconfig -p 2>/dev/null | awk -v lib="$1" '$1 == lib { print $NF; exit }' | grep . && return
	for dir in /usr/lib /usr/lib64 /lib /lib64 "/usr/lib/$arch-linux-gnu" /usr/lib/x86_64-linux-gnu; do
		[ -e "$dir/$1" ] && echo "$dir/$1" && return
	done
}

for lib in libayatana-appindicator3.so.1 libappindicator3.so.1 libayatana-ido3-0.4.so.0 libdbusmenu-glib.so.4 \
	libdbusmenu-gtk3.so.4; do
	path=$(find_library "$lib")
	if [ -n "$path" ]; then
		printf -- '--library %s ' "$path"
	elif [ "${lib#*appindicator}" != "$lib" ]; then
		echo "warning: $lib not found; the AppImage's tray icon may not load" >&2
	fi
done
for lib in libglib-2.0 libgobject-2.0 libgio-2.0 libgmodule-2.0 libgthread-2.0 libxkbcommon libxkbcommon-x11 libX11 \
	libxcb; do
	printf -- "--exclude-library=%s.so* " "$lib"
done
