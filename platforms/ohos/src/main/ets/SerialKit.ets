import { serialManager } from '@kit.BasicServicesKit';

// Load this adapter only after checking the API 19 serial capability.
export class SerialKit {
  available(): boolean {
    return typeof serialManager?.getPortList === 'function' && typeof serialManager.open === 'function' &&
      typeof serialManager.close === 'function' && typeof serialManager.getAttribute === 'function' &&
      typeof serialManager.setAttribute === 'function' && typeof serialManager.read === 'function' &&
      typeof serialManager.write === 'function';
  }

  getPortList(): Readonly<serialManager.SerialPort>[] {
    return serialManager.getPortList();
  }

  hasSerialRight(port: number): boolean {
    return serialManager.hasSerialRight(port);
  }

  requestSerialRight(port: number): Promise<boolean> {
    return serialManager.requestSerialRight(port);
  }

  open(port: number): void {
    serialManager.open(port);
  }

  close(port: number): void {
    serialManager.close(port);
  }

  setAttribute(port: number, baud: number, dataBits: number, parity: number, stopBits: number): void {
    const attr: serialManager.SerialAttribute = {
      baudRate: baud as serialManager.BaudRates,
      dataBits: dataBits as serialManager.DataBits,
      parity: parity as serialManager.Parity,
      stopBits: stopBits === 1 ? serialManager.StopBits.STOPBIT_1 : serialManager.StopBits.STOPBIT_2
    };
    serialManager.setAttribute(port, attr);
  }

  read(port: number, buffer: Uint8Array, timeout: number): Promise<number> {
    return serialManager.read(port, buffer, timeout);
  }

  write(port: number, buffer: Uint8Array, timeout: number): Promise<number> {
    return serialManager.write(port, buffer, timeout);
  }
}
