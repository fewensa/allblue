"""Execute one compiled transcript through the public channel and HID bindings."""
import asyncio
import allblue
import inspect
import os
import sys
import time
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from contextlib import AsyncExitStack

from allblue import WifiAccessPoint, WifiBand, WifiSecurity, errors
from allblue.net import TcpEndpoint, NetworkBinding, open_tcp, async_open_tcp
from allblue.net import UdpEndpoint, open_udp, async_open_udp, discover_net, async_discover_net
from allblue.net_types import NetDiscoveryOptions, UdpProbeSpec, UdpProbeTarget
from allblue import WifiHotspot, AsyncWifiHotspot, WifiConnectToken, WifiHotspotConfig
from allblue.channel import AsyncChannel
from allblue.types import ConnectionState, CustomFlowConfig, FlowDecision, Transport, WriteMode
from peer import hid_peer, open_channel, open_hid, output, packet, peer, profile

ERRORS = (None, errors.InvalidArgError, errors.NotFoundError, errors.PermissionError,
          errors.TimeoutError, errors.DisconnectedError, errors.PacketTooBigError,
          errors.UnsupportedError, errors.BusyError, errors.IoError, errors.InternalError, errors.ALLBlueCancelledError)
HID_ERRORS = {-4: TimeoutError, -5: ConnectionError, -6: ValueError, -7: NotImplementedError}


def equal(actual, expected):
    if actual != expected:
        raise AssertionError(f"expected {expected!r}, got {actual!r}")


def data(value):
    return b"" if value == "-" else bytes.fromhex(value)


async def result(method, *args):
    value = method(*args)
    return await value if inspect.isawaitable(value) else value


async def status(method, args, expected, hid=False, variant=None):
    if expected == 0:
        await result(method, *args)
        return
    try:
        await result(method, *args)
    except Exception as exc:
        equal(type(exc), HID_ERRORS[expected] if hid else ERRORS[-expected])
        if variant:
            name = "ALLBlueCancelledError" if variant == "Cancelled" else variant + "Error"
            equal(type(exc).__name__, name)
            if not str(exc):
                raise AssertionError("missing SDK error message")
        return
    raise AssertionError(f"expected status {expected}")


