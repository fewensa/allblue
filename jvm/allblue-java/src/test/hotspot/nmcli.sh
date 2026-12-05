#!/bin/sh
case "$*" in
    *"BSSID,FREQ,SIGNAL,SECURITY,SSID"*"device wifi list"*)
        touch "$(dirname "$0")/signal"
        echo '00:11:22:33:44:55:2412 MHz:70:WPA2:example'
        echo '00:11:22:33:44:66:5180 MHz:80:WPA2:example'
        echo '00:11:22:33:44:77:2412 MHz:50:WEP:legacy'
        ;;
    *"IN-USE,BSSID,FREQ,SIGNAL,DEVICE,SSID"*)
        if test -f "$(dirname "$0")/active"; then
            echo '*:02:11:22:33:44:55:2412 MHz:80:lo:Printer'
        fi
        ;;
    *"connection add"*"ssid Printer"*) exit 0 ;;
    *"connection up"*) touch "$(dirname "$0")/active" ;;
    *"GENERAL.DEVICES"*) echo lo ;;
    *"DHCP4.OPTION"*) exit 0 ;;
    *"device wifi list"*)
        echo '00:11:22:33:44:55:2412 MHz:WPA2:example'
        echo '00:11:22:33:44:66:5180 MHz:WPA2:example'
        ;;
    *"connection add"*)
        touch "$(dirname "$0")/pending"
        exec sleep 30
        ;;
    *"connection delete"*) rm -f "$(dirname "$0")/active" ;;
    *) exit 1 ;;
esac
