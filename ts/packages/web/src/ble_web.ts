import { withBleCapability } from "./ble-capability.js";
import { canonicalBleUuid, deviceText, selectBleCandidate } from "@allbluex/core";
import { connectError } from "./open-attempt.js";
import {
  throwIfAborted,
  DisconnectedError,
  InvalidArgumentError,
  NotFoundError,
  UnsupportedError,
  type ALLBlueDevice,
  type BleEndpoint,
  type WriteMode,
  type WriteOptions,
} from "@allbluex/core";
import {
  WebALLBlueChannel,
  type WebPacketWriter,
  type WebTransportAdapter,
  type WebTransportCallbacks,
} from "./web_channel.js";
import {
  copyBuffer,
  getWebNavigator,
  mapWebError,
  normalizeUuid,
  raceAbort,
  toArrayBuffer,
  type WebBluetoothCharacteristic,
  type WebBluetoothDevice,
  type WebBluetoothGattServer,
  type WebBluetoothService,
} from "./web_types.js";

export const IVT_SERVICE_UUID = "0000ff00-0000-1000-8000-00805f9b34fb";
export const IVT_NOTIFY_UUID = "0000ff01-0000-1000-8000-00805f9b34fb";
export const IVT_WRITE_UUID = "0000ff02-0000-1000-8000-00805f9b34fb";
export const IVT_FLOW_UUID = "0000ff03-0000-1000-8000-00805f9b34fb";

export const FSC_SERVICE_UUID = "49535343-fe7d-4ae5-8fa9-9fafd205e455";
export const FSC_WRITE_UUID = "49535343-8841-43f4-a8d4-ecbe34729bb3";
export const FSC_NOTIFY_UUID = "49535343-1e4d-4bd9-ba61-23c647249616";
export const FSC_COMBINED_UUID = "49535343-aca3-481c-91ec-d85e28a60318";

interface ResolvedBleHandles {
  readonly serviceUuid: string;
  readonly writeChar: WebBluetoothCharacteristic;
  readonly notifyChar: WebBluetoothCharacteristic | undefined;
  readonly flowChar: WebBluetoothCharacteristic | undefined;
  readonly defaultWriteMode: WriteMode;
  readonly initialMaxPacketSize: number;
}

async function tryGetService(
  server: WebBluetoothGattServer,
  uuid: string,
): Promise<WebBluetoothService | undefined> {
  try {
    return await server.getPrimaryService(normalizeUuid(uuid));
  } catch {
    return undefined;
  }
}

async function tryGetCharacteristic(
  service: WebBluetoothService,
  uuid: string,
): Promise<WebBluetoothCharacteristic | undefined> {
  try {
    return await service.getCharacteristic(normalizeUuid(uuid));
  } catch {
    return undefined;
  }
}

async function resolveIvtService(
  service: WebBluetoothService,
  endpoint: BleEndpoint,
): Promise<ResolvedBleHandles> {
  const writeUuid = endpoint.writeUuid ? normalizeUuid(endpoint.writeUuid) : IVT_WRITE_UUID;
  const notifyUuid = endpoint.notifyUuid ? normalizeUuid(endpoint.notifyUuid) : IVT_NOTIFY_UUID;
  const flowUuid = endpoint.flowUuid ? normalizeUuid(endpoint.flowUuid) : IVT_FLOW_UUID;

  const writeChar = await tryGetCharacteristic(service, writeUuid);
  if (!writeChar) {
    throw new NotFoundError(`BLE write characteristic ${writeUuid} not found`);
  }
  const notifyChar = await tryGetCharacteristic(service, notifyUuid);
  const flowChar = await tryGetCharacteristic(service, flowUuid);

  // When FF03 is absent on an FF00 peripheral, automatically fall back to Chunked mode.
  const hasFlow = flowChar !== undefined;
  let defaultWriteMode: WriteMode;
  if (endpoint.writeMode && endpoint.writeMode !== "default") {
    defaultWriteMode =
      endpoint.writeMode === "ivt-ff03" && !hasFlow ? "chunked" : endpoint.writeMode;
  } else {
    defaultWriteMode = hasFlow ? "ivt-ff03" : "chunked";
  }

  return {
    serviceUuid: service.uuid,
    writeChar,
    notifyChar,
    flowChar,
    defaultWriteMode,
    initialMaxPacketSize: hasFlow ? 512 : 20,
  };
}

