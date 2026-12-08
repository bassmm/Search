#!/usr/bin/env python3
"""Tiny probe server for shot-clear.sh: /set plants a cookie and a
localStorage value; /show reads both back into the page."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SHOW = """<!doctype html><title>show</title><body><h1 id=out>showpage-loading</h1><script>
var c = document.cookie || '';
var l = null;
try { l = localStorage.getItem('probe'); } catch (e) {}
document.getElementById('out').textContent =
  'cookie=[' + c + '] storage=[' + (l || '') + ']';
</script></body>"""

SET = """<!doctype html><title>set</title><body><h1>set-done</h1><script>
try { localStorage.setItem('probe', 'alive'); } catch (e) {}
</script></body>"""


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"
    def do_GET(self):
        if self.path.startswith("/set"):
            body = SET.encode()
            cookie = "probe=alive; Path=/"
        else:
            body = SHOW.encode()
            cookie = None
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        if cookie:
            self.send_header("Set-Cookie", cookie)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


ThreadingHTTPServer(("127.0.0.1", 8777), Handler).serve_forever()
