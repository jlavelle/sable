"""Native clicks, drags and wheel events for private Sway via wlr-virtual-pointer v1.

A headless seat starts without a pointer. Sway can accept a cursor command
without the application ever receiving the press. Binding a virtual pointer
advertises the device to the application before the first motion.
"""
import os
from pathlib import Path
import socket
import struct
import time


def private_display():
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", "")).resolve()
    display = (runtime / os.environ.get("WAYLAND_DISPLAY", "")).resolve()
    ipc = Path(os.environ.get("SWAYSOCK", "")).resolve()
    if (os.environ.get("SABLE_HEADLESS_SWAY") != "1"
            or not runtime.name.startswith("sable-sway.")
            or ipc != runtime / "sway.sock"
            or display.parent != runtime or not display.name.startswith("wayland-")
            or not display.is_socket() or not ipc.is_socket()):
        raise RuntimeError("Native pointer events require scripts/headless-sway and its private display")
    return str(display)


def words(*values):
    return struct.pack(f"={len(values)}I", *values)


def click(display, viewport, point, count):
    """Send one or two presses at the same physical location."""
    perform(display, viewport, {"double_click_at" if count == 2 else "click_at": point, "point": point})


def perform(display, viewport, gesture):
    # Wayland's native-endian wire format. This client uses only display,
    # registry, callback and virtual-pointer objects. No FDs or extensions.
    with socket.socket(socket.AF_UNIX) as client, client.makefile("rb") as events:
        client.settimeout(3)
        client.connect(display)

        def send(object_id, opcode, payload=b""):
            header = words(object_id, (len(payload) + 8) << 16 | opcode)
            client.sendall(header + payload)

        def read(size):
            data = events.read(size)
            if len(data) != size:
                raise RuntimeError("Pointer connection closed by Sway")
            return data

        def sync(callback):
            advertised = []
            send(1, 0, words(callback))  # wl_display.sync
            while True:
                source, header = struct.unpack("=II", read(8))
                data = read((header >> 16) - 8)
                opcode = header & 0xffff
                if source == callback:
                    return advertised
                if source == 1 and opcode == 0:
                    raise RuntimeError(f"Wayland pointer protocol error {data[12:]!r}")
                if source == 2 and opcode == 0:  # wl_registry.global
                    advertised.append(data)

        send(1, 1, words(2))  # wl_display.get_registry
        interface = b"zwlr_virtual_pointer_manager_v1\0"
        manager = next((data for data in sync(3) if data[8:8 + len(interface)] == interface), None)
        if manager is None:
            raise RuntimeError("Private Sway lacks the virtual pointer protocol")
        # Reuse the global's name and padded interface string. Bind version 1.
        send(2, 0, manager[:-4] + words(1, 4))
        send(4, 0, words(0, 5))  # create_virtual_pointer on the default seat
        sync(6)
        time.sleep(0.20)  # GPUI must bind the new seat capability.

        def frame(opcode, *values):
            stamp = int(time.monotonic() * 1000) & 0xffffffff
            send(5, opcode, words(stamp, *values))
            send(5, 4)  # frame
            time.sleep(0.075)

        def move(point):
            # Zoom can leave a fraction of a pixel in the size of the window.
            frame(1, *(round(value * 100) for value in (*point, *viewport)))  # motion_absolute

        if "drag" in gesture:
            start, *path = gesture["points"]
            move(start)
            frame(2, 0x110, 1)  # BTN_LEFT pressed
            for point in path:
                move(point)
            frame(2, 0x110, 0)
        elif "wheel" in gesture:
            move(gesture["point"])
            # A continuous axis event alone can leave the app stationary.
            # Send a discrete vertical wheel with a signed distance and step count.
            steps = gesture["wheel"]["steps"]
            send(5, 5, words(0))  # axis_source wheel
            frame(7, 0, (steps * 10 * 256) & 0xffffffff, steps & 0xffffffff)
        else:
            move(gesture["point"])
            for _ in range(2 if "double_click_at" in gesture else 1):
                frame(2, 0x110, 1)
                frame(2, 0x110, 0)
        sync(7)
