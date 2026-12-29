# The quick AI leaves the hard part to the one that thinks and takes over again, with a stand-in for both.
#   python3 scripts/test/handover.py        about 40 seconds, nothing on the Mac is touched, no account is used
import json,os,shutil,subprocess,sys,tempfile,threading,time
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
FAKE='''#!/usr/bin/env python3
import json,os,sys,threading,time
a=sys.argv; model=a[a.index("--model")+1]; mind='"mind"' in " ".join(a); who=("deep" if "sonnet" in model else "quick")+("mind" if mind else ""); D=os.environ["DIVE_DIR"]
HOW=json.load(open(D+"/how.json")); lock=threading.Lock(); turn=[0]; asked=[0]
def say(v):
    with lock: print(json.dumps(v),flush=True)
def event(**e): say({"type":"stream_event","parent_tool_use_id":None,"event":e})
def note(**v): open(D+"/seen.jsonl","a").write(json.dumps(dict(v,t=time.time(),who=who,effort=a[a.index("--effort")+1],off="disabled" in os.environ.get("CLAUDE_CODE_EXTRA_BODY","")))+"\\n")
def answer(n,text,k):
    if "Check that the whole order was done" in text: all_,k=[HOW.get("check","[[QUIET]]")],0
    else: all_=HOW.get(who,[])
    r=all_[min(k,len(all_)-1)] if all_ else "[[QUIET]]"
    if r=="DIE": os._exit(1)
    event(type="message_start",message={"id":"msg_%s_%d"%(who,n),"usage":{}}); event(type="content_block_start",index=0,content_block={"type":"text","text":""})
    for line in r.splitlines(True):
        if line.startswith("WAIT "): time.sleep(float(line[5:])); continue
        if turn[0]!=n: return
        event(type="content_block_delta",index=0,delta={"type":"text_delta","text":line})
    event(type="content_block_stop",index=0); event(type="message_delta",delta={"stop_reason":"end_turn"},usage={})
    if turn[0]==n: say({"type":"result","result":r})
for l in sys.stdin:
    v=json.loads(l)
    if v["type"]=="control_request" and v["request"]["subtype"]=="interrupt": note(cut=True); turn[0]+=1; say({"type":"result","result":""})
    if v["type"]=="user":
        c=v["message"]["content"]; c=c if isinstance(c,list) else [{"text":c}]
        if "only keeps you ready" in c[-1]["text"]: say({"type":"result","result":"[[QUIET]]"}); continue
        note(text=c[-1]["text"],pictures=len(c)-1); say({**v,"isReplay":True}); turn[0]+=1; threading.Thread(target=answer,args=(turn[0],c[-1]["text"],asked[0]),daemon=True).start(); asked[0]+=1
'''
def run(how,said,secs,first=lambda d:None):
    d=tempfile.mkdtemp(prefix="dive-over-"); home,own=os.path.expanduser("~"),d+"/home"; os.makedirs(own+"/.local/bin")
    for a in [x for x in os.listdir(home) if x!=".local"]+[".local/"+x for x in os.listdir(home+"/.local") if x!="bin"]: os.symlink(f"{home}/{a}",f"{own}/{a}")
    open(own+"/.local/bin/claude","w").write(FAKE); os.chmod(own+"/.local/bin/claude",0o755)
    json.dump(how,open(d+"/how.json","w")); json.dump({"provider":"claude","claude_model":"claude-haiku-5-5","effort":"none","hearing":"fast","listen":"smart","muted":True},open(d+"/settings.json","w")); first(d)
    env=dict(os.environ,HOME=own,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=HERE+"/screens/mail.png",DIVE_THINGS=HERE+"/screens/mail.json",DIVE_FRONT="Outlook")
    lines=[]; p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env,cwd=d)
    threading.Thread(target=lambda:[lines.append(l[7:]) for l in p.stdout],daemon=True).start(); time.sleep(2)
    for wait,t in said: p.stdin.write(t+"\n"); p.stdin.flush(); time.sleep(wait)
    time.sleep(secs); p.stdin.close(); p.wait(); f=d+"/seen.jsonl"; seen=[json.loads(l) for l in open(f)] if os.path.exists(f) else []; shutil.rmtree(d,ignore_errors=True)
    out=[]
    for l in lines:
        try: out.append(json.loads(l))
        except Exception: pass
    return seen,out
bad=[0]; both=threading.Lock()
def report(name,all_,extra):
    with both:
        for what,ok in all_: bad[0]+=not ok; print("ok  " if ok else "BAD ",f"{name}: {what}",flush=True)
        if not all(ok for _,ok in all_): print("      ",str(extra)[:3500])
