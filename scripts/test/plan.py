# Tries plans, the numbered list, clicks without the mouse and "stop" on the real screen, only in its own test windows. Ask the user first.
#   scripts/package.sh && python3 scripts/test/plan.py [direct|speed|voice|stop|mouse|fresh|typed|extras|late|keys ...]
# It runs dist/Dive.app, or APP=/another/Dive.app, with the user's own settings, and puts those, the history and the volume back. An installed Dive must be closed.
import array,json,os,plistlib,random,re,shutil,socket,subprocess,sys,tempfile,threading,time,wave
HERE=os.path.dirname(os.path.abspath(__file__)); APP=os.environ.get("APP") or os.path.abspath(HERE+"/../../dist/Dive.app"); OWN=os.path.expanduser("~/Library/Application Support/Dive")
KEEP=["settings.json","rules.json","history.jsonl","timings.jsonl","later.json"]
parts=sys.argv[1:] or ["direct","speed","voice","stop","mouse"]; d=tempfile.mkdtemp(prefix="dive-real-"); results=[]; shown=[]
def sh(*a): return subprocess.run(a,capture_output=True,text=True).stdout.strip()
def ms(): return time.time()*1000
def dives(): return sh("pgrep","-f",r"Dive\.app/Contents/MacOS/dive$").split()
def check(name,ok,more=""): results.append((name,bool(ok))); print("PASSED" if ok else "FAILED",name,more,flush=True)
class Window:
    def __init__(self,name,*more):
        self.log,self.orders=f"{d}/{name}.log",f"{d}/{name}.orders"; open(self.log,"w").close(); open(self.orders,"w").close()
        subprocess.run(["open","-n",TARGET,"--args",self.log,self.orders,*more],check=True); shown.append(self)
    def all(self): return [json.loads(l) for l in open(self.log) if l.endswith("\n")]
    def tell(self,o): open(self.orders,"w").write(o)
    def ready(self):
        n=len(self.all()); self.tell("ready"); end=time.time()+4
        while time.time()<end:
            time.sleep(.1); a=self.all()
            if any("ready" in x for x in a[n:]) and self.front(): time.sleep(.5); return len(self.all())
        raise SystemExit("The test window did not come to the front, so nothing was done")
    def front(self): return ([x["front"] for x in self.all() if "front" in x] or [False])[-1]
    def places(self): return [x["places"] for x in self.all() if "places" in x][-1]
def hits(a): return [x["hit"] for x in a if "hit" in x]
def ask(m,wait=60):
    s=socket.socket(socket.AF_UNIX); s.settimeout(wait); s.connect(OWN+"/hand.sock"); s.sendall((json.dumps(m)+"\n").encode()); b=b""
    while not b.endswith(b"\n"):
        c=s.recv(1<<20)
        if not c: break
        b+=c
    return json.loads(b)
def do(*steps):
    global turn; turn+=1
    return ask({"do":{"steps":[{"tool":t,"args":a} for t,a in steps]},"id":f"test-{turn}"})
turn=0
def number(r,name): m=re.search(rf"^(\d+) \S+ {re.escape(name)} (\d+),(\d+)",r.get("list",""),re.M); return int(m[1]),int(m[2]),int(m[3])
def logged(since): return [(int(l.split(" ",2)[0]),l.split(" ",2)[2].rstrip()) for l in open(OWN+"/activity.log",errors="ignore") if l[:13].isdigit() and int(l[:13])>=since]
said=[]; ended=threading.Event(); spoke=[0.0]
def speak(fifo):
    f=open(fifo,"wb",buffering=0); f.write(b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0\x01\0\x80>\0\0\0}\0\0\x02\0\x10\0data\xff\xff\xff\xff"); t=time.time(); n=0; now=b""
    while not ended.is_set():
        if not now and said: now=said.pop(0)
        part,now=now[:640],now[640:]; a=array.array("h",part.ljust(640,b"\0"))
        try: f.write(array.array("h",[max(-32768,min(32767,x+random.randint(-14,14))) for x in a]).tobytes())
        except BrokenPipeError: return
        if max(a)>250: spoke[0]=ms()
        n+=1; time.sleep(max(0,t+n*.02-time.time()))
