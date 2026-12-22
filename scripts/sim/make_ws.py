# workspace.json 에 2차 데이터소스(소켓, HTTP 장치, 지표, OBS, IP 프로필, 일정)와 '장치'·'일정' 보드를 더한다.
#   python3 make_ws.py <workspace.json>
import json,sys,os
p=sys.argv[1]
w=json.load(open(p))
pt=lambda **k: dict({"name":"","kind":"boolean","on":"1","off":"0"},**k)
w["data_sources"]+= [
 {"id":"ds5","kind":"basics.socket","name":"거실 장치","config":{"protocol":"tcp","host":"127.0.0.1","port":5055,"line_ending":"lf","poll_seconds":2,
   "points":[pt(id="power",name="전원",set="POWER {value}",query="POWER?",read=r"POWER=(?P<value>\w+)",on="ON",off="OFF"),
             {"id":"temp","name":"온도","kind":"number","unit":"°C","read":r"T:([\d.]+)","query":"POWER?","on":"1","off":"0"}]}},
 {"id":"ds6","kind":"basics.http_device","name":"스마트 플러그","config":{"base_url":"127.0.0.1:8088","poll_seconds":3,
   "points":[pt(id="plug",name="플러그",set="/cm?cmnd=Power%20{value}",query="/cm?cmnd=Power",read=r'"POWER": "(\w+)"',on="ON",off="OFF")]}},
 {"id":"ds7","kind":"basics.metric","name":"서버 CPU","config":{"kind":"http","url":"http://127.0.0.1:8088/metric","value_path":"data.cpu[1]","unit":"%","min":0,"max":100,"interval_seconds":5}},
 {"id":"ds8","kind":"basics.obs","name":"OBS","config":{"host":"127.0.0.1","port":4455,"reconnect_seconds":0}},
 {"id":"ds10","kind":"basics.ical","name":"팀 일정","config":{"sources":os.path.join(os.path.dirname(os.path.abspath(__file__)),"team.ics"),"days_ahead":30,
   "events":[{"id":"e1","title":"출시 회의","date":"2026-12-24","start":"10:30","end":"11:00","location":"회의실"}]}},
 {"id":"ds9","kind":"basics.net_profiles","name":"IP 프로필","config":{"profiles":[{"id":"office","name":"사무실","address":"192.168.0.10","mask":"255.255.255.0","gateway":"192.168.0.1","dns1":"8.8.8.8"},{"id":"home","name":"집 (DHCP)","dhcp":True,"dns_dhcp":True}]}},
]
R=lambda x,y,wd,h:{"x":x,"y":y,"width":wd,"height":h}
board={"name":"장치","snap":1,"widgets":[
 {"widget":"basics.toggle","rect":R(0,0,220,110),"state":{"source":"ds5","point":"power","label":"거실 전원"}},
 {"widget":"basics.value","rect":R(236,0,220,110),"state":{"source":"ds5","point":"temp","label":"거실 온도"}},
 {"widget":"basics.text_input","rect":R(472,0,300,150),"state":{"source":"ds5","action":"send"}},
 {"widget":"basics.toggle","rect":R(0,126,220,110),"state":{"source":"ds6","point":"plug","label":"플러그"}},
 {"widget":"basics.value","rect":R(236,126,220,110),"state":{"source":"ds7","point":"value","label":"서버 CPU"}},
 {"widget":"basics.item_list","rect":R(0,252,300,200),"state":{"source":"ds9","collection":"profiles"}},
 {"widget":"basics.calendar","rect":R(316,252,260,250),"state":{}},
 {"widget":"basics.web_query","rect":R(592,252,300,150),"state":{"urls":"https://www.google.com/search?q={query} | https://search.naver.com/search.naver?query={query}"}},
 {"widget":"basics.value","rect":R(788,0,200,110),"state":{"source":"ds8","point":"connected","label":"OBS 연결"}},
]}
w["projects"][0]["workflows"].append(board)
w["projects"][0]["selected_workflow"]=len(w["projects"][0]["workflows"])-1
w["projects"][0]["workflows"].append({"name":"일정","snap":1,"widgets":[
 {"widget":"basics.calendar","rect":R(0,0,300,380),"state":{"source":"ds10"}},
 {"widget":"basics.item_list","rect":R(316,0,340,300),"state":{"source":"ds10","collection":"upcoming"}},
 {"widget":"basics.value","rect":R(672,0,300,120),"state":{"source":"ds10","point":"next_title","label":"다음 일정"}},
 {"widget":"basics.value","rect":R(672,136,300,120),"state":{"source":"ds10","point":"next_time","label":"언제"}},
 {"widget":"basics.item_list","rect":R(316,316,340,200),"state":{"source":"ds10","collection":"events"}},
]})
json.dump(w,open(p,"w"),ensure_ascii=False,indent=1)
print([b["name"] for b in w["projects"][0]["workflows"]], w["projects"][0].keys())