class Case:
    def __init__(self, asynchronous):
        self.asynchronous = asynchronous
        self.ch = self.hid = self.p = self.closer = None
        self.watches = {}
        self.elapsed = 0
        self.resources = AsyncExitStack()

    async def finish(self):
        if self.closer:
            await self.closer
        if self.p is not None:
            lib = hid_peer if self.hid else peer
            lib.contract_join(self.p)
            for watcher in self.watches.values():
                watcher.close()
            await self.resources.aclose()
            lib.contract_free(self.p)

        else:
            await self.resources.aclose()

    async def next(self, watcher):
        if self.asynchronous:
            return await asyncio.wait_for(watcher.__anext__(), 1)
        return next(watcher)

    async def execute(self, op, args):
        p, ch, hid = self.p, self.ch, self.hid
        if op in ("OPEN_CHANNEL", "OPEN_CHANNEL_WITHOUT_FF03"):
            cap, mode, mtu = map(int, args)
            if op.endswith("WITHOUT_FF03"):
                equal(mode, WriteMode.IVT_FF03)
                mode = profile.contract_missing_ff03_mode()
            self.p, channel = open_channel(cap, mode, mtu)
            if self.asynchronous:
                self.ch = await self.resources.enter_async_context(AsyncChannel(channel))
            else:
                self.ch = self.resources.enter_context(channel)
        elif op == "OPEN_TCP":
            ep = TcpEndpoint("127.0.0.1", int(args[0]), bind=NetworkBinding(local_ip="127.0.0.1"))
            if self.asynchronous:
                self.ch = await self.resources.enter_async_context(await async_open_tcp(ep))
            else:
                self.ch = self.resources.enter_context(open_tcp(ep))
        elif op == "OPEN_ACCESS_TCP":
            endpoint = TcpEndpoint("127.0.0.1", int(args[0]), bind=NetworkBinding(local_ip="127.0.0.1"))
            request = allblue.AccessRequest.open(endpoint)
            if self.asynchronous:
                passive = await allblue.access_status_async(request)
                prepared = await allblue.request_access_async(request, timeout=3)
            else:
                passive = allblue.access_status(request)
                prepared = allblue.request_access(request, timeout=3)
            expected = allblue.AccessResult(allblue.AccessStatus.READY, endpoint)
            equal(passive, expected)
            equal(prepared, expected)
            if self.asynchronous:
                channel = await allblue.open_async(prepared.endpoint, interactive=False)
                self.ch = await self.resources.enter_async_context(channel)
            else:
                self.ch = self.resources.enter_context(allblue.open(prepared.endpoint, interactive=False))
            passive.close()
            prepared.close()
        elif op == "ASSERT_ACCESS_UNSUPPORTED":
            request = allblue.AccessRequest.select(TcpEndpoint("127.0.0.1", 9))
            outcome = await allblue.request_access_async(request) if self.asynchronous else allblue.request_access(request)
            equal(outcome, allblue.AccessResult(allblue.AccessStatus.UNSUPPORTED))
            outcome.close()
        elif op == "OPEN_RADIO":
            self.radio = AsyncWifiHotspot if self.asynchronous else WifiHotspot
        elif op == "ASSERT_WIFI_AP":
            i, mhz, security = map(int, args)
            points = await result(self.radio.scan_access_points, 3)
            point = next(p for p in points if p.ssid == f"Office-{i}")
            equal((point.bssid, point.frequency_mhz, point.band, point.security, point.rssi_dbm,
                   point.seen_timestamp_ms), (f"02:00:00:00:00:0{i}", mhz, [1, 2, 3, 2][i], security, -60 if i == 3 else None, None))
        elif op == "ASSERT_WIFI_CURRENT":
            info = await result(self.radio.current_network)
            equal((info.ssid, info.bssid, info.frequency_mhz, info.band, info.rssi_dbm, info.seen_timestamp_ms),
                  ("Office-2", "02:00:00:00:00:02", 5955, 3, None, None))
        elif op == "ASSERT_WIFI_CANCEL":
            token = WifiConnectToken()
            cfg = WifiHotspotConfig("Office-0", timeout=5)
            join = (self.radio.connect(cfg, token) if self.asynchronous
                    else asyncio.to_thread(self.radio.connect, cfg, token))
            task = asyncio.create_task(join)
            async def started():
                while not Path(os.environ["CONTRACT_WIFI_PENDING"]).exists():
                    await asyncio.sleep(.005)
            try:
                await asyncio.wait_for(started(), 3)
            finally:
                token.cancel()
            legacy = int(args[0]) == -5
            try:
                await task
            except errors.DisconnectedError:
                if legacy:
                    return
                raise
            except errors.ALLBlueError as error:
                equal(error.code, -11)
                return
            raise AssertionError("Cancelled association succeeded")
        elif op == "OPEN_UDP":
            self.port = int(args[0])
            ep = UdpEndpoint("127.0.0.1", self.port)
            if self.asynchronous:
                self.ch = await self.resources.enter_async_context(await async_open_udp(ep))
            else:
                self.ch = self.resources.enter_context(open_udp(ep))
            self.packets = self.resources.enter_context(self.ch.watch_packets())
        elif op in ("OPEN_PROBE", "OPEN_MDNS"):
            host, self.port = "127.0.0.1", int(args[0])
            bind = NetworkBinding(local_ip=host)
            if op == "OPEN_PROBE":
                probes = tuple(UdpProbeSpec(self.port, bytes([q]), UdpProbeTarget.UNICAST,
                                            host, interval=5, local_port=int(args[1])) for q in (7, 8))
                options = NetDiscoveryOptions(bind, probes)
            else:
                options = NetDiscoveryOptions(bind, mdns_service_types=("_pdl-datastream._tcp",),
                                              mdns_destination=f"{host}:{self.port}")
            devices = await async_discover_net(options) if self.asynchronous else discover_net(options)
            self.devices = self.resources.enter_context(devices)
        elif op == "ASSERT_DATAGRAM":
            item = await self.next(self.packets)
            equal((item.data, item.remote_ip, item.remote_port), (data(args[0]), "127.0.0.1", self.port))
        elif op in ("ASSERT_PROBE_RESPONSE", "ASSERT_DNS_SD"):
            device = await self.next(self.devices)
            detail = device.detail
            equal((detail.host, detail.port), ("127.0.0.1", self.port))
            if op == "ASSERT_PROBE_RESPONSE":
                equal(detail.raw_probe_response, data(args[0]))
            else:
                name = data(args[0]).decode()
                equal((device.name, detail.service_instance_name, detail.hostname, detail.service_type),
                      (name, name, args[1], args[2]))
                equal(dict(detail.txt_records), {"id": b"176", "mode": b"raw"})
        elif op == "DELAY_READ":
            await asyncio.sleep(int(args[0]) / 1000)
        elif op == "OPEN_HID":
            self.p, device = open_hid(int(args[0]))
            self.hid = self.resources.enter_context(device)
        elif op in ("PEER_PUSH_RX", "PEER_PUSH_FLOW"):
            payload = data(args[0])
            fn = peer.allblue_contract_peer_push_rx if op.endswith("RX") else peer.allblue_contract_peer_push_flow
            fn(p, payload, len(payload))
        elif op in ("PEER_SCHEDULE_RX", "PEER_SCHEDULE_FLOW", "PEER_FLOW_AFTER_TX"):
            payload = data(args[1])
            fn = {"PEER_SCHEDULE_RX": peer.allblue_contract_peer_schedule_rx,
                  "PEER_SCHEDULE_FLOW": peer.allblue_contract_peer_schedule_flow,
                  "PEER_FLOW_AFTER_TX": peer.contract_flow_after_tx}[op]
            fn(p, int(args[0]), payload, len(payload))
        elif op == "PEER_READY":
            peer.allblue_contract_peer_set_write_ready(p, int(args[0]))
        elif op == "PEER_SCHEDULE_READY":
            peer.allblue_contract_peer_schedule_write_ready(p, int(args[0]))
        elif op == "PEER_TX_RULE":
            peer.allblue_contract_peer_set_tx_rule(p, *map(int, args), 0)
        elif op == "SCHEDULE_DISCONNECT":
            peer.allblue_contract_peer_schedule_disconnect(p, int(args[0]))
        elif op == "SCHEDULE_CLOSE":
            delay = int(args[0]) / 1000
            if self.asynchronous:
                async def close_later():
                    await asyncio.sleep(delay)
                    await ch.close()
                self.closer = asyncio.create_task(close_later())
            else:
                def close_sync():
                    time.sleep(delay)
                    ch.close()
                pool = self.resources.enter_context(ThreadPoolExecutor(max_workers=1))
                self.closer = asyncio.wrap_future(pool.submit(close_sync))
        elif op == "WATCH_OPEN":
            self.watches[args[0]] = ch.watch()
        elif op == "WATCH_CLOSE":
            self.watches.pop(args[0]).close()
        elif op == "WATCH_STATE_OPEN":
            self.watches["state"] = ch.watch_state()
        elif op == "ASSERT_DISCONNECTED_EVENT":
            watcher = self.watches["state"]
            state = await self.next(watcher)
            while state != ConnectionState.DISCONNECTED:
                state = await self.next(watcher)
        elif op == "ASSERT_WATCH_NEXT":
            equal(await self.next(self.watches[args[0]]), data(args[1]))
        elif op == "CLEAR_READ_BUFFER":
            ch.clear_read_buffer()
        elif op == "ASSERT_TRY_READ":
            equal(ch.try_read(int(args[0])), data(args[1]))
        elif op in ("ASSERT_READ", "ASSERT_READ_EXACT", "ASSERT_EXACT_STATUS", "ASSERT_READ_STATUS"):
            method = ch.read_exact if "EXACT" in op else ch.read
            params = (int(args[0]), int(args[1]) / 1000)
            if op.endswith("STATUS"):
                await status(method, params, int(args[2]))
            else:
                equal(await result(method, *params), data(args[2]))
        elif op == "ASSERT_CANCEL_PENDING":
            task = asyncio.create_task(ch.read_exact(1, 2))
            await asyncio.sleep(int(args[0]) / 1000)
            equal(task.cancel(), True)
            try:
                await task
            except asyncio.CancelledError:
                return
            raise AssertionError("read completed after cancellation")
        elif op == "ASSERT_WIFI_BAND":
            bands = {"unknown": WifiBand.UNKNOWN, "2.4ghz": WifiBand.BAND_2_GHZ,
                     "5ghz": WifiBand.BAND_5_GHZ, "6ghz": WifiBand.BAND_6_GHZ}
            equal(WifiAccessPoint("test", WifiSecurity.OPEN, frequency_mhz=int(args[0])).band, bands[args[1]])
        elif op == "ASSERT_NET_TRANSPORT":
            equal(Transport.NET.value, int(args[0]))
        elif op == "ASSERT_ELAPSED":
            if not int(args[0]) <= self.elapsed < int(args[1]):
                raise AssertionError(f"{self.elapsed:.2f} ms outside {args}")
        elif op in ("ASSERT_WRITE", "ASSERT_WRITE_ERROR"):
            await status(ch.write, (data(args[0]),), int(args[-1]),
                         variant=args[1] if op.endswith("ERROR") else None)
        elif op == "ASSERT_PACKET":
            equal(packet(p), (0, data(args[0])))
        elif op == "ASSERT_TX_EMPTY":
            equal(packet(p)[0], -4)
        elif op == "SET_CUSTOM_FLOW":
            def parse(buf):
                return FlowDecision(buf[0] if buf else 0, int.from_bytes(buf[1:3], "little") if len(buf) >= 3 else None)
            ch.set_custom_flow(CustomFlowConfig(parse, *map(int, args)))
        elif op == "UNSET_CUSTOM_FLOW":
            ch.set_custom_flow(None)
        elif op == "ASSERT_CLOSE":
            await result(ch.close)
        elif op == "HID_OUTPUT":
            payload = data(args[1])
            equal(hid.write_output_report(int(args[0]), payload), len(payload))
        elif op == "ASSERT_OUTPUT":
            equal(output(p), (int(args[0]), data(args[1])))
        elif op == "PEER_INPUT":
            payload = data(args[1])
            hid_peer.allblue_contract_hid_peer_push_input(p, int(args[0]), payload, len(payload))
        elif op == "ASSERT_INPUT":
            equal(hid.read_input_report(int(args[0]), 1), (int(args[1]), data(args[2])))
        elif op == "ASSERT_INPUT_STATUS":
            await status(hid.read_input_report, (int(args[0]), int(args[1]) / 1000), int(args[2]), hid=True)
        elif op == "HID_SEND_FEATURE":
            hid.send_feature_report(int(args[0]), data(args[1]))
        elif op == "ASSERT_FEATURE":
            equal(hid.get_feature_report(int(args[0]), 4096), data(args[1]))
        elif op == "ASSERT_FEATURE_STATUS":
            await status(hid.get_feature_report, (int(args[0]),), int(args[1]), hid=True)
        elif op == "HID_WATCH":
            self.watches["hid"] = hid.watch_input_reports()
        elif op == "HID_CLEAR":
            hid.clear_read_buffer()
        elif op == "ASSERT_HID_WATCH":
            equal(await self.next(self.watches["hid"]), (int(args[0]), data(args[1])))
        elif op == "HID_CLOSE":
            hid.close()
        else:
            raise ValueError(f"unknown operation {op}")


async def run(mode, path):
    case = None
    try:
        for line in Path(path).read_text().splitlines():
            op, *args = line.split()
            if op == "CASE" and case is None:
                name, _ = args
                case = Case(mode == "python-async")
                count = 0
            elif op == "END_CASE" and case is not None:
                finished, case = case, None
                await finished.finish()
                print(f"CONTRACT_PASS {mode} {name} {count}", flush=True)
            elif case is not None:
                started = time.monotonic()
                await case.execute(op, args)
                case.elapsed = (time.monotonic() - started) * 1000
                count += op.startswith("ASSERT_")
            else:
                raise ValueError(f"unexpected {line}")
        if case is not None:
            raise ValueError("unfinished case")
    except Exception as exc:
        raise RuntimeError(f"{mode} {name}: {line}") from exc
    finally:
        if case is not None:
            await case.finish()


if __name__ == "__main__":
    asyncio.run(run(*sys.argv[1:]))