async function resolveFscService(
  service: WebBluetoothService,
  endpoint: BleEndpoint,
): Promise<ResolvedBleHandles> {
  const writeUuid = normalizeUuid(endpoint.writeUuid ?? FSC_WRITE_UUID);
  const notifyUuid = normalizeUuid(endpoint.notifyUuid ?? FSC_NOTIFY_UUID);
  const splitWrite = await tryGetCharacteristic(service, writeUuid);
  const splitNotify = notifyUuid === writeUuid ? splitWrite : await tryGetCharacteristic(service, notifyUuid);
  const combined = splitWrite && splitNotify ? undefined : await tryGetCharacteristic(service, FSC_COMBINED_UUID);
  const writeChar = combined ?? splitWrite;
  if (!writeChar) throw new NotFoundError("FSC UART write characteristic not found");
  return {
    serviceUuid: service.uuid,
    writeChar,
    notifyChar: combined ?? splitNotify,
    flowChar: undefined,
    defaultWriteMode:
      endpoint.writeMode && endpoint.writeMode !== "default" ? endpoint.writeMode : "chunked",
    initialMaxPacketSize: endpoint.overrideChunkSize ?? 20,
  };
}

async function resolveCustomService(
  server: WebBluetoothGattServer,
  endpoint: BleEndpoint,
): Promise<ResolvedBleHandles> {
  if (!endpoint.serviceUuid || !endpoint.writeUuid) {
    throw new InvalidArgumentError("Custom BLE profile requires serviceUuid and writeUuid");
  }
  const service = await tryGetService(server, endpoint.serviceUuid);
  if (!service) {
    throw new NotFoundError(`BLE custom service ${endpoint.serviceUuid} not found`);
  }
  const writeChar = await tryGetCharacteristic(service, endpoint.writeUuid);
  if (!writeChar) {
    throw new NotFoundError(`BLE custom write characteristic ${endpoint.writeUuid} not found`);
  }
  const notifyChar = endpoint.notifyUuid
    ? normalizeUuid(endpoint.notifyUuid) === normalizeUuid(endpoint.writeUuid)
      ? writeChar
      : await tryGetCharacteristic(service, endpoint.notifyUuid)
    : undefined;
  const flowChar = endpoint.flowUuid
    ? await tryGetCharacteristic(service, endpoint.flowUuid)
    : undefined;
  const defaultWriteMode: WriteMode =
    endpoint.writeMode && endpoint.writeMode !== "default"
      ? endpoint.writeMode
      : endpoint.customFlow
        ? "custom-flow"
        : "chunked";

  return {
    serviceUuid: service.uuid,
    writeChar,
    notifyChar,
    flowChar,
    defaultWriteMode,
    initialMaxPacketSize: endpoint.customFlow?.initialMtu ?? endpoint.overrideChunkSize ?? 512,
  };
}

async function resolveBleHandles(
  server: WebBluetoothGattServer,
  endpoint: BleEndpoint,
): Promise<ResolvedBleHandles> {
  const profile = endpoint.profile ?? "auto";
  if (profile === "auto" && !endpoint.serviceUuid && endpoint.profileCandidates?.length) {
    if (!server.getPrimaryServices) throw new UnsupportedError("GATT service enumeration unavailable");
    const services = await server.getPrimaryServices();
    const h = await selectBleCandidate(endpoint.profileCandidates, services.map(service => ({
      uuid: service.uuid, characteristics: async () => {
        if (!service.getCharacteristics) throw new UnsupportedError("GATT characteristic enumeration unavailable");
        return service.getCharacteristics();
      },
    })), endpoint.writeWithResponse);
    const ivt = canonicalBleUuid(h.serviceId) === IVT_SERVICE_UUID && h.flow && canonicalBleUuid(h.flow.uuid) === IVT_FLOW_UUID;
    return { serviceUuid: h.serviceId, writeChar: h.write, notifyChar: h.input, flowChar: h.flow,
      defaultWriteMode: endpoint.writeMode && endpoint.writeMode !== "default" ? endpoint.writeMode : ivt ? "ivt-ff03" : "chunked",
      initialMaxPacketSize: endpoint.overrideChunkSize ?? 20 };
  }
  if (profile === "custom") {
    return resolveCustomService(server, endpoint);
  }
  if (profile === "ivt-ff00") {
    const service = await tryGetService(server, endpoint.serviceUuid ?? IVT_SERVICE_UUID);
    if (!service) {
      throw new NotFoundError("IVT FF00 BLE service not found");
    }
    return resolveIvtService(service, endpoint);
  }
  if (profile === "fsc-uart") {
    const service = await tryGetService(server, endpoint.serviceUuid ?? FSC_SERVICE_UUID);
    if (!service) {
      throw new NotFoundError("FSC UART BLE service not found");
    }
    return resolveFscService(service, endpoint);
  }
  // Auto profile: probe custom serviceUuid if provided, then IVT FF00, then FSC UART.
  if (endpoint.serviceUuid) {
    const norm = normalizeUuid(endpoint.serviceUuid);
    if (norm === IVT_SERVICE_UUID) {
      const ivt = await tryGetService(server, IVT_SERVICE_UUID);
      if (ivt) return resolveIvtService(ivt, endpoint);
    } else if (norm === FSC_SERVICE_UUID) {
      const fsc = await tryGetService(server, FSC_SERVICE_UUID);
      if (fsc) return resolveFscService(fsc, endpoint);
    } else if (endpoint.writeUuid) {
      return resolveCustomService(server, endpoint);
    }
  }
  const ivt = await tryGetService(server, IVT_SERVICE_UUID);
  if (ivt) {
    return resolveIvtService(ivt, endpoint);
  }
  const fsc = await tryGetService(server, FSC_SERVICE_UUID);
  if (fsc) {
    return resolveFscService(fsc, endpoint);
  }
  throw new NotFoundError("No supported BLE GATT profile found on peripheral");
}

