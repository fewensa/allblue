import type { NativeBinding, NativeBleProfileCandidate, NativeBleUuidMatch, NativeEndpoint, NativeFlow, NativeNetDiscovery,
  NativeTcpCandidate, NativeUdpProbe, NativeWifiConfig } from 'liballblue_ohos_napi.so';
import { InvalidArgumentError, UnsupportedError } from './Errors';
import { DirectedBroadcastProbeTarget, HostProbeTarget, HostSweepProbeTarget, NetDiscoveryOptions,
  NetProtocol, NetworkBinding, SsidMatchKind, TcpDiscoveryCandidate, TcpEndpoint, UdpEndpoint,
  UdpListenEndpoint, UdpProbeKind, UdpProbeSpec, WifiHotspotConfig } from './NetTypes';
import { BleEndpoint, BleProfileCandidate, BleServiceSelectionOrder, BleUuidMatch, ClassicEndpoint, CustomFlowConfig, Endpoint,
  FlowDecision, OverflowPolicy, SerialEndpoint, SerialFlowControl, SerialParity, UsbBackend, UsbEndpoint,
  ZeroLengthInPolicy } from './Options';
import { BleProfile, Transport, WifiSecurity, WriteMode, bleProfileCode, writeModeCode } from './Wire';

const overflow = [OverflowPolicy.Default, OverflowPolicy.Block, OverflowPolicy.DropOldest, OverflowPolicy.DropNewest];
const usbBackends = [UsbBackend.Auto, UsbBackend.Usbprint, UsbBackend.Winusb, UsbBackend.Libusb];
const usbPolicies = [ZeroLengthInPolicy.Ignore, ZeroLengthInPolicy.EmitEmptyPacket, ZeroLengthInPolicy.CloseStream];
const parities = [SerialParity.None, SerialParity.Odd, SerialParity.Even];
const serialFlows = [SerialFlowControl.None, SerialFlowControl.RtsCts, SerialFlowControl.XonXoff];
const security = [WifiSecurity.Open, WifiSecurity.Wpa2Personal, WifiSecurity.Wpa3Personal, WifiSecurity.Unsupported];
const probeKinds = [UdpProbeKind.SubnetBroadcast, UdpProbeKind.GlobalBroadcast, UdpProbeKind.Multicast,
  UdpProbeKind.Unicast, UdpProbeKind.DirectedBroadcast, UdpProbeKind.HostSweep];

export function napiFlow(flow: CustomFlowConfig): NativeFlow {
  return {
    initialCredits: flow.initialCredits, initialMtu: flow.initialMtu,
    parsePacket: (data: Uint8Array): FlowDecision => flow.parsePacket(data),
  };
}

export function napiBinding(bind?: NetworkBinding): NativeBinding | undefined {
  if (bind === undefined) return undefined;
  const handle = bind.networkHandle;
  if (handle !== undefined && (handle < 0n || handle > BigInt(Number.MAX_SAFE_INTEGER))) {
    throw new InvalidArgumentError('networkHandle exceeds the range supported by the OHOS bridge');
  }
  return { interfaceName: bind.interfaceName, interfaceIndex: bind.interfaceIndex, localIp: bind.localIp,
    networkHandle: handle === undefined ? undefined : Number(handle) };
}

export function napiWifi(config?: WifiHotspotConfig): NativeWifiConfig | undefined {
  if (config === undefined) return undefined;
  const ssid = config.ssid;
  return { ssid: typeof ssid === 'string' ? ssid : ssid.value,
    matchPrefix: typeof ssid !== 'string' && ssid.kind === SsidMatchKind.Prefix,
    persistent: config.joinOnce === false, passphrase: config.passphrase,
    security: security.indexOf(config.security ?? WifiSecurity.Open), timeoutMs: config.timeoutMs };
}

function bleMatch(value: BleUuidMatch): NativeBleUuidMatch { return { kind: value.kind, value: value.value }; }

