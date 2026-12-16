#!/bin/sh
# A NetworkManager fixture for Linux loopback sockets. State is private to the test process.
set -eu
dir=${0%/*}
shift 5 # --wait seconds --terse --escape no
case "$1 $2" in
    "connection add")
        echo add >> "$dir/calls"
        if test -f "$dir/timeout-add"; then exit 3; fi ;;
    "connection up") echo up >> "$dir/calls"; echo Printer > "$dir/current" ;;
    "connection delete") echo delete >> "$dir/calls"; rm -f "$dir/current" ;;
    "--get-values GENERAL.DEVICES") echo lo ;;
    "--get-values DHCP4.OPTION") ;;
    "--fields IN-USE,BSSID,FREQ,SIGNAL,DEVICE,SSID")
        if test -f "$dir/current"; then
            read -r ssid < "$dir/current"
            printf '*:02:11:22:33:44:55:2412 MHz:80:lo:%s\n' "$ssid"
        fi ;;
    *) echo "Unexpected NetworkManager query" >&2; exit 1 ;;
esac