class WebBleAdapter implements WebTransportAdapter {
  readonly initialMaxPacketSize: number;
  readonly defaultWriteMode: WriteMode;
  readonly overrideChunkSize: number | undefined;

  private readonly useWriteWithResponse: boolean;
  private onFlowEvent: ((event: Event) => void) | undefined;
  private onNotifyEvent: ((event: Event) => void) | undefined;
  private onDisconnectEvent: (() => void) | undefined;
  private closed = false;
  readonly lifetime = new AbortController();
  peerLimit?: number;
  readonly writeTiming: BleEndpoint;

  constructor(
    private readonly device: WebBluetoothDevice,
    private readonly handles: ResolvedBleHandles,
    endpoint: BleEndpoint,
  ) {
    this.writeTiming = endpoint;
    this.initialMaxPacketSize = handles.initialMaxPacketSize;
    this.defaultWriteMode = handles.defaultWriteMode;
    this.overrideChunkSize = endpoint.overrideChunkSize;
    const props = handles.writeChar.properties;
    if (endpoint.writeWithResponse !== undefined) {
      this.useWriteWithResponse = endpoint.writeWithResponse;
    } else if (props && !props.writeWithoutResponse && props.write) {
      this.useWriteWithResponse = true;
    } else {
      this.useWriteWithResponse = false;
    }
  }

  profileInfo() {
    const h = this.handles;
    return { serviceUuid: canonicalBleUuid(h.serviceUuid), writeUuid: canonicalBleUuid(h.writeChar.uuid),
      ...(h.notifyChar && { notifyUuid: canonicalBleUuid(h.notifyChar.uuid) }),
      ...(h.flowChar && { flowUuid: canonicalBleUuid(h.flowChar.uuid) }),
      writeWithResponse: this.useWriteWithResponse, writeMode: this.defaultWriteMode };
  }
  async start(callbacks: WebTransportCallbacks): Promise<void> {
    this.onDisconnectEvent = () => {
      this.lifetime.abort();
      callbacks.onDisconnected({ kind: "bluetoothLinkLost" });
    };
    this.device.addEventListener("gattserverdisconnected", this.onDisconnectEvent);

    // Enable flow-control CCCD (e.g. FF03) strictly BEFORE data notify CCCD (e.g. FF01).
    if (this.handles.flowChar) {
      this.onFlowEvent = event => {
        const target = event.target as WebBluetoothCharacteristic | null;
        if (target?.value && target.value.byteLength > 0) {
          const bytes = copyBuffer(target.value);
          if (bytes[0] === 2 && bytes.length >= 3 && (bytes[1] || bytes[2])) this.peerLimit = bytes[1] | bytes[2] << 8;
          callbacks.onFlowControl(bytes);
        }
      };
      this.handles.flowChar.addEventListener("characteristicvaluechanged", this.onFlowEvent);
      await this.handles.flowChar.startNotifications();
    }

    if (this.handles.notifyChar) {
      this.onNotifyEvent = event => {
        const target = event.target as WebBluetoothCharacteristic | null;
        if (target?.value) {
          callbacks.onData(copyBuffer(target.value), {
            serviceUuid: normalizeUuid(this.handles.serviceUuid),
            characteristicUuid: normalizeUuid(target.uuid),
          });
        }
      };
      this.handles.notifyChar.addEventListener("characteristicvaluechanged", this.onNotifyEvent);
      await this.handles.notifyChar.startNotifications();
    }
  }