def pcm(t):
    f=f"{d}/{abs(hash(t))}.wav"
    if not os.path.exists(f): subprocess.run(["say","-v","Daniel","-o",f,"--data-format=LEI16@16000",t],check=True)
    w=wave.open(f); return w.readframes(w.getnframes())
def order(t,over,most=25):
    since=ms(); b=pcm(t); said.append(b); time.sleep(len(b)/32000+.2); end=time.time()+most
    while time.time()<end and not over(): time.sleep(.05)
    time.sleep(1.2); return since,spoke[0]
def quiet():
    end=time.time()+20
    while time.time()<end and any(k in (logged(ms()-1500) or [(0,"")])[-1][1] for k in ("Doing","Step")): time.sleep(.2)
    time.sleep(1)
def direct(w):
    n=w.ready(); r=do(("click",{"on":"Lantern"})); a=w.all()[n:]
    check("click by name, without the mouse",r.get("ok") and hits(a)==["Lantern"] and not any("down" in x for x in a),f"clicks {hits(a)}, mouse used {any('down' in x for x in a)}, pointer moved {any('pointer' in x for x in a)}")
    check("the list names what is in the window",all(re.search(rf"^\d+ button {k} ",r["list"],re.M) for k in ("Anchor","Violin","Harbor","Tide","Mover")) and re.search(r"^\d+ field Title ",r["list"],re.M),f"{len(r['list'].splitlines())-1} things, enough {r['enough']}")
    n=w.ready(); r=do(("clear_marks",{})); n=len(w.all()); r=do(("click",{"n":number(r,"Anchor")[0]})); a=w.all()[n:]
    check("click by number",hits(a)==["Anchor"] and not any("down" in x for x in a),f"clicks {hits(a)}")
    n=len(w.all()); r=do(("click",{"n":number(r,"Harbor")[0]})); a=w.all()[n:]
    check("the mouse does what cannot be pressed, once",hits(a)==["Harbor"] and sum("down" in x for x in a)==1,f"clicks {hits(a)}, mouse downs {sum('down' in x for x in a)}")
    r=do(("clear_marks",{})); k={x:number(r,x)[0] for x in ("Lantern","Harbor","Title","Violin","Garden")}; n=len(w.all()); t=ms()
    r=do(("click",{"n":k["Lantern"]}),("click",{"n":k["Harbor"]}),("click",{"n":k["Title"]}),("type_text",{"text":"hello there"}),("click",{"n":k["Violin"]}),("click",{"n":k["Garden"]})); a=w.all()[n:]
    texts=[x["text"] for x in a if "text" in x]
    check("a plan of six steps, each once and in order",hits(a)==["Lantern","Harbor","Violin","Garden"] and texts[-1:]==["hello there"] and "All of it is done" in r["said"],f"clicks {hits(a)}, text {texts[-1:]}, whole plan {ms()-t:.0f} ms")
    if texts[-1:]!=["hello there"] or "All of it" not in r["said"]: print("   ",r["said"])
    w.ready(); r=do(("clear_marks",{})); _,x,y=number(r,"Anchor"); m=number(r,"Mover")[0]; n=len(w.all())
    r=do(("click",{"n":m}),("click",{"x":x,"y":y,"on":"Anchor"}),("click",{"on":"Violin"})); a=w.all()[n:]
    check("the window moved, so the click on the old place is refused and the plan stops",hits(a)==["Mover"] and sum("down" in x for x in a)==sum(x.get("mouse") is True for x in a) and "It stopped there" in r["said"],"| "+r["said"].replace("\n"," | ")[:260])
    w.ready(); r=do(("clear_marks",{})); m,g=number(r,"Mover")[0],number(r,"Garden")[0]; n=len(w.all()); r=do(("click",{"n":m}),("click",{"n":g})); a=w.all()[n:]
    check("by its number it is found at its new place, once",hits(a)==["Mover","Garden"],f"clicks {hits(a)}")
    w.ready(); r=do(("clear_marks",{})); n=len(w.all()); r=do(("click",{"n":999999}),("click",{"on":"Lantern"})); a=w.all()[n:]
    check("a number that is not there does nothing",hits(a)==[] and "Nothing was done" in r["said"],"| "+r["said"].replace("\n"," | ")[:160])
    w.ready(); r=do(("clear_marks",{})); f=number(r,"Title")[0]; n=len(w.all()); t=ms(); r=do(("click",{"n":f}),("type_text",{"text":"first"}),("press_keys",{"keys":"cmd+a"}),("type_text",{"text":"second"}),("click",{"on":"Lantern"})); a=w.all()[n:]; x=[x["text"] for x in a if "text" in x][-1:]
    check("typing after a shortcut, without a wait",x==["second"] and hits(a)==["Lantern"] and ms()-t<5000,f"text {x}, clicks {hits(a)}, {ms()-t:.0f} ms")
    s=Window("secret","secret"); time.sleep(1); s.ready(); n=len(s.all()); r=do(("clear_marks",{})); f=ask({"find":{"on":"Vault"}})
    check("a private window is not in the list and cannot be clicked by name","Vault" not in r.get("list","") and f.get("ok") is not True and hits(s.all()[n:])==[],f"answer {f.get('no','')[:90]}")
    import base64; p=ask({"see":{}}); open(f"{d}/see.jpg","wb").write(base64.b64decode(p["data"])); x,y,wd,h=[x["frame"] for x in s.all() if "frame" in x][-1]
    raw=subprocess.run(["ffmpeg","-loglevel","error","-i",f"{d}/see.jpg","-f","rawvideo","-pix_fmt","rgb24","-"],capture_output=True).stdout; os.remove(f"{d}/see.jpg")
    W=1280; H=len(raw)//3//W; k=W/float(sh("osascript","-l","JavaScript","-e",'ObjC.import("AppKit");$.NSScreen.screens.objectAtIndex(0).frame.size.width'))
    inside=[raw[(int((y+h*j/20)*k)*W+int((x+wd*i/20)*k))*3:][:3] for i in range(1,20) for j in range(1,20)]; red=sum(1 for q in range(0,len(raw),3) if raw[q]>180 and raw[q+1]<50 and raw[q+2]<50)
    check("a private window is black in the picture",all(max(q)<24 for q in inside),f"{sum(max(q)<24 for q in inside)} of {len(inside)} points black, brightest {max(max(q) for q in inside)}, red points in the whole picture {red}, {W}x{H}")
    s.tell("quit"); shown.remove(s); time.sleep(.5)