asks=lambda seen,who:[s for s in seen if s["who"]==who and "text" in s]
logs=lambda out:[j["text"] for j in out if j.get("t")=="log"]
told=lambda out:[j["text"] for j in out if j.get("t")=="said"]
at=lambda all_,what:next((i for i,x in enumerate(all_) if what in x),-1)
def mail():
    seen,out=run({"quick":["> open Mail\n> sonnet Write a mail to Sam that the trip is off. Leave it open.\n","[[QUIET]]"],"deep":["> fill Subject = Trip\n> type Hi Sam, the trip is off.\nSend it?"]},[(0,"Write a mail to Sam that the trip is off")],4)
    q,s,l=asks(seen,"quick"),asks(seen,"deep"),logs(out); m=s[0]["text"] if s else ""
    report("mail",[("the quick one is asked first, without thinking",bool(q) and q[0]["off"] and q[0]["effort"]=="low"),("the other gets it once, at high effort",len(s)==1 and s[0]["effort"]=="high" and not s[0]["off"]),
      ("with the user's words, what is left to it, what was done and the list of the window","Write a mail to Sam that the trip is off" in m and "Leave it open." in m and "Already done for it: Opened" in m and m.count("Add a subject")==2),
      ("the steps come in order, each once",0<=at(l,"Opened mail" if at(l,"Opened mail")>=0 else "Opened Mail")<at(l,"takes over")<at(l,"Typed") and sum("Hi Sam" in x or "Typed" in x for x in l)<=3),
      ("the quick one hears of it and is in control again",len(q)==2 and "you are in control again" in q[1]["text"] and "Send it?" in q[1]["text"]),("the question is shown once",told(out)==["Send it?"])],(told(out),l[-25:],m))
def rest():
    seen,out=run({"quick":["> sonnet Write a poem about the sea in the message.\n","> open Notes\n"],"deep":["> fill Type your message here = The sea is wide.\n"]},[(0,"Write a poem about the sea here and then open Notes")],4); l=logs(out)
    report("rest",[("the quick one does what is left, after it and once",0<=at(l,"Typed")<at(l,"Opened Notes") and sum("Opened Notes" in x for x in l)==1),("nobody is asked again",len(asks(seen,"quick"))==2 and len(asks(seen,"deep"))==1)],(l[-25:],seen))
def stop():
    seen,out=run({"quick":["> sonnet Write a long story in the message.\n","[[QUIET]]"],"deep":["> fill Type your message here = Once upon a time.\nWAIT 4\n> type The end.\n"]},[(1.6,"Write a long story here"),(4,"stop"),(0,"Click on Bcc and type a name")],2); l,q=logs(out),asks(seen,"quick")
    report("stop",[("it stops the one that thinks",any(s.get("cut") and s["who"]=="deep" for s in seen)),("nothing more is typed",not any("The end" in x for x in l) and sum(": Typed it" in x for x in l)==1),("the quick one hears of it with the next order",len(q)>1 and "The user stopped Sonnet" in q[1]["text"])],(l[-25:],[x["text"][:600] for x in q],[s for s in seen if "cut" in s]))
def fails():
    seen,out=run({"quick":["> sonnet Work it out and type it.\n","> fill Type your message here = 42\n"],"deep":["DIE"]},[(0,"Work out the answer and type it here")],5); l,q=logs(out),asks(seen,"quick")
    report("fails",[("a second one is tried, then the quick one does it itself",len(asks(seen,"deep"))==2 and len(q)==2 and "could not do it" in q[1]["text"] and sum(": Typed it" in x for x in l)==1)],(l[-25:],seen))
def unasked():
    seen,out=run({"quick":["> sonnet Write the mail and don't send it.\n","> click Send\n","[[QUIET]]"],"deep":["> fill Type your message here = Hi Sam, I am late.\n> click Send\n","Written, not sent."]},[(0,"Write a mail to Sam that I'm late, but don't send it")],5); l=logs(out)
    report("don't send",[("neither of them can send it",not any("Send" in x and ": Clicked" in x for x in l) and sum(x.startswith("Step") and "Send" in x and ": Clicked" not in x for x in l)>=2)],(l[-30:],told(out)))
def joins():
    seen,out=run({"quick":["> sonnet Write a story in the message.\n","[[QUIET]]"],"deep":["> type One.\nWAIT 2\n","> type Two.\n"]},[(1.2,"Write a story here"),(0,"make it about a dog")],5); s,q=asks(seen,"deep"),asks(seen,"quick")
    report("said meanwhile",[("it goes to the one that works on it",len(s)==2 and "make it about a dog" in s[1]["text"]),("and the quick one hears of it",len(q)==2 and "make it about a dog" in q[1]["text"])],(logs(out)[-25:],[x["text"][-500:] for x in seen if "text" in x]))
