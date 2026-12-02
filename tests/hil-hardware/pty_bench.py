"""Linux PTY loopback with an actual master-side hangup."""

from contextlib import contextmanager
import errno
import os
from queue import Empty, Full, Queue
import select
from threading import Condition, Event, Thread
from time import perf_counter_ns
import tty

from resources import process_resources
from scenarios import Cut, Disconnected, OCTETS, require


class Subscription:
    def __init__(self):
        self.items = Queue(maxsize=256)

    def push(self, value):
        try:
            self.items.put_nowait(value)
        except Full:
            # Keep the new event. The frame checker detects the missing prefix.
            try:
                self.items.get_nowait()
            except Empty:
                pass
            self.items.put_nowait(value)

    def get(self, timeout):
        try:
            return self.items.get(timeout=timeout)
        except Empty:
            raise TimeoutError("no watch event") from None




class PtyChannel:
    def __init__(self, path, master):
        self.fd = os.open(path, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
        self.master = master
        self.condition = Condition()
        self.buffer = bytearray()
        self.watches = []
        self.states = []
        self.disconnected = False
        self.stopping = Event()
        self.fault_armed = Event()
        self.peer_received = Event()
        self.hung_up = Event()
        self.peer_count = 0
        self.peer_error = None

    def start(self):
        self.receiver = Thread(target=self._receive, daemon=True)
        self.peer = Thread(target=self._echo, daemon=True)
        self.receiver.start()
        self.peer.start()

    @contextmanager
    def watch(self):
        with self._subscribe(self.watches) as subscriber:
            yield subscriber

    @contextmanager
    def watch_state(self):
        with self._subscribe(self.states, "Connected") as subscriber:
            yield subscriber

    @contextmanager
    def _subscribe(self, subscribers, initial=None):
        sub = Subscription()
        with self.condition:
            if initial:
                sub.push("Disconnected" if self.disconnected else initial)
            subscribers.append(sub)
        try:
            yield sub
        finally:
            with self.condition:
                subscribers.remove(sub)

    def _disconnect(self):
        with self.condition:
            if not self.disconnected:
                self.disconnected = True
                self.condition.notify_all()
                for sub in self.states:
                    sub.push("Disconnected")

    def _receive(self):
        try:
            while not self.stopping.is_set():
                if not select.select([self.fd], [], [], 0.02)[0]:
                    continue
                try:
                    chunk = os.read(self.fd, 65536)
                except BlockingIOError:
                    continue
                if not chunk:
                    break
                with self.condition:
                    self.buffer.extend(chunk)
                    self.condition.notify_all()
                    for sub in self.watches:
                        sub.push(chunk)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
        finally:
            self._disconnect()

    def _echo(self):
        try:
            while not self.stopping.is_set():
                if not select.select([self.master], [], [], 0.02)[0]:
                    continue
                try:
                    chunk = os.read(self.master, 65536)
                except BlockingIOError:
                    continue
                if self.fault_armed.is_set():
                    start = self.peer_count
                    sample = OCTETS * ((start + len(chunk) + 255) // 256)
                    require(chunk == sample[start:start + len(chunk)], "fixture received a corrupt prefix")
                    self.peer_count += len(chunk)
                    if self.peer_count >= len(OCTETS):
                        self.peer_received.set()
                        return
                else:
                    self._write_fd(self.master, memoryview(chunk), stop=self.stopping)
        except Exception as error:
            self.peer_error = error
            self.peer_received.set()

    @staticmethod
    def _write_fd(fd, data, stop):
        while data and not stop.is_set():
            if select.select([], [fd], [], 0.02)[1]:
                try:
                    data = data[os.write(fd, data):]
                except BlockingIOError:
                    continue

    def write(self, data):
        data = memoryview(data)
        written = 0
        fault = self.fault_armed.is_set()
        while written < len(data):
            try:
                if select.select([], [self.fd], [], 0.02)[1]:
                    until = len(OCTETS) if fault and written < len(OCTETS) else len(data)
                    written += os.write(self.fd, data[written:until])
                    if fault and written == len(OCTETS) and not self.hung_up.wait(5):
                        raise TimeoutError("PTY fixture did not hang up")
            except BlockingIOError:
                continue
            except OSError as error:
                if error.errno in (errno.EIO, errno.ENXIO):
                    self._disconnect()
                    raise Disconnected(written) from error
                raise
        return written

    def read_exact(self, length, timeout):
        with self.condition:
            ready = self.condition.wait_for(
                lambda: len(self.buffer) >= length or self.disconnected, timeout)
            if not ready:
                raise TimeoutError("PTY readExact timed out")
            if len(self.buffer) < length:
                raise Disconnected()
            result = bytes(self.buffer[:length])
            del self.buffer[:length]
            return result

    def cut(self, timeout):
        require(self.peer_received.wait(timeout), "PTY peer never received the fault prefix")
        if self.peer_error:
            raise self.peer_error
        self.peer.join(timeout)
        require(not self.peer.is_alive(), "PTY peer did not stop reading")
        timestamp = perf_counter_ns()
        os.close(self.master)
        self.master = None
        self.hung_up.set()
        return Cut(timestamp, self.peer_count)

    def close(self):
        self.stopping.set()
        self.receiver.join()
        self.peer.join()
        os.close(self.fd)
        if self.master is not None:
            os.close(self.master)
        self.hung_up.set()


class PtyBench:
    platform = "Linux"
    vid_pid = None

    @contextmanager
    def open(self):
        master, slave = os.openpty()
        try:
            tty.setraw(slave)
            os.set_blocking(master, False)
            channel = PtyChannel(os.ttyname(slave), master)
        except BaseException:
            os.close(master)
            raise
        finally:
            os.close(slave)
        channel.start()
        try:
            yield channel
        finally:
            channel.close()

    def prepare_fault(self, channel, size):
        channel.fault_armed.set()

    def cut(self, channel, timeout):
        return channel.cut(timeout)

    def restore(self, timeout):
        pass

    def resources(self):
        return process_resources()
