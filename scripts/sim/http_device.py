# 화면 확인용 가짜 HTTP 장치 (127.0.0.1:8088). /cm?cmnd=Power%20ON 은 Tasmota 처럼 {"POWER":"ON"}, /metric 은 지표용 JSON.
import http.server, json, urllib.parse
state={"power":False}
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        u=urllib.parse.urlparse(self.path); q=urllib.parse.parse_qs(u.query)
        if u.path=="/cm":
            c=q.get("cmnd",[""])[0]
            if c.startswith("Power "): state["power"]= c.split()[1]=="ON"
            body={"POWER":"ON" if state["power"] else "OFF"}
        elif u.path=="/metric": body={"data":{"cpu":[12,34.5]}}
        else:
            self.send_response(404); self.end_headers(); return
        b=json.dumps(body).encode(); self.send_response(200); self.send_header("Content-Type","application/json"); self.end_headers(); self.wfile.write(b)
    def log_message(self,*a): pass
http.server.ThreadingHTTPServer(("127.0.0.1",8088),H).serve_forever()
