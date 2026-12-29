# Speaks twelve fixed orders to a rehearsal of Dive, each once the one before it is done, and times them. Nothing on the Mac is touched.
#   python3 scripts/test/twelve.py ROUNDS LABEL [numbers]      e.g. 3 before, or 1 try 9,12
# DIVE=other/binary tries another build, SAY="Close Discord and open Spotify.|Next song." other orders. Results go to $TWELVE (a folder). Uses the user's own Claude account: about 25 requests a round.
import array,json,os,random,re,subprocess,sys,tempfile,threading,time,wave,shutil
HERE=os.path.dirname(os.path.abspath(__file__))
binary=os.path.abspath(os.environ.get("DIVE",os.path.join(HERE,"../../target/release/dive")))
rounds,label=int(sys.argv[1]),sys.argv[2]; only=[int(n) for n in sys.argv[3].split(",")] if len(sys.argv)>3 else None
out=os.environ.get("TWELVE",tempfile.gettempdir()+"/dive-twelve"); os.makedirs(out,exist_ok=True)
LOUD=250
WARM=("Daniel","Turn off dark mode.")
ORDERS=[("Daniel","Scroll down."),("Karen","Turn the volume up."),("Daniel","Next song."),("Samantha","Open a new tab."),
("Daniel","Turn on dark mode."),("Karen","Click on the box where I can type my message."),("Daniel","Make a reminder to water the plants tomorrow at ten."),("Samantha","Make the text on this page bigger."),
("Daniel","Put hello in the subject and type see you tomorrow in the message, but don't send it."),("Karen","Open Notes, make a new note and write buy milk and eggs."),("Daniel","Open Safari, open a new tab and go to bandlab dot com."),
("Samantha","Open TextEdit, make a new document, write the title Shopping, then milk and eggs below it, and put the window on the left half of the screen.")]
if "SAY" in os.environ: ORDERS=[("Daniel",t) for t in os.environ["SAY"].split("|")]
def pcm(v,t):
    f=f"{out}/{abs(hash_(v+t))}.wav"
    if not os.path.exists(f): subprocess.run(["say","-v",v,"-o",f,"--data-format=LEI16@16000",t],check=True)
    w=wave.open(f); return w.readframes(w.getnframes())
def hash_(s):
    n=7
    for c in s: n=(n*31+ord(c))%(1<<52)
    return n