def question():
    seen,out=run({"quickmind":["[[DEEP]]"],"deepmind":["Because light bends."]},[(0,"Why is the sky blue at noon but red at night?")],4)
    report("question",[("a hard one goes to the one that thinks",len(asks(seen,"quickmind"))==1 and len(asks(seen,"deepmind"))==1 and asks(seen,"deepmind")[0]["effort"]=="high"),("and its answer is shown",told(out)==["Because light bends."])],(told(out),logs(out)[-15:],seen))
def names():
    seen,out=run({"quick":["The user wants the signature, so let me click it.\n> click Signature 8\n> fill Add a subject 1 = Trip\n> click Attach file 9\n> click 9 Send\n"]},[(0,"Click on signature, make the subject Trip and add a file")],4); l=logs(out)
    report("names",[("a wrong number is put right by its name",any("Clicked at 361,131" in x for x in l) and any("Clicked at 671,232" in x for x in l) and any("Clicked at 278,131" in x for x in l)),("a name never gets round a rule",not any('"on":"Send"' in x and ": Clicked" in x for x in l)),("its thoughts are not shown",not any("user wants" in x for x in told(out)))],(told(out),l[-25:]))
def silent():
    seen,out=run({"quickmind":["[[QUIET]]"],"deepmind":["Because it is lighter."]},[(0,"Why does ice float?")],4)
    report("silent",[("a question to Dive never stays without an answer",told(out)==["Because it is lighter."])],(told(out),logs(out)[-15:],seen))
def stuck():
    seen,out=run({"quick":["> click 99 Nowhere\n","[[QUIET]]","[[QUIET]]"],"deep":["> click Signature\n","[[QUIET]]"]},[(0,"Click on the autograph")],5); l,s=logs(out),asks(seen,"deep")
    report("stuck",[("a step that fails and it gives up: the other one finishes it",bool(s) and "did not work" in s[0]["text"] and "Click on the autograph" in s[0]["text"] and any("Clicked at 361,131" in x for x in l))],(l[-25:],[x["text"][-700:] for x in seen if "text" in x]))
def passes():
    seen,out=run({"quick":["> sonnet Type it.\n","> fill 13 Type your message here = Make it shorter.\n"]},[(0,"Now tell him to make it shorter")],4); l=logs(out)
    report("passes on",[("a message they only pass on stays with the quick one",not asks(seen,"deep") and sum(": Typed it" in x for x in l)==1)],(l[-25:],[x["text"][-500:] for x in seen if "text" in x]))
def unclear():
    seen,out=run({"quick":["Which one do you mean, the first or the second?","[[QUIET]]"],"deep":["> click Signature\n","[[QUIET]]"]},[(0,"Click on that thing there")],4); l,s=logs(out),asks(seen,"deep")
    report("unclear",[("it does not ask back, the other one decides",bool(s) and "Which one do you mean" in s[0]["text"] and not told(out) and any("Clicked at 361,131" in x for x in l))],(told(out),l[-25:],[x["text"][-500:] for x in seen if "text" in x]))
def loops():
    seen,out=run({"quick":["<br>\n\n\n"*30+"WAIT 6\n","[[QUIET]]"],"deep":["> click Signature\n","[[QUIET]]"]},[(0,"Click on that thing there")],5); l=logs(out)
    report("loops",[("the same line over and over: it is cut off and the other one does it",any(s.get("cut") for s in seen) and any("Clicked at 361,131" in x for x in l) and not told(out))],(told(out),l[-25:]))
def checks():
    order="Put the autograph in there and then add a file to it"; both=lambda l:any("Clicked at 361,131" in x for x in l) and any("Clicked at 278,131" in x for x in l)
    seen,out=run({"quick":["> click Signature\n","[[QUIET]]"],"check":"autograph: Clicked (Signature) · file: MISSING\n> click Attach file\n"},[(0,order)],4)
    report("a part left out",[("it finds that itself, does it, and says nothing of it",both(logs(out)) and not told(out) and not asks(seen,"deep"))],(told(out),logs(out)[-25:]))
def leaves():
    seen,out=run({"quick":["> click Signature\n","[[QUIET]]"],"check":"autograph: Clicked (Signature) · file: MISSING\n","deep":["> click Attach file\n","[[QUIET]]"]},[(0,"Put the autograph in there and then add a file to it")],4); l=logs(out)
    report("a part left out",[("it only says so: the other one does it",asks(seen,"deep") and sum("Clicked at 278,131" in x for x in l)==1 and not told(out))],(told(out),l[-25:]))
