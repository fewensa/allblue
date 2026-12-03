#!/bin/sh
case "$*" in
    *"device wifi list"*)
        echo '00:11:22:33:44:55:2412 MHz:WPA2:example'
        echo '00:11:22:33:44:66:5180 MHz:WPA2:example'
        ;;
    *"connection add"*)
        touch "$(dirname "$0")/pending"
        exec sleep 30
        ;;
    *"connection delete"*) exit 0 ;;
    *) exit 1 ;;
esac
