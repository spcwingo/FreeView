#!/usr/bin/env bash
# Install or remove FreeView's per-user freedesktop shell integration.

SCRIPT_NAME=$(basename -- "$0")
SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)

usage() {
    cat <<EOF
Usage: $SCRIPT_NAME [install|uninstall]

Installs FreeView's desktop entry, MIME registration, thumbnailer, and icon
under \${XDG_DATA_HOME:-\$HOME/.local/share}. The default action is install.
Only FreeView-owned files are removed during uninstall.
EOF
}

main() {
    local action="${1:-install}"
    if [[ "$action" == "-h" || "$action" == "--help" ]]; then
        usage
        return 0
    fi
    if [[ $# -gt 1 || ( "$action" != "install" && "$action" != "uninstall" ) ]]; then
        usage >&2
        return 2
    fi

    local data_home
    if [[ -n "${XDG_DATA_HOME:-}" ]]; then
        data_home="$XDG_DATA_HOME"
    elif [[ -n "${HOME:-}" ]]; then
        data_home="$HOME/.local/share"
    else
        printf 'Error: set XDG_DATA_HOME or HOME before running this script\n' >&2
        return 1
    fi

    case "$action" in
        install) install_integration "$data_home" ;;
        uninstall) uninstall_integration "$data_home" ;;
    esac
}

install_integration() {
    local data_home="$1"
    local source
    for source in freeview.desktop mime/freeview.xml freeview.thumbnailer freeview.svg; do
        if [[ ! -f "$SCRIPT_DIR/$source" ]]; then
            printf 'Error: missing integration file: %s\n' "$SCRIPT_DIR/$source" >&2
            return 1
        fi
    done
    if ! command -v install >/dev/null 2>&1; then
        printf 'Error: the install command is required\n' >&2
        return 1
    fi

    local applications_dir="$data_home/applications"
    local mime_dir="$data_home/mime/packages"
    local thumbnailers_dir="$data_home/thumbnailers"
    local icons_dir="$data_home/icons/hicolor/scalable/apps"
    if ! install -d -- "$applications_dir" "$mime_dir" "$thumbnailers_dir" "$icons_dir"; then
        printf 'Error: could not create integration directories under %s\n' "$data_home" >&2
        return 1
    fi

    install_file freeview.desktop "$applications_dir/freeview.desktop" || return 1
    install_file mime/freeview.xml "$mime_dir/freeview.xml" || return 1
    install_file freeview.thumbnailer "$thumbnailers_dir/freeview.thumbnailer" || return 1
    install_file freeview.svg "$icons_dir/freeview.svg" || return 1
    refresh_databases "$data_home" || return 1
    printf 'FreeView shell integration installed under %s\n' "$data_home"
}

uninstall_integration() {
    local data_home="$1"
    if ! rm -f -- \
        "$data_home/applications/freeview.desktop" \
        "$data_home/mime/packages/freeview.xml" \
        "$data_home/thumbnailers/freeview.thumbnailer" \
        "$data_home/icons/hicolor/scalable/apps/freeview.svg"; then
        printf 'Error: could not remove FreeView integration files under %s\n' "$data_home" >&2
        return 1
    fi
    refresh_databases "$data_home" || return 1
    printf 'FreeView shell integration removed from %s\n' "$data_home"
}

install_file() {
    local source="$1"
    local destination="$2"
    if ! install -m 0644 -- "$SCRIPT_DIR/$source" "$destination"; then
        printf 'Error: could not install %s\n' "$destination" >&2
        return 1
    fi
}

refresh_databases() {
    local data_home="$1"
    if [[ -d "$data_home/applications" ]] \
        && command -v update-desktop-database >/dev/null 2>&1; then
        if ! update-desktop-database "$data_home/applications"; then
            printf 'Error: could not update the desktop database\n' >&2
            return 1
        fi
    fi
    if [[ -d "$data_home/mime" ]] \
        && command -v update-mime-database >/dev/null 2>&1; then
        if ! update-mime-database "$data_home/mime"; then
            printf 'Error: could not update the MIME database\n' >&2
            return 1
        fi
    fi
    if [[ -f "$data_home/icons/hicolor/index.theme" ]] \
        && command -v gtk-update-icon-cache >/dev/null 2>&1; then
        if ! gtk-update-icon-cache "$data_home/icons/hicolor"; then
            printf 'Error: could not update the icon cache\n' >&2
            return 1
        fi
    fi
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi
