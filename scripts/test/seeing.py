# Sticky notes, background work, pictures, sounds and learning, with a stand-in for every AI.
#   python3 scripts/test/seeing.py        about 20 seconds, nothing on the Mac is touched, no account is used
import json,os,shutil,subprocess,sys,tempfile,threading,time
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
FAKE='''#!/usr/bin/env python3
import json,os,sys
a=sys.argv; D=os.environ["DIVE_DIR"]
if "codex" in a[0]:
    q=sys.stdin.read(); open(D+"/codex.txt","a").write(" ".join(a)+"\\n"+q+"\\n")
    if "-o" in a: open(a[a.index("-o")+1],"w").write("Four, says ChatGPT.")
    print(json.dumps({"type":"item.completed","item":{"type":"agent_message","text":"Four, says ChatGPT."}}),flush=True); print(json.dumps({"type":"turn.completed"}),flush=True); sys.exit()
if "text" in a:
    q=sys.stdin.read(); open(D+"/plain.jsonl","a").write(json.dumps({"args":a,"q":q,"cwd":os.getcwd()})+"\\n")
    if "acceptEdits" in a: open("done.txt","w").write(q); print("Added done.txt."); sys.exit()
    print("The Uplift desk is the best pick.\\n\\nMore about it."); sys.exit()
HOW=json.load(open(D+"/how.json")); n=0
for l in sys.stdin:
    v=json.loads(l)
    if v["type"]!="user": continue
    c=v["message"]["content"]; c=c if isinstance(c,list) else [{"text":c}]; t=c[-1]["text"]
    print(json.dumps({**v,"isReplay":True}),flush=True)
    r="[[QUIET]]"
    if "only keeps you ready" not in t:
        open(D+"/seen.jsonl","a").write(json.dumps({"text":t,"pictures":len(c)-1})+"\\n")
        r=next((h[1] for h in HOW if h[0] in t and "Nothing was done" not in t),r); HOW=[h for h in HOW if h[1]!=r]
    for e in ({"type":"message_start","message":{"id":"msg_%d"%n,"usage":{}}},{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":r}},{"type":"content_block_stop","index":0},{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{}}):
        print(json.dumps({"type":"stream_event","parent_tool_use_id":None,"event":e}),flush=True)
    n+=1; print(json.dumps({"type":"result","result":r}),flush=True)
'''
d=tempfile.mkdtemp(prefix="dive-seeing-"); home,own=os.path.expanduser("~"),d+"/home"; os.makedirs(own+"/.local/bin")
for a in [x for x in os.listdir(home) if x not in (".local","Documents","Pictures","Projects")]+[".local/"+x for x in os.listdir(home+"/.local") if x!="bin"]: os.symlink(f"{home}/{a}",f"{own}/{a}")
os.makedirs(own+"/Projects/paint-shop"); os.makedirs(own+"/Documents"); os.makedirs(own+"/Pictures")
for n in ("claude","codex"): open(f"{own}/.local/bin/{n}","w").write(FAKE); os.chmod(f"{own}/.local/bin/{n}",0o755)
os.makedirs(d+"/pics"); shutil.copy(HERE+"/screens/mail.png",d+"/pics/a.png"); shutil.copy(HERE+"/screens/page.png",d+"/pics/b.png")
step=lambda tool,**a:"> "+json.dumps({"tool":tool,"args":a})+"\n"
json.dump([["which one is the mail",step("look_at",path=d+"/pics")],
    ["the orders for a whistle",step("later",event="sound",what="whistle",again=True,turns=["Open Notes","Quit Notes"],times=4)],
    ["groceries",step("notes",do="add",items=["Eggs","Bread"])]],open(d+"/how.json","w"))
json.dump({"provider":"claude","claude_model":"claude-sonnet-5-6","effort":"low","hearing":"fast","listen":"smart","muted":True},open(d+"/settings.json","w"))
env=dict(os.environ,HOME=own,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=HERE+"/screens/mail.png",DIVE_THINGS=HERE+"/screens/mail.json",DIVE_FRONT="Outlook")
lines=[]; p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env,cwd=d)
def take():
    for l in p.stdout:
        lines.append(l[7:])
threading.Thread(target=take,daemon=True).start(); time.sleep(2)
for wait,t in [(.4,"Sticky note: buy milk"),(.4,"Add call the bank to my checklist"),(.4,"Check off the milk"),(3,"Research the best standing desks in the background"),(.4,"Open the report"),(4,"Ask both Claude and ChatGPT what two plus two is"),(3,"Have Claude Code add a file in my paint shop project"),
    (.4,"Take a selfie in 2 seconds"),(.4,"Let me show you how to file receipts"),(.4,"That's it"),(4,"Tell me which one is the mail"),(3,"Set up the orders for a whistle"),(3,"Put my groceries on there"),(.5,"Hide the sticky note")]:
    p.stdin.write(t+"\n"); p.stdin.flush(); time.sleep(wait)
time.sleep(1); p.stdin.close(); p.wait()
read=lambda f:[json.loads(l) for l in open(d+"/"+f)] if os.path.exists(d+"/"+f) else []
seen,plain,all_=read("seen.jsonl"),read("plain.jsonl"),"".join(lines); later=json.load(open(d+"/later.json")) if os.path.exists(d+"/later.json") else {}
reports=os.listdir(own+"/Documents/Dive") if os.path.isdir(own+"/Documents/Dive") else []
codex=open(d+"/codex.txt").read() if os.path.exists(d+"/codex.txt") else ""; job=next((x for x in plain if "acceptEdits" in x["args"]),{})
bad=0
for what,ok in [
    ("the note card has its lines, one ticked",[(n["text"],n["done"]) for n in later.get("notes",[])]==[("Buy milk",True),("Call the bank",False),("Eggs",False),("Bread",False)]),
    ("and it is hidden when asked",later.get("notes_on") is False),
    ("research is a file, and its first line is told",len(reports)==1 and "Research done" in all_ and "Uplift" in all_),
    ("it may only search the web",any("WebSearch,WebFetch" in x["args"] and "standing desks" in x["q"] for x in plain)),
    ("both answer",'Claude says' in all_ and 'ChatGPT says' in all_ and "what two plus two is" in codex.lower()),
    ("ChatGPT can only look things up there",'enabled_tools=["look_up"]' in codex and '["mcp","mind"]' in codex),
    ("Claude Code works in that folder only",os.path.exists(own+"/Projects/paint-shop/done.txt") and job.get("cwd","").endswith("/paint-shop")),
    ("a workflow without steps is not saved","I saw no steps" in all_ and not later.get("own")),
    ("the AI sees a folder of pictures at a glance",any(x["pictures"]>0 and "of the 2 pictures in" in x["text"] for x in seen)),
    ("an order for a sound takes turns",any(w.get("event")=="sound" and w.get("turns")==["Open Notes","Quit Notes"] and w.get("times")==4 for w in later.get("wait",[]))),
]: bad+=not ok; print("ok  " if ok else "BAD ",what)
if bad or "-v" in sys.argv: print(all_[-9000:]); print(json.dumps(later)[:1500],reports,[ (x["pictures"],x["text"][-300:]) for x in seen])
shutil.rmtree(d,ignore_errors=True); print("wrong:",bad); sys.exit(bad>0)