function bleCandidate(candidate: BleProfileCandidate): NativeBleProfileCandidate {
  return { service: bleMatch(candidate.service), write: bleMatch(candidate.write),
    notify: candidate.notify === undefined ? undefined : bleMatch(candidate.notify),
    flow: candidate.flow === undefined ? undefined : bleMatch(candidate.flow) };
}

function bleEndpoint(e: BleEndpoint): NativeEndpoint {
  if (e.device !== undefined || e.acceptAllDevices || e.optionalServices !== undefined) {
    throw new UnsupportedError('Browser BLE chooser options are unavailable on HarmonyOS');
  }
  return {
    kind: 1, deviceId: e.deviceId, connectTimeoutMs: e.connectTimeoutMs, ringCapacity: e.ringCapacity,
    profile: bleProfileCode(e.profile ?? BleProfile.Auto), profileCandidates: e.profileCandidates?.map(bleCandidate),
    serviceUuid: e.serviceUuid, writeUuid: e.writeUuid, notifyUuid: e.notifyUuid, flowUuid: e.flowUuid,
    writeWithResponse: responseOption(e.writeWithResponse), writeMode: writeModeCode(e.writeMode ?? WriteMode.Default),
    overrideChunkSize: e.overrideChunkSize, preferredMtu: e.preferredMtu, writeStallTimeoutMs: e.writeStallTimeoutMs,
    ivtFallbackOnCreditTimeout: e.ivtFallbackOnCreditTimeout, interChunkDelayMs: e.interChunkDelayMs,
    serviceSelectionOrder: e.serviceSelectionOrder === BleServiceSelectionOrder.DeclarationOrder ? 1 : 0,
    customFlow: e.customFlow === undefined ? undefined : napiFlow(e.customFlow),
  };
}

export function responseOption(response?: boolean): number {
  return response === undefined ? -1 : response ? 1 : 0;
}

function classicEndpoint(e: ClassicEndpoint): NativeEndpoint {
  return { kind: 2, deviceId: e.deviceId, sppUuid: e.sppUuid, mfiProtocol: e.mfiProtocol, secure: e.secure,
    rfcommChannel: e.rfcommChannel, connectTimeoutMs: e.connectTimeoutMs,
    ringCapacity: e.readBufferCapacity ?? e.ringCapacity, overflowPolicy: overflow.indexOf(e.overflowPolicy ?? OverflowPolicy.Default) };
}

function usbEndpoint(e: UsbEndpoint): NativeEndpoint {
  if (e.device !== undefined || e.filters !== undefined || e.pullMode || e.androidFd !== undefined) {
    throw new UnsupportedError('Browser USB options and Android file descriptors are unavailable on HarmonyOS');
  }
  return { kind: 3, deviceId: e.deviceId, vid: e.vid, pid: e.pid, serialNumber: e.serialNumber,
    interfaceNumber: e.interfaceNumber, inEndpoint: e.inEndpoint, outEndpoint: e.outEndpoint,
    configurationValue: e.configurationValue, alternateSetting: e.alternateSetting, ringCapacity: e.ringCapacity,
    openTimeoutMs: e.openTimeoutMs, detachKernelDriver: e.detachKernelDriver === undefined ? 0 : e.detachKernelDriver ? 1 : -1,
    backend: usbBackends.indexOf(e.backend ?? UsbBackend.Auto),
    zeroLengthInPolicy: usbPolicies.indexOf(e.zeroLengthInPolicy ?? ZeroLengthInPolicy.Ignore) };
}

function serialEndpoint(e: SerialEndpoint): NativeEndpoint {
  if (e.port !== undefined || e.androidFd !== undefined) {
    throw new UnsupportedError('Browser serial handles and Android file descriptors are unavailable on HarmonyOS');
  }
  return { kind: 4, path: e.path, baudRate: e.baudRate, dataBits: e.dataBits, stopBits: e.stopBits,
    parity: parities.indexOf(e.parity ?? SerialParity.None), flowControl: serialFlows.indexOf(e.flowControl ?? SerialFlowControl.None),
    vid: e.vid, pid: e.pid, ringCapacity: e.ringCapacity };
}

