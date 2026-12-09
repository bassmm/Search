#!/usr/bin/env python3
"""Range-capable throttled file server for download probes.

Serves big.bin (patterned bytes) with Range support, throttled so a
download stays in progress long enough to pause. Logs each request
line (with Range header) to stderr.
"""
import os
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = sys.argv[2] if len(sys.argv) > 2 else "/tmp/range-root"
PATH = os.path.join(ROOT, "big.bin")
if not os.path.exists(PATH):
    os.makedirs(ROOT, exist_ok=True)
    data = bytes(i % 251 for i in range(1024)) * (20 * 1024)
    with open(PATH, "wb") as f:
        f.write(data)

CHUNK = 128 * 1024
DELAY = 0.08


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        sys.stderr.write("REQ %s %s\n" % (self.path, fmt % args))
        sys.stderr.flush()

    def do_GET(self):
        if self.path != "/big.bin":
            self.send_response(404)
            self.end_headers()
            return
        size = os.path.getsize(PATH)
        rng = self.headers.get("Range")
        start, status = 0, 200
        if rng and rng.startswith("bytes="):
            try:
                start = int(rng[6:].split("-")[0])
                status = 206
            except ValueError:
                start = 0
        sys.stderr.write("RANGE start=%d\n" % start)
        sys.stderr.flush()
        self.send_response(status)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(size - start))
        self.send_header("Accept-Ranges", "bytes")
        if status == 206:
            self.send_header("Content-Range", "bytes %d-%d/%d" % (start, size - 1, size))
        # Attachment disposition so WebKit treats it as a download.
        self.send_header("Content-Disposition", 'attachment; filename="big.bin"')
        self.end_headers()
        with open(PATH, "rb") as f:
            f.seek(start)
            remaining = size - start
            try:
                while remaining > 0:
                    block = f.read(min(CHUNK, remaining))
                    if not block:
                        break
                    self.wfile.write(block)
                    remaining -= len(block)
                    time.sleep(DELAY)
            except (BrokenPipeError, ConnectionResetError):
                pass


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
