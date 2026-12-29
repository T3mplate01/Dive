# A lost connection, the limit of the plan and Dive's own settings, with a stand-in for the AI.
#   python3 scripts/test/line.py        about 40 seconds, nothing on the Mac is touched, no account is used
import json,os,shutil,subprocess,tempfile,threading,time
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
FAKE='''#!/usr/bin/env python3
import json,os,sys,threading,time
D=os.environ["DIVE_DIR"]; mind='"mind"' in " ".join(sys.argv); HOW=json.load(open(D+"/how.json")); asked=[0]; turn=[0]; lock=threading.Lock()
def say(v):
    with lock: print(json.dumps(v),flush=True)
def event(**e): say({"type":"stream_event","parent_tool_use_id":None,"event":e})
def answer(n,k):
    if HOW.get("used") and k==0: say({"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":HOW["used"],"resetsAt":int(time.time())+3600},"seven_day":{"utilization":0.02,"resetsAt":int(time.time())+400000}}}})
    if os.path.exists(D+"/offline") and k>=HOW.get("fails",0):
        for i in range(1,11):
            say({"type":"system","subtype":"api_retry","attempt":i,"max_retries":10,"retry_delay_ms":500,"error_status":None,"error":"unknown"}); time.sleep(2)
        return
    r=(HOW["says"]+["[[QUIET]]"]*9)[k]
    event(type="message_start",message={"id":"m%s_%d"%(os.getpid(),n),"usage":{}}); event(type="content_block_start",index=0,content_block={"type":"text","text":""})
    for line in r.splitlines(True):
        if line.startswith("WAIT "): time.sleep(float(line[5:])); continue
        if turn[0]!=n: return
        event(type="content_block_delta",index=0,delta={"type":"text_delta","text":line})
    event(type="content_block_stop",index=0); event(type="message_delta",delta={"stop_reason":"end_turn"},usage={})
    if turn[0]==n: say({"type":"result","result":r})
for l in sys.stdin:
    v=json.loads(l)
    if v["type"]=="control_request" and v["request"]["subtype"]=="interrupt": turn[0]+=1; say({"type":"result","result":""})
    if v["type"]=="user":
        c=v["message"]["content"]
        if "only keeps you ready" in c[-1]["text"]: say({"type":"result","result":"[[QUIET]]"}); continue
        if mind: say({**v,"isReplay":True}); say({"type":"result","result":"[[HANDS]]"}); continue
        open(D+"/seen.jsonl","a").write(json.dumps({"text":c[-1]["text"],"pictures":len(c)-1,"t":time.time()})+"\\n")
        f=D+"/count"; k=int(open(f).read()) if os.path.exists(f) else 0; open(f,"w").write(str(k+1))
        say({**v,"isReplay":True}); turn[0]+=1; threading.Thread(target=answer,args=(turn[0],k),daemon=True).start()
'''
def run(how,said,set_={}):
    d=tempfile.mkdtemp(prefix="dive-line-"); home,own=os.path.expanduser("~"),d+"/home"; os.makedirs(own+"/.local/bin")
    for a in [x for x in os.listdir(home) if x!=".local"]+[".local/"+x for x in os.listdir(home+"/.local") if x!="bin"]: os.symlink(f"{home}/{a}",f"{own}/{a}")
    open(own+"/.local/bin/claude","w").write(FAKE); os.chmod(own+"/.local/bin/claude",0o755); json.dump(how,open(d+"/how.json","w"))
    json.dump({"provider":"claude","claude_model":"claude-sonnet-5-6","effort":"low","hearing":"fast","listen":"smart","muted":True,**set_},open(d+"/settings.json","w"))
    env=dict(os.environ,HOME=own,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_OFFLINE=d+"/offline",DIVE_FAKE_SCREEN=HERE+"/screens/mail.png",DIVE_THINGS=HERE+"/screens/mail.json",DIVE_FRONT="Outlook")
    lines=[]; p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env,cwd=d)
    threading.Thread(target=lambda:[lines.append(l[7:]) for l in p.stdout],daemon=True).start(); time.sleep(2)
    for wait,what in said:
        if what=="OFF": open(d+"/offline","w").close()
        elif what=="ON": os.remove(d+"/offline")
        else: p.stdin.write(what+"\n"); p.stdin.flush()
        time.sleep(wait)
    p.stdin.close(); p.wait(); f=d+"/seen.jsonl"; seen=[json.loads(l) for l in open(f)] if os.path.exists(f) else []; kept=json.load(open(d+"/settings.json")); shutil.rmtree(d,ignore_errors=True)
    out=[]
    for l in lines:
        try: out.append(json.loads(l))
        except Exception: pass
    return seen,out,kept
