"""Generate uniform PNG fixtures for X11 rendering tests."""
import struct
import zlib


def png(rgb):
    def chunk(name, data):
        return (
            struct.pack(">I", len(data))
            + name
            + data
            + struct.pack(">I", zlib.crc32(name + data))
        )

    header = struct.pack(">IIBBBBB", 1024, 512, 8, 2, 0, 0, 0)
    data = zlib.compress((bytes(1) + rgb * 1024) * 512)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", data)
        + chunk(b"IEND", b"")
    )
