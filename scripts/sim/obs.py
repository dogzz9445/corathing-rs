# 화면 확인용 가짜 OBS (127.0.0.1:4455, 비밀번호 없음). 장면 셋, 방송·녹화 켜고 끄기, 음소거를 흉내 낸다. 표준 라이브러리만 쓴다.
import base64, hashlib, json, socketserver, struct, time
state={"scene":"게임","StreamStart":None,"RecordStart":None,"mute":False}
SCENES=["끝","게임","시작"]  # OBS 처럼 아래에서 위 순서
class H(socketserver.BaseRequestHandler):
    def send(self,op,d):
        b=json.dumps({"op":op,"d":d},ensure_ascii=False).encode()
        n=len(b); head=b"\x81"+(bytes([n]) if n<126 else b"\x7e"+struct.pack(">H",n))
        self.request.sendall(head+b)
    def recv(self):
        def take(n):
            b=b""
            while len(b)<n:
                c=self.request.recv(n-len(b))
                if not c: raise ConnectionError
                b+=c
            return b
        a,l=take(2); op=a&15; l&=127
        if l==126: l=struct.unpack(">H",take(2))[0]
        elif l==127: l=struct.unpack(">Q",take(8))[0]
        m=take(4); data=bytes(c^m[i%4] for i,c in enumerate(take(l)))
        if op==8: raise ConnectionError
        return json.loads(data) if op==1 else None
    def answer(self,kind,data):
        def status(noun):
            start=state[noun+"Start"]; s=int(time.time()-start) if start else 0
            return {"outputActive":start is not None,"outputTimecode":"%02d:%02d:%02d.000"%(s//3600,s//60%60,s%60)}
        for noun in ("Stream","Record"):
            key=noun+"Start"
            if kind=="Get"+noun+"Status": return status(noun)
            if kind in ("Start"+noun,"Stop"+noun,"Toggle"+noun):
                on=kind.startswith("Start") or kind.startswith("Toggle") and state[key] is None
                state[key]=time.time() if on else None
                self.send(5,{"eventType":noun+"StateChanged","eventData":{"outputActive":on}})
                return {"outputActive":on}
        if kind=="GetSceneList": return {"currentProgramSceneName":state["scene"],"scenes":[{"sceneName":s} for s in SCENES]}
        if kind=="SetCurrentProgramScene":
            if data.get("sceneName") not in SCENES: return "No source was found by the name of `%s`."%data.get("sceneName")
            state["scene"]=data["sceneName"]
            self.send(5,{"eventType":"CurrentProgramSceneChanged","eventData":{"sceneName":state["scene"]}}); return {}
        if kind=="GetInputMute": return {"inputMuted":state["mute"]}
        if kind in ("SetInputMute","ToggleInputMute"):
            state["mute"]=data.get("inputMuted",not state["mute"]); return {"inputMuted":state["mute"]}
        return "The request type is not valid."
    def handle(self):
        head=b""
        while b"\r\n\r\n" not in head: head+=self.request.recv(4096)
        key=[l.split(b":",1)[1].strip() for l in head.split(b"\r\n") if l.lower().startswith(b"sec-websocket-key")][0]
        accept=base64.b64encode(hashlib.sha1(key+b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest()).decode()
        self.request.sendall(("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: %s\r\nSec-WebSocket-Protocol: obswebsocket.json\r\n\r\n"%accept).encode())
        try:
            self.send(0,{"obsWebSocketVersion":"5.0.0","rpcVersion":1})
            while True:
                m=self.recv()
                if not m: continue
                if m["op"]==1: self.send(2,{"negotiatedRpcVersion":1})
                if m["op"]==6:
                    d=m["d"]; r=self.answer(d["requestType"],d.get("requestData") or {})
                    ok=isinstance(r,dict)
                    self.send(7,{"requestType":d["requestType"],"requestId":d["requestId"],"requestStatus":{"result":ok,"code":100 if ok else 600,**({} if ok else {"comment":r})},**({"responseData":r} if ok else {})})
        except (ConnectionError,OSError): pass
class S(socketserver.ThreadingTCPServer): allow_reuse_address=True; daemon_threads=True
S(("127.0.0.1",4455),H).serve_forever()
