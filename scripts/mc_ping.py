#!/usr/bin/env python3
"""Minecraft Java status ping against a server listening on 127.0.0.1:25565.

Speaks the vanilla protocol: varint-length-framed packets, handshake
(0x00, next-state=1), status request (0x00), reads the JSON status
response, then sends the ping (0x01, long payload) and expects the pong.
"""
import json
import socket
import struct
import sys

HOST, PORT = "127.0.0.1", 25565
PROTO = 763  # 1.20.4 protocol id; 26.3 server accepts handshake then reports its own


def varint(n: int) -> bytes:
    out = b""
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out += bytes([b | 0x80])
        else:
            out += bytes([b])
            return out


def read_varint(sock) -> int:
    n, shift = 0, 0
    while True:
        b = sock.recv(1)
        if not b:
            raise EOFError("closed while reading varint")
        b = b[0]
        n |= (b & 0x7F) << shift
        if not (b & 0x80):
            return n
        shift += 7
        if shift > 32:
            raise ValueError("varint too long")


def framed(payload: bytes) -> bytes:
    return varint(len(payload)) + payload


def read_framed(sock) -> bytes:
    ln = read_varint(sock)
    data = b""
    while len(data) < ln:
        chunk = sock.recv(ln - len(data))
        if not chunk:
            raise EOFError("closed mid-frame")
        data += chunk
    return data


def handshake(next_state: int) -> bytes:
    body = varint(0x00) + varint(PROTO) + varint(len(HOST)) + HOST.encode() + struct.pack(">H", PORT) + varint(next_state)
    return framed(body)


def main():
    s = socket.create_connection((HOST, PORT), timeout=15)
    s.settimeout(15)
    s.sendall(handshake(1))
    s.sendall(framed(varint(0x00)))  # status request

    resp = read_framed(s)
    pid_len, np = 0, 0  # decode packet id varint
    while True:
        b = resp[np]
        pid_len |= (b & 0x7F) << (7 * np)
        np += 1
        if not (b & 0x80):
            break
    body = resp[np:]
    status = json.loads(body.decode())
    print("== STATUS RESPONSE ==")
    print(json.dumps(status, indent=1)[:900])

    # ping/pong
    import time
    t = int(time.time() * 1000) & 0x7FFFFFFFFFFFFFFF
    s.sendall(framed(varint(0x01) + struct.pack(">q", t)))
    pong = read_framed(s)
    # strip packet id varint
    i, v = 0, 0
    while True:
        b = pong[i]
        v |= (b & 0x7F) << (7 * i)
        i += 1
        if not (b & 0x80):
            break
    tt = struct.unpack(">q", pong[i:i + 8])[0]
    print("== PONG roundtrip:", tt == t, f"({tt - t} ms)")
    s.close()
    print("== PING COMPLETE")


if __name__ == "__main__":
    sys.exit(main())
