"""ctypes declarations for the network extension to the C11 ABI."""
import ctypes as C
from functools import lru_cache

from ._loader import native, native_path


class Binding(C.Structure):
    _fields_ = [
        ("interface_name", C.c_char_p),
        ("interface_index", C.c_uint32),
        ("local_ip", C.c_char_p),
        ("network_handle", C.c_uint64),
    ]


class Config(C.Structure):
    _fields_ = [
        ("struct_size", C.c_uint32),
        ("ssid", C.c_char_p),
        ("match_prefix", C.c_uint8),
        ("persistent", C.c_uint8),
        ("security", C.c_int32),
        ("passphrase", C.c_char_p),
        ("timeout_ms", C.c_uint32),
        ("cancellation", C.c_void_p),
    ]


class Tcp(C.Structure):
    _fields_ = [
        ("struct_size", C.c_uint32),
        ("host", C.c_char_p),
        ("port", C.c_uint16),
        ("enable_nagle", C.c_uint8),
        ("disable_keepalive", C.c_uint8),
        ("connect_timeout_ms", C.c_uint32),
        ("keepalive_idle_secs", C.c_uint32),
        ("keepalive_interval_secs", C.c_uint32),
        ("keepalive_retries", C.c_uint32),
        ("recv_buffer_size", C.c_size_t),
        ("send_buffer_size", C.c_size_t),
        ("bind", C.POINTER(Binding)),
        ("read_buffer_capacity", C.c_size_t), ("overflow_policy", C.c_size_t),
        ("wifi", C.POINTER(Config)),
    ]


class Udp(C.Structure):
    _fields_ = [
        ("struct_size", C.c_uint32),
        ("remote_host", C.c_char_p),
        ("remote_port", C.c_uint16),
        ("local_port", C.c_uint16),
        ("max_datagram_size", C.c_uint16),
        ("broadcast", C.c_uint8),
        ("multicast_group", C.c_char_p),
        ("bind", C.POINTER(Binding)),
        ("wifi", C.POINTER(Config)),
    ]


class Probe(C.Structure):
    _fields_ = [
        ("target", C.c_int32),
        ("host", C.c_char_p),
        ("port", C.c_uint16),
        ("response_port", C.c_uint16),
        ("interval_ms", C.c_uint32),
        ("payload", C.c_void_p),
        ("payload_len", C.c_size_t),
    ]


class Candidate(C.Structure):
    _fields_ = [
        ("host", C.c_char_p),
        ("port", C.c_uint16),
    ]


class Interface(C.Structure):
    _fields_ = [("bind", Binding), ("prefix_len", C.c_uint8), ("kind", C.c_int32)]


class Schedule(C.Structure):
    _fields_ = [("start_after_ms", C.c_uint32), ("max_hosts", C.c_uint16)]


Finished = C.CFUNCTYPE(None, C.c_int32, C.c_char_p, C.c_void_p)
InterfaceRow = C.CFUNCTYPE(None, C.POINTER(Interface), C.c_void_p)


class Options(C.Structure):
    _fields_ = [
        ("struct_size", C.c_uint32),
        ("bind", C.POINTER(Binding)),
        ("udp_probes", C.POINTER(Probe)),
        ("udp_probe_count", C.c_size_t),
        ("mdns_service_types", C.POINTER(C.c_char_p)),
        ("mdns_service_count", C.c_size_t),
        ("tcp_candidates", C.POINTER(Candidate)),
        ("tcp_candidate_count", C.c_size_t),
        ("mdns_destination", C.c_char_p),
        ("repeat_responses", C.c_uint8),
        ("udp_schedules", C.POINTER(Schedule)),
        ("filter", C.c_void_p),
        ("on_finished", Finished),
        ("stop_udp_on_first_match", C.c_uint8),
        ("defer_udp_match", C.c_uint8),
    ]


class Txt(C.Structure):
    _fields_ = [
        ("key", C.c_char_p),
        ("value", C.c_void_p),
        ("length", C.c_size_t),
    ]