  async prepareWrite({ characteristicUuid, withResponse }: WriteOptions, signal: AbortSignal): Promise<WebPacketWriter> {
    let char = this.handles.writeChar;
    if (characteristicUuid !== undefined && canonicalBleUuid(characteristicUuid) !== canonicalBleUuid(char.uuid)) {
      const gatt = this.device.gatt;
      if (!gatt?.connected) throw new DisconnectedError("Bluetooth device disconnected");
      try {
        const service = await raceAbort(signal, gatt.getPrimaryService(this.handles.serviceUuid));
        char = await raceAbort(signal, service.getCharacteristic(canonicalBleUuid(characteristicUuid)));
      } catch (error) { throw mapWebError(error, "Web Bluetooth characteristic unavailable"); }
    }
    const response = withResponse ?? (char === this.handles.writeChar
      ? this.useWriteWithResponse : Boolean(char.properties?.write && !char.properties?.writeWithoutResponse));
    const explicit = withResponse !== undefined || characteristicUuid !== undefined;
    const preferred = response ? char.writeValueWithResponse : char.writeValueWithoutResponse;
    const supportsPreferred = response ? char.properties?.write : char.properties?.writeWithoutResponse;
    let confirmation: WebPacketWriter["confirmation"] = response ? "peerAcknowledged" : "osAccepted";
    let write = supportsPreferred === false && explicit ? undefined : preferred;
    if (!write && !explicit) {
      if (!response && char.writeValueWithResponse) {
        confirmation = "peerAcknowledged";
        write = char.writeValueWithResponse;
      } else {
        confirmation = "driverAccepted";
        write = char.writeValue;
      }
    }
    if (!write) throw new UnsupportedError("Web Bluetooth characteristic does not support the requested write property");
    const submit = write.bind(char);
    return {
      confirmation,
      async sendPacket(slice, lifetime, beforeSubmit) {
        throwIfAborted(beforeSubmit);
        try { await raceAbort(lifetime, submit(toArrayBuffer(slice))); }
        catch (error) { throw mapWebError(error, "Web Bluetooth characteristic write failed"); }
      },
    };
  }

  async sendPacket(slice: Uint8Array, lifetime?: AbortSignal, beforeSubmit?: AbortSignal): Promise<void> {
    const writer = await this.prepareWrite({}, beforeSubmit ?? this.lifetime.signal);
    await writer.sendPacket(slice, lifetime, beforeSubmit);
  }

  async close(): Promise<void> {
    if (this.closed) {
      return;
    }
    this.closed = true;
    this.lifetime.abort();
    if (this.onFlowEvent && this.handles.flowChar) {
      this.handles.flowChar.removeEventListener("characteristicvaluechanged", this.onFlowEvent);
      await this.handles.flowChar.stopNotifications().catch(() => {});
    }
    if (this.onNotifyEvent && this.handles.notifyChar) {
      this.handles.notifyChar.removeEventListener("characteristicvaluechanged", this.onNotifyEvent);
      await this.handles.notifyChar.stopNotifications().catch(() => {});
    }
    if (this.onDisconnectEvent) {
      this.device.removeEventListener("gattserverdisconnected", this.onDisconnectEvent);
    }
    if (this.device.gatt?.connected) {
      this.device.gatt.disconnect();
    }
  }
}

export function bleChooserOptions(endpoint: BleEndpoint) {
  const optionalServices = new Set<string>([IVT_SERVICE_UUID, FSC_SERVICE_UUID]);
  for (const id of endpoint.optionalServices ?? []) optionalServices.add(canonicalBleUuid(id));
  const candidateIds = endpoint.profileCandidates?.filter(c => c.service.kind === "exact").map(c => canonicalBleUuid(c.service.value)) ?? [];
  for (const id of candidateIds) optionalServices.add(id);
  if (endpoint.serviceUuid) {
    optionalServices.add(normalizeUuid(endpoint.serviceUuid));
  }
  const filters: Array<{ services?: string[] }> = [];
  if (endpoint.profile === "custom" && endpoint.serviceUuid) {
    filters.push({ services: [normalizeUuid(endpoint.serviceUuid)] });
  } else if (endpoint.profile === "ivt-ff00") {
    filters.push({ services: [normalizeUuid(endpoint.serviceUuid ?? IVT_SERVICE_UUID)] });
  } else if (endpoint.profile === "fsc-uart") {
    filters.push({ services: [normalizeUuid(endpoint.serviceUuid ?? FSC_SERVICE_UUID)] });
  } else if (endpoint.serviceUuid) {
    filters.push({ services: [normalizeUuid(endpoint.serviceUuid)] });
  } else {
    for (const id of new Set([IVT_SERVICE_UUID, FSC_SERVICE_UUID, ...candidateIds, ...(endpoint.optionalServices ?? []).map(canonicalBleUuid)])) {
      filters.push({ services: [id] });
    }
  }

  return {
    ...(endpoint.acceptAllDevices ? { acceptAllDevices: true } : { filters }),
    optionalServices: Array.from(optionalServices),
  };
}