mid=lambda v:(lambda s:s[len(s)//2] if len(s)%2 else (s[len(s)//2-1]+s[len(s)//2])//2)(sorted(v)) if v else None
said=[]; ended=threading.Event(); spoke=[0.0]
def speak(fifo):
    random.seed(1); f=open(fifo,"wb",buffering=0); f.write(b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0\x01\0\x80>\0\0\0}\0\0\x02\0\x10\0data\xff\xff\xff\xff")
    t=time.time(); n=0; now=b""
    while not ended.is_set():
        if not now and said: now=said.pop(0)
        part,now=now[:640],now[640:]
        a=array.array("h",part.ljust(640,b"\0"))
        try: f.write(array.array("h",[max(-32768,min(32767,x+random.randint(-14,14))) for x in a]).tobytes())
        except BrokenPipeError: return
        if a and max(a)>LOUD: spoke[0]=time.time()*1000
        n+=1; time.sleep(max(0,t+n*0.02-time.time()))
# The pretend screen follows what is typed and clicked, or the AI sees that nothing works and tries again and again.
class Screen:
    def __init__(self,d): self.png,self.things,self.base=d+"/screen.png",d+"/things.json",json.load(open(f"{HERE}/screens/mail.json")); self.clear()
    def clear(self): self.at,self.text,self.zoom,self.all,self.queue,self.app,self.half=None,{"subject":"","body":""},1,False,[],"",""; self.draw()
    def state(self): return repr((self.text,self.zoom,self.app,self.half))
    def draw(self):
        f=f"{out}/screen-{abs(hash_(self.state()))}.png"
        if not os.path.exists(f): subprocess.run(["osascript","-l","JavaScript",f"{HERE}/screens/draw.js",f,self.text["subject"],self.text["body"],str(self.zoom),self.app,self.half],check=True,stdout=subprocess.DEVNULL)
        for t in self.base: t["value"]=self.text.get({"Add a subject":"subject","Type your message here":"body"}.get(t["name"]),"")
        x,y,w=(0,40,756) if self.half else (71,71,1370)
        other=[dict(name=n,kind="menu",at=[14+i*62,6,50,18]) for i,n in enumerate([self.app,"File","Edit","Format","View"])]+[dict(name=n,kind="button",at=[x+14+i*24,y+15,16,16]) for i,n in enumerate(["Close","Minimize","Zoom"])]+[dict(name=n,kind="button",at=[x+w-300+i*90,y+12,70,24]) for i,n in enumerate(["New","Share","Search"])]+[dict(name="Address and search bar",kind="field",value=self.text["subject"],at=[x+100,y+10,w-450,28])]*(self.app=="Safari")+[dict(name="Text",kind="field",value=self.text["body"],at=[x+10,y+60,w-20,700])]
        shutil.copy(f,self.png+"~"); os.replace(self.png+"~",self.png); open(self.things+"~","w").write(json.dumps(other if self.app else self.base)); os.replace(self.things+"~",self.things)
    def open(self,a):
        if a!=self.app and a.lower() not in ("system events","reminders","microsoft outlook"): self.app,self.text,self.half=a,{"subject":"","body":""},""
    def type(self,t):
        if self.app: self.at="subject" if self.app=="Safari" else "body"
        if self.at: self.text[self.at]=("" if self.all else self.text[self.at])+t; self.all=False
    def see(self,line):
        try: j=json.loads(line[7:])
        except Exception: return
        t=j.get("text",""); was=self.state()
        if j.get("t")!="log": return
        for m in re.finditer(r'(?:Doing|(Step) \d+): type_text \{"text":"(.*?)(?:"\}|"?…(?=: |$))',t):
            v=json.loads('"'+re.sub(r'(?<!\\)((?:\\\\)*)\\(?:u[0-9a-f]{0,3})?$',r'\1',m[2])+'"'); self.type(v) if m[1] else self.queue.append(v)
        if t.startswith("Typed it") and self.queue: self.type(self.queue.pop(0))
        if m:=re.search(r"licked at (\d+),(\d+)",t): y=int(m[2]); self.at="subject" if 207<y<254 else "body" if 254<=y<760 else None
        # A real app shows something new at once, and Dive waits for that.
        if self.app and self.app!="Safari" and (t.startswith("Pressed cmd+n") or ": Pressed cmd+n" in t or (m and abs(int(m[1])-(512 if self.half else 996))<30 and abs(y-(54 if self.half else 80))<12)): self.text={"subject":"New "+self.app,"body":""}
        if m:=re.search(r"Pressed (\S+)",t): self.all=m[1]=="cmd+a"; self.zoom=min(2,self.zoom+.25*(m[1] in ("cmd+=","cmd+shift+=","cmd++","cmd+plus","cmd+shift++")))
        if m:=re.search(r'(?:^|: )Opened ([A-Za-z ]+?)(?: \(|$)',t): self.open({"textedit":"TextEdit"}.get(m[1].lower().replace(" ",""),m[1].capitalize()))
        if '"do":"left"' in t: self.half="left"
        if "Doing: applescript" in t or re.search(r"Step \d+: applescript",t):
            if (m:=re.search(r'tell application \\"(.*?)\\"',t)) and re.search(r"activate|make new|set text|set URL",t): self.open(m[1])
            if self.app and (m:=re.search(r'(?:body|text)(?::| of .*? to )(.*)',t)): self.text["body"]="\n".join(x for x in re.findall(r'\\"(.*?)\\"',m[1]) if x).replace("\\\\n","\n")
            if self.app and (m:=re.search(r'https?://[^\\"]+',t)): self.text["subject"]=m[0]
            for m in re.finditer(r'keystroke (?:\\"(.*?)\\"|(tab))',t):
                if m[2]: self.at="body" if self.at=="subject" else self.at
                else: self.type(m[1])
            for k,f in (("subject","subject"),("content","body")):
                if m:=re.search(r'set (?:the )?%s of .*? to \\"(.*?)\\"'%k,t): self.text[f]=m[1]
        if self.app=="Safari" and "." in self.text["subject"]: self.text["body"]="Welcome to "+self.text["subject"].strip()+"\nLog in\nSign up"
        if self.state()!=was: self.draw()
def run(r):
    ended.clear(); said.clear(); d=tempfile.mkdtemp(prefix="dive-twelve-"); fifo=d+"/mic.wav"; os.mkfifo(fifo)
    json.dump({"provider":"claude","claude_model":os.environ.get("MODEL","claude-sonnet-5-6"),"effort":os.environ.get("EFFORT","medium"),"hearing":os.environ.get("HEARING","fast"),"listen":"smart","words":25,"memory":200,"speed":"fast"},open(d+"/settings.json","w"))
    env=dict(os.environ,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=d+"/screen.png",DIVE_THINGS=d+"/things.json",DIVE_FRONT="Safari",DIVE_MIC_FILE=fifo)
    screen=Screen(d); lines=[]; p=subprocess.Popen([binary],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=env,cwd=d)
    threading.Thread(target=lambda:[(lines.append(l),screen.see(l)) for l in p.stdout],daemon=True).start(); threading.Thread(target=speak,args=(fifo,),daemon=True).start()
    T=d+"/timings.jsonl"; count=lambda:len(open(T).readlines()) if os.path.exists(T) else 0
    def order(v,t):
        screen.clear(); n,at=count(),len(lines); said.append(pcm(v,t)); time.sleep(len(said[0])/32000+0.3); still=time.time(); seen=0; end=time.time()+90
        # A pause in the middle makes several requests of one order, so it is over once nothing has moved for a while.
        # Between hearing something and the first step of the AI nothing shows, however long that takes.
        def under_way(): return '"t":"heard"' in next((l for l in reversed(lines[at:]) if any(f'"t":"{k}"' in l for k in ("heard","ack","did","said","unheard"))),"")
        while time.time()<end and (count()==n or time.time()-still<1.5 or under_way()):
            time.sleep(0.05); busy=[l for l in lines[at:] if '"t":"work"' in l][-1:]
            if len(lines)!=seen or busy and '"on":true' in busy[0]: seen,still=len(lines),time.time()
        return [json.loads(l) for l in open(T).readlines()[n:]] if count()>n else [],lines[at:],spoke[0]
    t=time.time()
    while time.time()-t<40 and not any("Hearing with" in l for l in lines): time.sleep(0.2)
    time.sleep(7); order(*WARM); res=[]
    for i,(v,o) in enumerate(ORDERS,1):
        if only and i not in only: continue
        trips,l,end=order(v,o); steps=[]; early=[]
        for s in l:
            try: j=json.loads(s[7:])
            except Exception: continue
            if j.get("t")=="did" or j.get("t")=="log" and j["text"].startswith(("Doing","Step","Held","Not ","Stopped")): steps.append(j["text"])
            if j.get("t")=="log" and "while you were still talking" in j["text"]: early.append(j["at"]-end)
        for x in trips: x["from"]=x["at"]-x["ms"]["done"]-end
        when=lambda x,k: round(x["from"]+x["ms"][k]) if k in x["ms"] else None
        acts=[[a[0],round(x["from"]+a[1]),round(a[2] or 0)] for x in trips for a in x["acts"]]
        # What was heard last tells when the words were ready, also when it joined a task that ran already.
        trips.sort(key=lambda x:x["from"]); firsts=[t for t in [when(x,"hands") for x in trips]+early if t is not None]; heard=when(trips[-1],"text") if trips else None
        first=round(min(firsts)) if firsts else None; last=round(max([a[1]+a[2] for a in acts]+firsts)) if firsts else None
        rounds_=sum(x["ms"].get("rounds",0) for x in trips); done=when(trips[-1],"done") if trips else None
        res.append(dict(label=label,round=r,n=i,order=o,kinds=[x["kind"] for x in trips],first=first,last=last,rounds=rounds_,done=done,heard=heard,steps=steps,acts=acts))
        res[-1]["from"]=[x["from"] for x in trips]
    # The pipe that stands in for the microphone runs behind, so it counts from where Dive heard the last word, as timings.jsonl does.
    for x in res:
        lag=round(max(x["from"] or [0]))
        for k in ("first","last","done","heard"): x[k]=None if x[k] is None else x[k]-lag
        x["acts"]=[[a,b-lag,c] for a,b,c in x["acts"]]; x["lag"]=lag
        print(f"{label} {r} {x['n']:2} {'+'.join(x['kinds']):12} heard {x['heard']} first {x['first']} last {x['last']} done {x['done']} rounds {x['rounds']} | "+" ; ".join(s[7:90] if s.startswith("Doing") else s[:80] for s in x["steps"]),flush=True)
    open(f"{out}/{label}.jsonl","a").writelines(json.dumps(x)+"\n" for x in res); open(f"{out}/{label}-{r}.log","a").writelines(lines)
    ended.set(); p.stdin.close(); p.wait(); shutil.rmtree(d,ignore_errors=True); return res
all_=[x for r in range(1,rounds+1) for x in run(r)]
print(f"\n{label}: median of {rounds} rounds, ms after the last word")
for i,(v,o) in enumerate(ORDERS,1):
    s=[x for x in all_ if x["n"]==i]
    if s: print(f"{i:2} first {mid([x['first'] for x in s if x['first'] is not None])} last {mid([x['last'] for x in s if x['last'] is not None])} rounds {mid([x['rounds'] for x in s])} | {o[:60]}")
