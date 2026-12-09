#!/usr/bin/env python3
from http.server import BaseHTTPRequestHandler, HTTPServer
LOGIN = b"""<!doctype html><title>Sign in</title><h1>Sign in</h1>
<form method="post" action="/welcome">
<label>Username <input name="username" id="u" autocomplete="username"></label><br>
<label>Password <input name="password" id="p" type="password" autocomplete="current-password"></label><br>
<button type="submit">Sign in</button></form>"""
WELCOME = b"<!doctype html><title>Welcome</title><h1>Welcome back</h1>"
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        body = LOGIN if self.path.startswith("/login") else WELCOME
        self.send_response(200); self.send_header("Content-Type","text/html"); self.send_header("Content-Length",str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_POST(self):
        n = int(self.headers.get("Content-Length",0)); self.rfile.read(n)
        self.send_response(303); self.send_header("Location","/welcome"); self.end_headers()
    def log_message(self,*a): pass
HTTPServer(("127.0.0.1",8982),H).serve_forever()