class Detail(C.Structure):
    _fields_ = [
        ("host", C.c_char_p),
        ("port", C.c_uint16),
        ("protocol", C.c_int32),
        ("bind", Binding),
        ("hostname", C.c_char_p),
        ("service_type", C.c_char_p),
        ("txt_records", C.POINTER(Txt)),
        ("txt_count", C.c_size_t),
        ("raw_probe_response", C.c_void_p),
        ("raw_probe_length", C.c_size_t),
    ]


class Point(C.Structure):
    _fields_ = [
        ("ssid", C.c_char_p),
        ("security", C.c_int32),
    ]


class Info(C.Structure):
    _fields_ = [
        ("ssid", C.c_char_p),
        ("prefix_len", C.c_uint8),
        ("gateway_ip", C.c_char_p),
        ("bind", Binding),
    ]


class Radio(C.Structure):
    _fields_ = [
        ("bssid", C.c_char_p), ("rssi_dbm", C.c_int16), ("has_rssi", C.c_uint8),
        ("band", C.c_uint8), ("frequency_mhz", C.c_uint32), ("seen_timestamp_ms", C.c_uint64),
        ("has_timestamp", C.c_uint8),
    ]


Found = C.CFUNCTYPE(None, C.POINTER(Detail), C.c_void_p)
Scanned = C.CFUNCTYPE(None, C.POINTER(Point), C.c_void_p)
Associated = C.CFUNCTYPE(None, C.POINTER(Info), C.c_void_p)


@lru_cache(maxsize=1)
def library() -> C.CDLL:
    native()  # Check the ABI and load the channel implementation first.
    lib = C.CDLL(str(native_path()))
    handle = C.POINTER(C.c_void_p)
    for name, args in (
        ("allblue_open_tcp", [C.POINTER(Tcp), handle]),
        ("allblue_open_udp", [C.POINTER(Udp), handle]),
        ("allblue_discover_net", [C.POINTER(Options), Found, C.c_void_p, handle]),
        ("allblue_discover_net_with_access",
         [C.POINTER(Options), C.c_uint8, C.c_void_p, Found, C.c_void_p, handle]),
        ("allblue_wifi_scan", [C.c_uint32, Scanned, C.c_void_p]),
        ("allblue_wifi_current", [Associated, C.c_void_p]),
        ("allblue_wifi_connect", [C.POINTER(Config), Associated, C.c_void_p, handle]),
        ("allblue_wifi_session_close", [C.c_void_p]),
    ):
        fn = getattr(lib, name)
        fn.argtypes = args
        fn.restype = C.c_int32
    lib.allblue_discover_stop.argtypes = [C.c_void_p]
    lib.allblue_discover_stop.restype = None
    for name, result, parameters in (
        ("allblue_wifi_access_point_radio", C.POINTER(Radio), [C.POINTER(Point)]),
        ("allblue_wifi_info_radio", C.POINTER(Radio), [C.POINTER(Info)]),
        ("allblue_net_service_instance_name", C.c_char_p, [C.POINTER(Detail)]),
        ("allblue_wifi_cancellation_new", C.c_void_p, []),
        ("allblue_wifi_cancellation_free", None, [C.c_void_p]),
        ("allblue_wifi_cancel", None, [C.c_void_p]),
    ):
        fn = getattr(lib, name)
        fn.restype = result
        fn.argtypes = parameters
    for name, args in (
        ("allblue_net_interfaces", [InterfaceRow, C.c_void_p]),
        ("allblue_net_accept_udp", [C.c_void_p]),
        ("allblue_process_network_acquire", [C.POINTER(Binding), handle]),
        ("allblue_process_network_acquire_wifi", [C.POINTER(Config), C.c_uint8, handle]),
        ("allblue_process_network_release", [C.c_void_p]),
    ):
        fn = getattr(lib, name, None)
        if fn is not None:
            fn.restype = C.c_int32
            fn.argtypes = args
    free = getattr(lib, "allblue_process_network_free", None)
    if free is not None:
        free.argtypes = [C.c_void_p]
        free.restype = None
    return lib