def speed(w):
    time.sleep(4) # Where a private window was stays covered for 3 s.
    T={"first step":[],"between two clicks":[],"typing after a click":[],"last step to the answer":[]}
    for i in range(10):
        w.ready(); r=do(("clear_marks",{})); k={x:number(r,x)[0] for x in ("Lantern","Anchor","Violin","Title","Garden")}; n=len(w.all()); t=ms()
        r=do(*[("click",{"n":k[x]}) for x in ("Lantern","Anchor","Violin","Title")],("type_text",{"text":"hello"}),("click",{"n":k["Garden"]})); end=ms(); a=w.all()[n:]; at=[x["at"] for x in a if "hit" in x]
        check(f"a timed plan, round {i+1}",hits(a)==["Lantern","Anchor","Violin","Garden"] and [x["text"] for x in a if "text" in x][-1:]==["hello"],f"clicks {hits(a)}")
        if len(at)!=4: continue
        typed=[x["at"] for x in a if "text" in x]; down=[x["at"] for x in a if "down" in x]
        T["first step"].append(at[0]-t); T["between two clicks"]+=[at[1]-at[0],at[2]-at[1]]; T["last step to the answer"].append(end-at[3])
        if typed and down: T["typing after a click"].append(typed[0]-down[0])
    print("TIMES, ms: median, slowest, runs"); [print("  ",k,round(sorted(v)[len(v)//2]),round(max(v)),len(v)) for k,v in T.items() if v]
def first(a,key,t): return next((x["at"]-t for x in a if key in x and x["at"]>t-5000),None)
def voice(w):
    T={}
    def timed(name,t,key,ok,over=None,most=12):
        n=w.ready(); f=over or (lambda:any(key in x for x in w.all()[n:])); since,end=order(t,f,most); a=w.all()[n:]; at=first(a,key,end); T.setdefault(name,[]).append(at); ai=[l for _,l in logged(since) if l.startswith(("Doing: ","Step "))]
        check(f"\"{t}\"",ok(a),f"{'-' if at is None else round(at)} ms after the last word | {ai[:7]}"); quiet(); return a
    timed("warm-up","Hey Dive, scroll down.","scrolled",lambda a:any("scrolled" in x for x in a),most=20)
    for i in range(3):
        timed("scroll","Scroll down.","scrolled",lambda a:any("scrolled" in x for x in a))
        timed("volume","Turn the volume down a bit." if i%2==0 else "Turn the volume up a bit.","volume",lambda a:any("volume" in x for x in a))
        timed("window",["Put the window on the left half of the screen.","Move the window to the right.","Center the window."][i],"frame",lambda a:any("frame" in x for x in a))
        if i<2: timed("goes on after a pause",["Turn the volume up [[slnc 330]] a bit.","Click Lantern [[slnc 330]] please."][i],["volume","hit"][i],lambda a:hits(a)==["Lantern"] if i else 0<len([x for x in a if "volume" in x])<3)
        timed("click by name",["Click Lantern.","Click Violin.","Click Garden."][i],"hit",lambda a:hits(a)==[["Lantern"],["Violin"],["Garden"]][i])
    for i in range(3):
        n=len(w.all()); a=timed("plan with the AI","Click Lantern, then Anchor, then type hello in the title field, and then click Violin.","hit",lambda a:hits(a)==["Lantern","Anchor","Violin"] and [x["text"].lower() for x in a if "text" in x][-1:]==["hello"],over=lambda:"Violin" in hits(w.all()[n+1:]),most=30)
        T.setdefault("last step of it",[]).append(next((x["at"]-spoke[0] for x in reversed(a) if "hit" in x),None))
    print("TIMES, ms after the last word:"); [print("  ",k,[None if x is None else round(x) for x in v]) for k,v in T.items()]
def waited(since): return [x for _,x in logged(since) if x.startswith("Waited")]
def fresh(w):
    n=w.ready(); since=ms(); r=do(("clear_marks",{})); k={x:number(r,x)[0] for x in ("Lantern","Anchor","Violin","Title","Garden","Tide","Mover","Harbor")}; n=len(w.all())
    r=do(*[("click",{"n":k[x]}) for x in ("Lantern","Anchor","Violin","Title")],("type_text",{"text":"hello"}),("click",{"n":k["Garden"]})); a=w.all()[n:]; at=[x["at"] for x in a if "hit" in x]; typed=[x["at"] for x in a if "text" in x]
    check("the first plan after a start",hits(a)==["Lantern","Anchor","Violin","Garden"] and [x["text"] for x in a if "text" in x][-1:]==["hello"],f"clicks {hits(a)}")
    if len(at)==4 and typed: print("GAPS first plan: Anchor",round(at[1]-at[0]),"Violin",round(at[2]-at[1]),"Garden after typing",round(at[3]-typed[-1]),waited(since),flush=True)
    # Tide moves a bar for a second, only the first time it is pressed in a window.
    w.ready(); since=ms(); r=do(("clear_marks",{})); k={x:number(r,x)[0] for x in k}; n=len(w.all()); r=do(*[("click",{"n":k[x]}) for x in ("Lantern","Tide","Mover","Harbor")]); a=w.all()[n:]; at=[x["at"] for x in a if "hit" in x]
    check("a plan while something moves elsewhere",hits(a)==["Lantern","Tide","Mover","Harbor"],f"clicks {hits(a)}")
    if len(at)==4: print("GAPS moving bar: Mover",round(at[2]-at[1]),"Harbor",round(at[3]-at[2]),waited(since),flush=True)
def late(w):
    w=Window("late","late"); time.sleep(1); T={}
    for i in range(14):
        w.ready(); r=do(("clear_marks",{})); k=[number(r,x)[0] for x in ("Late","Harbor")]; n=len(w.all()); do(*[("click",{"n":x}) for x in k]); time.sleep(.35); a=w.all()[n:]
        T.setdefault(next((x["late"] for x in a if "late" in x),None),[]).append((hits(a)[1:] or ["refused"])[0])
    check("what comes late over the next button is never clicked",None not in T and not any("Cover" in v for v in T.values()),f"by ms: {T}"); w.tell("quit"); shown.remove(w); time.sleep(.5)
def hands(w):
    w=Window("hands","hands"); time.sleep(1); T={k:[] for k in ("between two mouse clicks","scrolling","scrolling far","dragging","email, spoken")}; k=1280/float(sh("osascript","-l","JavaScript","-e",'ObjC.import("AppKit");$.NSScreen.screens.objectAtIndex(0).frame.size.width'))
    LEAH="Unread, Sender: Leah, Subject: What we said about the trip on Thursday"; good=[0,0,0,0]
    took=lambda since,t:[int(m[1]) for _,l in logged(since) for m in [re.search(rf"^Step \d+: {t} .*?([0-9]+) ms after it could start",l)] if m][-1:]
    for i in range(6):
        w.ready(); r=do(("clear_marks",{})); a,b,m=(number(r,x)[0] for x in ("Harbor","Island",LEAH)); n=len(w.all())
        do(("click",{"n":a}),("click",{"n":b}),("click",{"n":m})); time.sleep(.1); a=[x for x in w.all()[n:] if "hit" in x]
        if [x["hit"] for x in a]==["Harbor","Island",LEAH]: good[0]+=1; T["between two mouse clicks"]+=[a[1]["at"]-a[0]["at"],a[2]["at"]-a[1]["at"]]
        else: print("    clicked",[x["hit"][:30] for x in a])
        p=w.places(); at=lambda x:(round(p[x][0]*k),round(p[x][1]*k)); (x,y),(u,v)=at("Parcel"),at("Box"); n=len(w.all()); s=ms(); do(("drag",{"x":x,"y":y,"to_x":u,"to_y":v})); time.sleep(.6); a=w.all()[n:]
        if [x["dropped"] for x in a if "dropped" in x]==["parcel"]: good[1]+=1; T["dragging"]+=took(s,"drag")
        else: print("    dragged",[x for x in a if "lifted" in x or "dropped" in x])
        q=(round(p["Harbor"][0]*k),round((p["Island"][1]+120)*k))
        for name,by in (("scrolling",5),("scrolling far",20)):
            n=len(w.all()); s=ms(); do(("scroll",{"x":q[0],"y":q[1],"down":by})); time.sleep(.3); a=[x["scrolled"] for x in w.all()[n:] if "scrolled" in x]; T[name]+=took(s,"scroll")
            if a and abs(a[-1]-(200 if by==20 else 0)-by*40)<60: good[2]+=.5
            else: print("    scrolled",by,"to",a[-1:])
    for i in range(3):
        n=w.ready(); s,e=order("Press on the first email.",lambda:hits(w.all()[n:]),10); a=[x for x in w.all()[n:] if "hit" in x]
        if [x["hit"] for x in a]==[LEAH]: good[3]+=1; T["email, spoken"].append(a[0]["at"]-e)
        else: print("    email",[x["hit"][:40] for x in a],[l[:120] for _,l in logged(s)][-5:])
        quiet()
    for what,g,of in zip(("mouse clicks, each once and in order","a dragged thing lands where it should","scrolling goes as far as it should","the first email opens"),good,(6,6,6,3)): check(what,g==of,f"{g:g} of {of}")
    print("TIMES, ms: median, slowest, runs"); [print("  ",k,round(sorted(v)[len(v)//2]),round(max(v)),len(v)) for k,v in T.items() if v]; w.tell("quit"); shown.remove(w); time.sleep(.5)
def keys(w):
    b=Window("busy","busy"); time.sleep(1.5)
    for name,o in (("still",w),("beside a moving picture",b)):
        o.ready(); r=do(("clear_marks",{})); k={x:number(r,x)[0] for x in ("Title","Lantern","Violin","Garden")}; time.sleep(1); n=len(o.all()); since=ms()
        do(("click",{"n":k["Title"]}),("type_text",{"text":"hello there"}),*[("press_keys",{"keys":"shift+left"})]*5,("type_text",{"text":"you"}),*[("click",{"n":k[x]}) for x in ("Lantern","Violin","Garden")]); a=o.all()[n:]; x=[x["text"] for x in a if "text" in x][-1:]
        check(f"selecting with the keyboard, {name}",x==["hello you"] and hits(a)==["Lantern","Violin","Garden"],f"text {x}, clicks {hits(a)}, {ms()-since:.0f} ms, steps {[int(m[1]) for _,l in logged(since) for m in [re.search(r', ([0-9]+) ms after it could start',l)] if m]} {waited(since)}")
    b.tell("quit"); shown.remove(b); time.sleep(.5)
def typed(w):
    w.ready(); order("Hey Dive, scroll down.",lambda:any("scrolled" in x for x in w.all()),20); quiet()
    for i in range(4):
        n=w.ready(); since,_=order("Click Lantern, then Anchor, then type hello in the title field, and then click Violin.",lambda:"Violin" in hits(w.all()[n:]),30); a=w.all()[n:]; t=[x for x in a if "text" in x]; v=[x["at"] for x in a if x.get("hit")=="Violin"]
        check(f"a spoken plan with typing, round {i+1}",hits(a)==["Lantern","Anchor","Violin"] and t and t[-1]["text"].lower()=="hello",f"clicks {hits(a)}, text {[x['text'] for x in t][-1:]}")
        if t and v: print("GAPS spoken: Violin after typing",round(v[-1]-t[-1]["at"]),waited(since),flush=True)
        quiet()
def told(since,who="dive"): return [v["text"] for v in map(json.loads,open(OWN+"/history.jsonl")) if v["at"]>=since and v["who"]==who]
def text(w): return ([x["text"] for x in w.all() if "text" in x] or [""])[-1]
def frame(w): return ([x["frame"] for x in w.all() if "frame" in x] or [None])[-1]
# What is said for later rings, so the Mac is silent here.
def extras(w):
    subprocess.run(["osascript","-e","set volume with output muted"])
    w.ready(); order("Hey Dive, scroll down.",lambda:any("scrolled" in x for x in w.all()),20); quiet()
    s,_=order("Remember that my locker number is two hundred fourteen.",lambda:any(l.startswith("Remembered") for _,l in logged(ms()-9000)),8); check("a fact is kept",any(l.startswith("Remembered") for _,l in logged(s)),str([l for _,l in logged(s) if l.startswith("Remembered")]))
    s,e=order("What's my locker number?",lambda:told(ms()-9000),12); check("and known",any("214" in t for t in told(s)),str(told(s)))
    w.ready(); do(("click",{"on":"Title"}),("press_keys",{"keys":"cmd+a"}),("type_text",{"text":"gimme the report now"}),("press_keys",{"keys":"cmd+a"})); s,_=order("Make this sound more polite.",lambda:text(w)!="gimme the report now",20); quiet()
    check("the selected text is rewritten in its place",text(w) not in ("","gimme the report now") and "gimme" not in text(w).lower(),repr(text(w)))
    w.ready(); do(("click",{"on":"Title"}),("press_keys",{"keys":"cmd+a"}),("press_keys",{"keys":"delete"})); order("Start dictating.",lambda:False,1.5); order("The meeting is moved to Friday.",lambda:"friday" in text(w).lower(),8); order("Stop dictating.",lambda:False,1.5)
    check("dictation lands in the field","moved to friday" in text(w).lower(),repr(text(w)))
    n=w.ready(); s,e=order("In five seconds, click Lantern.",lambda:"Lantern" in hits(w.all()[n:]),14); at=first(w.all()[n:],"hit",e); check("an order for later",hits(w.all()[n:])==["Lantern"] and at and at>4000,f"{at and round(at)} ms after the last word")
    n=w.ready(); s,_=order("In five seconds, click Violin.",lambda:False,1); order("Don't click Violin.",lambda:False,6); check("taken back in time",hits(w.all()[n:])==[],f"clicks {hits(w.all()[n:])}")
    w.ready(); a=frame(w); order("Save my windows as testing.",lambda:False,2); do(("click",{"on":"Mover"})); time.sleep(.6); b=frame(w); order("Bring back my testing layout.",lambda:frame(w)==a,6)
    check("a window goes back to its place",a!=b and frame(w)==a,f"{a} moved to {b}, now {frame(w)}")
    s,_=order("Dim everything except this window.",lambda:False,2.5); order("Stop focusing.",lambda:False,1.5); print("    dimming:",[l for _,l in logged(s) if "ocus" in l or "im" in l][:6])
    print("    extras log:",*[l[:170] for _,l in logged(s-90000) if l.startswith(("Doing","Step","Heard","Could","Showed","You asked","Missed"))][-30:],sep="\n      ")
def ended_by_stop(a,since,of,name):
    h=[x for x in a if "hit" in x]; l=[(t,x) for t,x in logged(since) if x.startswith(("Stopped","Heard \"stop"))]; late=[x["hit"] for x in h if l and x["at"]>l[0][0]+20]
    cut=any(x.startswith("Step ") and "Stopped: the user" in x for _,x in logged(since)) # A plan that was over by itself proves nothing.
    told=f"{len(h)} of {of} clicks done"+(f", the last one {h[-1]['at']-l[0][0]:.0f} ms after \"stop\" was heard" if h and l else "")
    if late or not h or not l: check(name,False,told+f", late {late}"); return False
    if not cut: print("not counted",name,told+": the plan was over by itself",flush=True); return False
    check(name,True,told); return True
def stop(w):
    good=0
    for i in range(6):
        if good==3: break
        n=w.ready(); since=ms(); b=pcm("Hey Dive, click every button in this window once, from left to right, and then do all of that a second time."); said.append(b); time.sleep(len(b)/32000+.3); t=time.time()+25
        while time.time()<t and not hits(w.all()[n:]): time.sleep(.01)
        said.append(pcm("Stop.")); time.sleep(4); good+=ended_by_stop(w.all()[n:],since,14,f"\"Stop\" in the middle of a plan, round {i+1}"); quiet()
    check("three plans were really cut off",good==3,f"{good}")
# Every step is a real mouse click, and "stop" comes at another moment each time, until it came between the pointer's arrival and the press.
def mouse(w):
    w.tell("quit"); shown.remove(w); time.sleep(.5); w=Window("mouse","mouse"); time.sleep(1); good=held=0
    for i in range(12):
        if held and good>2: break
        w.ready(); r=do(("clear_marks",{})); k=[number(r,x)[0] for x in ("Harbor","Island")]; at=w.places(); n=len(w.all()); since=ms(); said.append(pcm("Stop.")); time.sleep(.02*(i%7))
        r=do(*[("click",{"n":k[j%2]}) for j in range(20)]); time.sleep(.4); a=w.all()[n:]
        over=[x["at"] for x in a if "pointer" in x and any(abs(x["pointer"][0]-at[b][0])<5 and abs(x["pointer"][1]-at[b][1])<5 for b in ("Harbor","Island"))]; down=[x["at"] for x in a if "down" in x]
        ok=ended_by_stop(a,since,20,f"\"Stop\" among mouse clicks, round {i+1}"); good+=ok; here=bool(ok and over and down and over[-1]>down[-1]+30 and sum("hit" in x for x in a)==len(down)); held+=here
        if here: print("     the pointer was there already and nothing was pressed",flush=True)
    check("\"stop\" between the pointer's arrival and the press",held>0,f"{held} of {good} cuts")
def built():
    app=d+"/Target.app"; os.makedirs(app+"/Contents/MacOS")
    subprocess.run(["swiftc","-O","-target","arm64-apple-macosx14.0","-o",app+"/Contents/MacOS/target",HERE+"/plan-target.swift"],check=True)
    plistlib.dump({"CFBundleName":"Testing Dive","CFBundleIdentifier":"app.dive.test-window","CFBundleExecutable":"target","CFBundlePackageType":"APPL","LSMinimumSystemVersion":"14.0","NSHighResolutionCapable":True},open(app+"/Contents/Info.plist","wb"))
    subprocess.run(["codesign","--force","--sign","-",app],check=True,capture_output=True); return app
if dives(): sys.exit("A Dive is running already")
if "true" in sh("sh","-c","ioreg -n Root -d1 -a | grep -A1 CGSSessionScreenIsLocked"): sys.exit("The Mac is locked")
TARGET=os.environ.get("TARGET") or built()
KEEP=[f for f in KEEP if os.path.exists(f"{OWN}/{f}")]; NEW=[f for f in ["later.json"] if f not in KEEP]
for f in KEEP: shutil.copy2(f"{OWN}/{f}",f"{d}/{f}")
silent=sh("osascript","-e","output muted of (get volume settings)")
vol=sh("osascript","-e","output volume of (get volume settings)"); front=sh("lsappinfo","info","-only","bundleid",sh("lsappinfo","front")).split('"')[-2:-1]; awake=subprocess.Popen(["caffeinate","-d"]); start=ms()
try:
    c=json.load(open(OWN+"/settings.json")); c["private_apps"]=re.search(r'USUAL: &str = "(.*?)"',open(HERE+"/../../src/private.rs").read())[1]+", Secret Test Window"; c["muted"]=False; json.dump(c,open(OWN+"/settings.json","w"),separators=(",",":"))
    # It would go over the user's own conversations in the middle of the test.
    json.dump({"learned":int(ms())+10**7},open(OWN+"/later.json","w"))
    fifo=d+"/mic.wav"; os.mkfifo(fifo); threading.Thread(target=speak,args=(fifo,),daemon=True).start()
    subprocess.run(["env","-i","HOME="+os.environ["HOME"],"USER="+os.environ["USER"],"PATH=/usr/bin:/bin:/usr/sbin:/sbin","open","-g","--env","DIVE_MIC_FILE="+fifo,APP],check=True); end=time.time()+40
    while time.time()<end and not any("Hearing with" in l for _,l in logged(start)): time.sleep(.2)
    print("DIVE",*[l[:150] for _,l in logged(start) if re.search("Permission|Hearing with|Microphone",l)],sep="\n   "); time.sleep(4)
    if not any("Accessibility on, Screen Recording on" in l for _,l in logged(start)): raise SystemExit("Without its permissions there is nothing to test")
    w=Window("window"); time.sleep(1)
    for p in parts: globals()[p](w)
finally:
    for s in list(shown): s.tell("quit")
    subprocess.run(["osascript","-e",'tell application id "app.dive.voice" to quit'],capture_output=True); end=time.time()+10
    while dives() and time.time()<end: time.sleep(.2)
    ended.set(); awake.terminate(); log=[f"{t-start:.0f} {l}" for t,l in logged(start)]; open(d+"/dive.log","w").write("\n".join(log))
    if not dives():
        for f in KEEP: shutil.copy2(f"{d}/{f}",f"{OWN}/{f}")
        for f in NEW:
            if os.path.exists(f"{OWN}/{f}"): os.remove(f"{OWN}/{f}")
    subprocess.run(["osascript","-e",f"set volume output volume {vol} output muted {silent}"])
    if front: subprocess.run(["open","-b",front[0]])
    print("put back:",not dives(),"volume",sh("osascript","-e","output volume of (get volume settings)"),"| log",d+"/dive.log")
    bad=[n for n,ok in results if not ok]; print(f"{len(results)-len(bad)} of {len(results)} passed",bad)