bad=0
def report(name,all_,extra):
    global bad
    for what,ok in all_: bad+=not ok; print("ok  " if ok else "BAD ",f"{name}: {what}",flush=True)
    if not all(ok for _,ok in all_): print("      ",str(extra)[:3000])
texts=lambda out,t:[j.get("text","") for j in out if j.get("t")==t]
done=lambda out:any(j.get("t")=="ack" and j.get("word") for j in out)
ORDER="Write a mail to Sam that the trip is off"
seen,out,_=run({"says":["never","> fill Subject = Trip\nWritten."]},[(0,"OFF"),(5,ORDER),(6,"ON")])
report("lost before it began",[("it says so once",sum("internet" in t for t in texts(out,"problem"))==1),("it asks again once it is back",len(seen)==2 and "internet connection was gone" in seen[1]["text"] and ORDER in seen[1]["text"]),("and does it",done(out))],(seen,out[-14:]))
seen,out,_=run({"says":["> fill Subject = Trip\n> look\n","never","> type Hi Sam, the trip is off.\nWritten."],"fails":1},[(0,"OFF"),(6,ORDER),(7,"ON")])
report("lost halfway",[("it is told what is done, with a new picture",len(seen)==3 and "Already done" in seen[2]["text"] and seen[2]["pictures"]>=1),("the first step is not done again",sum("Trip" in t for t in texts(out,"did"))<=1),("and it ends the order",done(out))],(seen,out[-14:]))
seen,out,_=run({"says":["never","Late."]},[(0,"OFF"),(5,ORDER),(2,"stop"),(5,"ON")])
report("stopped while it waits",[("it does not come back to it",len(seen)==1 and not any("Late" in t for t in texts(out,"said")))],(seen,out[-14:]))
seen,out,_=run({"used":0.56,"says":["WAIT 1.5\n> fill Subject = Trip\nWritten."]},[(4,ORDER),(5,"yes")],{"half":"on","usage":"all"})
u=[j for j in out if j.get("t")=="usage"]; i=next((n for n,j in enumerate(out) if j.get("t")=="usage" and j.get("ask")),-1); w=next((n for n,j in enumerate(out) if j.get("t")=="step"),-1); y=next((n for n,j in enumerate(out) if j.get("t")=="heard" and j.get("text")=="yes"),-1)
report("half of the limit",[("it tells how much is used",any("56% of your 5-hour limit" in j["text"] for j in u)),("it asks and waits",0<=i<y<w and done(out)),("yes goes on, and is no order of its own",len(seen)==1)],(seen,out[-20:]))
seen,out,kept=run({"says":['> {"tool":"setting","args":{"place":"left"}}\nMoved.','> {"tool":"setting","args":{"private_apps":""}}\nNo.']},[(2,"make your text twice as big"),(4,"I want you to sit in the corner over there on the left side please"),(4,"make everything of mine public")],{"private_apps":"Bank"})
report("its own settings",[("bigger letters without the AI",kept["size"]=="32"),("a place by the AI",kept["place"]=="left"),("not what is private",kept["private_apps"]=="Bank" and any("no setting private_apps" in s["text"] for s in seen)),("nothing else changed",kept["muted"] and kept["voice"]=="on" and kept["guided"]=="yes")],(kept,seen,out[-20:]))
print("wrong:",bad); raise SystemExit(bad>0)
