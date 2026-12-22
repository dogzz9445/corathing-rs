# 화면 확인용 가짜 TCP 장치 (127.0.0.1:5055). 'POWER ON/OFF', 'POWER?' 에 'POWER=ON T:21.5' 로 답하고, 나머지는 'ECHO …'.
import socketserver, threading
state={"power":False}
class H(socketserver.StreamRequestHandler):
    def handle(self):
        for line in self.rfile:
            t=line.decode().strip()
            if t=="POWER?": pass
            elif t.startswith("POWER "): state["power"]= t.split()[1]=="ON"
            else:
                self.wfile.write(("ECHO "+t+"\n").encode()); continue
            self.wfile.write(("POWER="+("ON" if state["power"] else "OFF")+" T:21.5\n").encode())
socketserver.ThreadingTCPServer.allow_reuse_address=True
socketserver.ThreadingTCPServer(("127.0.0.1",5055),H).serve_forever()