def fine():
    seen,out=run({"quick":["> click Signature\n> click Attach file\n","[[QUIET]]"],"check":"autograph: Clicked (Signature) · file: Clicked (Attach file)\n"},[(0,"Put the autograph in there and then add a file to it")],4); l=logs(out)
    report("nothing left out",[("it is checked once, and nobody hears of it",sum("Check that the whole" in x.get("text","") for x in seen)==1 and not asks(seen,"deep") and not told(out) and sum(x.startswith("Step") for x in l)==2)],(told(out),l[-25:]))
def once():
    seen,out=run({"quick":["> fill Type your message here = I am late\n> press return\n","[[QUIET]]"],"check":"late: MISSING\n> press return\n"},[(0,"Tell him that I'm late, and ask him when it starts")],4); l=logs(out)
    report("sent is sent",[("nothing is checked or sent a second time",not any("Check that the whole" in x.get("text","") for x in seen) and sum(": Pressed return" in x for x in l)==1)],(told(out),l[-25:],[x.get("text","")[-300:] for x in seen]))
RULE="remember that u wont ever use mcps for this"; KEEP='> {"tool":"remember","args":{"facts":["Their exam is on 2027-01-08."]}}\n'
def rule():
    seen,out=run({"quick":["> click Signature\n","[[QUIET]]"],"quickmind":["Lima."]},[(1.5,"Put the autograph in there"),(1,RULE),(1.5,"What is the capital of Peru?"),(0,"Click on Attach file and then on Bcc and type a name")],3); q=[x["text"] for x in asks(seen,"quick")]; m=asks(seen,"quickmind"); why="wont ever use mcps for this (said right after \"Put the autograph in there\")"
    report("a rule",[("it says that it understood, once and at once",told(out)==["Understood.","Lima."]),("no AI is needed for that",not any(x.rstrip().endswith(RULE) for x in q)),("it is kept, with what \"this\" was",any(why in r for j in out if j.get("t")=="rules" for r in j["v"])),("the next order and the next question come with it",any(why in x for x in q) and bool(m) and why in m[0]["text"])],(told(out),[j for j in out if j.get("t")=="rules"],q[1:],m,logs(out)[-25:]))
def both_():
    seen,out=run({"quick":["[[QUIET]]"]},[(0,"Never use Safari. Open Notes.")],3); l=logs(out)
    report("a rule and an order",[("both are seen to",told(out)==["Understood."] and any("Opened Notes" in x or "Opened notes" in x for x in l))],(told(out),l[-25:]))
def fact():
    seen,out=run({"quick":[KEEP,"[[QUIET]]"]},[(0,"Remember that my exam is on Friday next week")],4)
    report("a fact",[("it says so once it is kept",told(out)==["I'll remember that."]),("and it is",any("Their exam is on 2027-01-08." in j["v"] for j in out if j.get("t")=="facts"))],(told(out),[j for j in out if j.get("t")=="facts"],logs(out)[-25:]))
def claims():
    seen,out=run({"quick":["Understood.","Understood."]},[(0,"Remember that my exam is on Friday next week")],4)
    report("a claim",[("an AI that only says so is told again, and then it says that it failed",told(out)==["I couldn't keep that."] and len(asks(seen,"quick"))==2)],(told(out),[x["text"][-300:] for x in seen if "text" in x],logs(out)[-25:]))
def second():
    seen,out=run({"quick":["Understood.",KEEP,"[[QUIET]]"]},[(0,"Remember that my exam is on Friday next week")],4)
    report("a second try",[("it is kept after all",told(out)==["I'll remember that."])],(told(out),logs(out)[-25:]))
def unsaved():
    seen,out=run({"quick":["[[QUIET]]"]},[(1,"Never use Safari"),(0,"Remember that my sister is called Leah")],2,lambda d:(os.mkdir(d+"/rules.json"),os.mkdir(d+"/later.json")))
    report("a full disk",[("it never says that it was saved",len(told(out))==2 and "couldn't save it" in told(out)[0] and "couldn't save that" in told(out)[1])],(told(out),logs(out)[-25:]))
def chatter():
    seen,out=run({"quick":["[[QUIET]]"]},[(1,"You'll laugh when I say it."),(1,"Man, I never said that the neighbours will keep knocking, trust me."),(0,"Never, never.")],3)
    report("chatter",[("nothing is kept or said",not told(out) and not any(j["v"] for j in out if j.get("t")=="rules"))],(told(out),logs(out)[-25:]))
T=[threading.Thread(target=f) for f in (rule,both_,fact,claims,second,unsaved,chatter,checks,leaves,fine,once,loops,stuck,passes,unclear,silent,names,mail,rest,stop,fails,unasked,joins,question)]
# More at once, and reading the pretend screen takes seconds.
for some in (T[i:i+3] for i in range(0,len(T),3)): [t.start() for t in some]; [t.join() for t in some]
print("wrong:",bad[0]); sys.exit(bad[0]>0)