export async function openWebBle(
  endpoint: BleEndpoint,
  device: WebBluetoothDevice,
  signal?: AbortSignal,
): Promise<WebALLBlueChannel> {
  if (!device.gatt) {
    throw new UnsupportedError("Selected Web Bluetooth device does not expose GATT");
  }
  for (const value of [endpoint.interChunkDelayMs, endpoint.writeStallTimeoutMs]) {
    if (value !== undefined && (!Number.isSafeInteger(value) || value < 0 || value > 2147483647)) throw new InvalidArgumentError("Invalid BLE write timing");
  }
  if (endpoint.preferredMtu !== undefined && (!Number.isInteger(endpoint.preferredMtu) || endpoint.preferredMtu < 23 || endpoint.preferredMtu > 517)) {
    throw new InvalidArgumentError("preferredMtu must be an ATT MTU between 23 and 517");
  }
  let server: WebBluetoothGattServer;
  try {
    server = await device.gatt.connect();
  } catch (error) {
    throw connectError(error, "Failed to connect to Web Bluetooth GATT server");
  }
  let handles: ResolvedBleHandles;
  try {
    throwIfAborted(signal);
    handles = await resolveBleHandles(server, endpoint);
    throwIfAborted(signal);
  } catch (error) {
    server.disconnect();
    throw mapWebError(error, "Failed to resolve BLE GATT services");
  }
  const adapter = new WebBleAdapter(device, handles, endpoint);
  const createOpts: {
    ringCapacity?: number;
    writeMode?: WriteMode;
    overrideChunkSize?: number;
    customFlow?: NonNullable<BleEndpoint["customFlow"]>;
  } = {
    writeMode: handles.defaultWriteMode,
  };
  if (endpoint.ringCapacity !== undefined) createOpts.ringCapacity = endpoint.ringCapacity;
  if (endpoint.overrideChunkSize !== undefined) {
    createOpts.overrideChunkSize = endpoint.overrideChunkSize;
  }
  if (endpoint.customFlow !== undefined) createOpts.customFlow = endpoint.customFlow;

  try {
    const channel = await WebALLBlueChannel.create(adapter, createOpts);
    return withBleCapability(channel, server, adapter.lifetime.signal, adapter.profileInfo(), () => adapter.peerLimit, endpoint.overrideChunkSize);
  } catch (error) {
    await adapter.close().catch(() => {});
    throw mapWebError(error, "Failed to initialize Web Bluetooth channel");
  }
}

export async function listWebBleDevices(): Promise<ALLBlueDevice[]> {
  const bluetooth = getWebNavigator().bluetooth;
  if (!bluetooth || typeof bluetooth.getDevices !== "function") {
    return [];
  }
  const devices = await bluetooth.getDevices();
  return devices.flatMap(device => {
    const row = advertisedDevice(device);
    return row ? [row] : [];
  });
}

export function advertisedDevice(device: WebBluetoothDevice,
  ad?: import("./web_types.js").WebAdvertisement): ALLBlueDevice | undefined {
  if ([device.id, ...(ad?.uuids ?? []), ...(ad?.serviceData?.keys() ?? [])]
    .some(id => id.includes("\0"))) return;
  const localName = deviceText(ad?.name);
  return {
    id: device.id,
    name: deviceText(device.name) ?? localName ?? null,
    transport: "ble",
    detail: {
      kind: "ble",
      rssi: ad?.rssi ?? 0,
      connectable: true,
      serviceUuids: [...(ad?.uuids ?? [])],
      manufacturerData: Array.from(ad?.manufacturerData ?? [], ([companyId, view]) =>
        ({ companyId, data: copyBuffer(view) })),
      ...(ad?.serviceData && { serviceData: Object.fromEntries(Array.from(ad.serviceData,
        ([key, view]) => [key, copyBuffer(view)])) }),
      ...(localName !== undefined && { localName }),
      ...(ad?.txPower !== undefined && { txPowerDbm: ad.txPower }),
    },
    toEndpoint: () => ({ transport: "ble", deviceId: device.id, device }),
  };
}
