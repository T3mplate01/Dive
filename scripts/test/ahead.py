# An order that is said with a pause in it, and a stand-in for Claude that wants to act 50 ms after it is asked: what belongs to a wrong early start must never get through.
#   python3 scripts/test/ahead.py        about a minute, nothing on the Mac is touched, no account is used
import json,os,re,shutil,socket,subprocess,sys,tempfile,threading,time
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
FAKE='''#!/usr/bin/env python3
import json,os,socket,sys,threading,time
mind='"mind"' in " ".join(sys.argv); END,WRITES=open(os.environ["DIVE_DIR"]+"/how").read().split(); out=threading.Lock(); turn=[0]
def say(v):
    with out: print(json.dumps(v),flush=True)
def event(**e): say({"type":"stream_event","parent_tool_use_id":None,"event":e})
def write(n,text):
    time.sleep(.05); event(type="message_start",message={"id":"msg_%d"%n,"usage":{}}); time.sleep(.02); event(type="content_block_start",index=0,content_block={"type":"text","text":""})
    for t in ("> open ","Notes" if END in text.lower() else "Calculator","\\n"): event(type="content_block_delta",index=0,delta={"type":"text_delta","text":t})
    event(type="content_block_stop",index=0); event(type="message_delta",delta={"stop_reason":"end_turn"},usage={})
    if turn[0]==n: say({"type":"result","result":"> open Notes"})
def work(n,text):
    time.sleep(.05); say({"type":"stream_event","parent_tool_use_id":None,"event":{"type":"message_start","message":{"usage":{}}}}); time.sleep(.02)
    t=time.time(); s=socket.socket(socket.AF_UNIX); s.connect(os.environ["DIVE_DIR"]+"/hand.sock"); s.sendall((json.dumps({"may":"open","args":{"app":"Notes"},"ai":True})+"\\n").encode()); r=json.loads(s.makefile().readline())
    open(os.environ["DIVE_DIR"]+"/acts.jsonl","a").write(json.dumps({"text":text,"asked":t,"told":time.time(),"ok":r.get("ok")==True})+"\\n")
    if turn[0]==n: say({"type":"result","result":"[[QUIET]]"})
for l in sys.stdin:
    v=json.loads(l)
    if v["type"]=="control_request" and v["request"]["subtype"]=="interrupt": turn[0]+=1; say({"type":"result","result":""})
    if v["type"]=="user":
        say({**v,"isReplay":True}); turn[0]+=1
        if mind: say({"type":"result","result":"Yes."})
        else: threading.Thread(target=write if WRITES=="1" else work,args=(turn[0],v["message"]["content"][-1]["text"]),daemon=True).start()
'''
def run(said,end,writes):
    # Dive looks for its helpers in the home folder, so it gets one with links to the real things and another claude.
    d=tempfile.mkdtemp(prefix="dive-ahead-"); home,own=os.path.expanduser("~"),d+"/home"; os.makedirs(own+"/.local/bin")
    for a in [x for x in os.listdir(home) if x!=".local"]+[".local/"+x for x in os.listdir(home+"/.local") if x!="bin"]+[".local/bin/"+x for x in os.listdir(home+"/.local/bin") if x!="claude"]: os.symlink(f"{home}/{a}",f"{own}/{a}")
    open(own+"/.local/bin/claude","w").write(FAKE); os.chmod(own+"/.local/bin/claude",0o755)
    json.dump({"provider":"claude","hearing":"fast","listen":"smart"},open(d+"/settings.json","w"))
    open(d+"/how","w").write(f"{end} {int(writes)}"); subprocess.run(["say","-v","Daniel","-o",d+"/a.wav","--data-format=LEI16@16000","[[slnc 14000]] Hey Dive, "+said+" [[slnc 9000]]"],check=True)
    env=dict(os.environ,HOME=own,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=HERE+"/screens/mail.png",DIVE_THINGS=HERE+"/screens/mail.json",DIVE_FRONT="Notes",DIVE_MIC_FILE=d+"/a.wav")
    lines=[]; p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env,cwd=d)
    threading.Thread(target=lambda:[lines.append((time.time(),l)) for l in p.stdout],daemon=True).start(); time.sleep(24); p.stdin.close(); p.wait()
    f=d+"/acts.jsonl"; acts=[json.loads(l) for l in open(f)] if os.path.exists(f) else []; shutil.rmtree(d,ignore_errors=True)
    return acts,[(t,json.loads(l[7:])) for t,l in lines if l.startswith("@@DIVE ") or l[7:8]=="{"]
bad=[0]; both=threading.Lock()
def check(what,ok,why=""):
    with both: bad[0]+=not ok; print("ok  " if ok else "BAD ",what,"" if ok else "-> "+str(why))
def order(said,end,wrong):
    acts,log=run(said,end,False); acts=[a for a in acts if not a["text"].startswith("[That was an order") and "only keeps you ready" not in a["text"]]; last=[a for a in acts if end in a["text"].lower()]; early=[a for a in acts if end not in a["text"].lower()]
    logs=[(t,j["text"]) for t,j in log if j.get("t")=="log"]; took=[x for _,x in logs if x.startswith("Took back")]
    check(f"{said}: the whole order is done once",sum(a["ok"] for a in last)==1,(acts,logs[-12:]))
    check("  nothing of a wrong start got through",not any(a["ok"] for a in early),early)
    check("  a wrong start wanted something and was refused" if wrong else "  it was started once",bool(early and took) if wrong else not early,(acts,took))
    sure=[t for t,x in logs if x.startswith("The AI was already on it")]
    check("  and nothing came before the words were certain",all(a["told"]>=min(sure)-.02 for a in last if a["ok"]) if sure else False,(acts,logs[-12:]))
# The same, with the steps written down instead of asked for one by one.
def written(said,end,wrong):
    _,log=run(said,end,True); logs=[(t,j["text"]) for t,j in log if j.get("t")=="log"]; opened=lambda a:[t for t,x in logs if "Opened "+a in x]; sure=[t for t,x in logs if x.startswith("The AI was already on it")]
    check(f"{said} (written): the whole order is done once",len(opened("Notes"))==1,logs[-14:])
    check("  nothing of a wrong start got through",not opened("Calculator"),logs[-14:])
    check("  a wrong start was taken back" if wrong else "  it was started once",any(x.startswith("Took back") for _,x in logs)==wrong,logs[-14:])
    check("  and nothing came before the words were certain",bool(sure) and all(t>=min(sure)-.02 for t in opened("Notes")),logs[-14:])
SAID=(("write a message to Mia [[slnc 430]] that says I am late.","late",True),("make a note about the garden.","garden",False))
for f in (order,written):
    T=[threading.Thread(target=f,args=a) for a in SAID]
    [t.start() for t in T]; [t.join() for t in T]
print("wrong:",bad[0]); sys.exit(bad[0]>0)