function tcpEndpoint(e: TcpEndpoint): NativeEndpoint {
  return { kind: 5, host: e.host, port: e.port, enableNagle: e.nodelay === false,
    disableKeepalive: e.keepalive === null, keepaliveIdleSeconds: e.keepalive?.idleSecs,
    keepaliveIntervalSeconds: e.keepalive?.intervalSecs, keepaliveRetries: e.keepalive?.retries,
    connectTimeoutMs: e.connectTimeoutMs, ringCapacity: e.readBufferCapacity ?? e.ringCapacity,
    recvBufferSize: e.recvBufferSize, sendBufferSize: e.sendBufferSize,
    overflowPolicy: overflow.indexOf(e.overflowPolicy ?? OverflowPolicy.Default), bind: napiBinding(e.bind), wifi: napiWifi(e.wifi) };
}

function udpEndpoint(e: UdpEndpoint | UdpListenEndpoint): NativeEndpoint {
  return { kind: 6, host: e.remoteHost, port: e.remotePort, localPort: e.localPort, maxDatagramSize: e.maxDatagramSize,
    broadcast: e.broadcast, multicastGroup: e.multicastGroup, bind: napiBinding(e.bind), wifi: napiWifi(e.wifi) };
}

export function napiEndpoint(endpoint: Endpoint): NativeEndpoint {
  switch (endpoint.transport) {
    case Transport.Ble: return bleEndpoint(endpoint as BleEndpoint);
    case Transport.Classic: return classicEndpoint(endpoint as ClassicEndpoint);
    case Transport.Usb: return usbEndpoint(endpoint as UsbEndpoint);
    case Transport.Serial: return serialEndpoint(endpoint as SerialEndpoint);
    case Transport.Net: {
      const net = endpoint as TcpEndpoint | UdpEndpoint | UdpListenEndpoint;
      return net.protocol === NetProtocol.Tcp ? tcpEndpoint(net as TcpEndpoint) : udpEndpoint(net as UdpEndpoint | UdpListenEndpoint);
    }
    default: throw new InvalidArgumentError('Open requires a concrete transport');
  }
}

function udpProbe(probe: UdpProbeSpec): NativeUdpProbe {
  const target = probe.target;
  let kind = UdpProbeKind.Unicast;
  let host: string | undefined;
  let maxHosts: number | undefined;
  if (typeof target === 'string') {
    host = target;
  } else {
    kind = target.kind;
    if (kind === UdpProbeKind.Multicast || kind === UdpProbeKind.Unicast) {
      host = (target as HostProbeTarget).host;
    } else if (kind === UdpProbeKind.DirectedBroadcast) {
      host = (target as DirectedBroadcastProbeTarget).cidr;
    } else if (kind === UdpProbeKind.HostSweep) {
      const sweep = target as HostSweepProbeTarget;
      host = sweep.cidr;
      maxHosts = sweep.maxHosts;
    }
  }
  return { target: probeKinds.indexOf(kind), host: host, maxHosts: maxHosts, port: probe.port, payload: probe.payload,
    responsePort: probe.localPort ?? probe.responsePort, intervalMs: probe.intervalMs ?? 1000, startAfterMs: probe.startAfterMs };
}

function tcpCandidate(candidate: TcpDiscoveryCandidate): NativeTcpCandidate {
  return { host: candidate.host, port: candidate.port };
}

export function napiNetDiscovery(options: NetDiscoveryOptions | undefined, interactive: boolean, defer: boolean): NativeNetDiscovery {
  return { bind: napiBinding(options?.bind), mdnsDestination: options?.mdnsDestination,
    mdnsServiceTypes: options?.mdnsServiceTypes?.slice(), tcpCandidates: options?.tcpCandidates?.map(tcpCandidate),
    udpProbes: options?.udpProbes?.map(udpProbe), interactive: interactive,
    repeatResponses: options?.deduplicateResponses === false, stopUdpOnFirstMatch: options?.stopUdpOnFirstMatch,
    deferUdpMatch: defer };
}
