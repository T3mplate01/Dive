# Speaks one order with several steps to a rehearsal with pretend apps that open and answer with a delay; times every step. Nothing on the Mac is touched.
#   python3 scripts/test/flow.py LABEL outlook|planner|discord [other/binary]      ROUNDS=2 for more; one fresh conversation each is fairest
#   SAY="Open Outlook and write a mail to Leah about lunch" WANT="leah|lunch" for another order, AT=inbox to start in the app itself, HEARING=cohere for the way the user has it
# Uses the user's own Claude account: about 3 requests a round.
import sys,os,json,re,time,subprocess,threading,tempfile,shutil
HERE=os.path.dirname(os.path.abspath(__file__)); src=open(HERE+"/twelve.py").read()
label,which=sys.argv[1:3]; os.environ["DIVE"]=(sys.argv+[HERE+"/../../target/release/dive"])[3]; sys.argv=["x","1",label]; os.environ.setdefault("TWELVE",tempfile.gettempdir()+"/dive-flow-"+label+which)
its={"__file__":HERE+"/twelve.py"}; exec(src[:src.index("# The pretend screen follows")],its); binary,speak,said,pcm,hash_,spoke,ended=(its[k] for k in ("binary","speak","said","pcm","hash_","spoke","ended"))
B=lambda n,k,*at:dict(name=n,kind=k,at=list(at))
menus=lambda *n:[B(x,"menu",14+i*70,6,64,18) for i,x in enumerate(n)]
WEB=menus("Comet","File","Edit","View","History")+[B("Address and search bar","field",300,44,800,28),B("Reload","button",120,44,28,28),B("Back","button",80,44,28,28),B("New Tab","text",600,300,200,30)]
rail=[B(n,"button",6,100+i*50,44,40) for i,n in enumerate(["Mail","Calendar","People","To Do","Apps"])]
OUT=menus("Outlook","File","Edit","View","Message","Tools")+rail
folders=[B(n,"button",70,140+i*34,200,30) for i,n in enumerate(["Favorites","Inbox","Drafts","Sent Items","Deleted Items","Junk Email","Archive"])]
bar=[B("New Mail","button",70,60,110,32)]+[B(n,"button",300+i*80,60,74,32) for i,n in enumerate(["Delete","Archive message","Report","Move","Flag","Sync"])]+[B("Search","field",700,20,400,28)]
mails=[B(n,"button",290,130+i*70,360,64) for i,n in enumerate(["Leah Brandt, Lunch on Friday","Sam Okafor, Numbers of November","Newsletter, Ten winter recipes"])]
APPS={
"outlook":dict(open="Microsoft Outlook",delay=.6,start="calendar",pages=dict(
  calendar=OUT+[B("New Event","button",70,60,110,32),B("Today","button",300,60,80,32),B("Week","button",400,60,80,32),B("Search","field",700,20,400,28),B("December 2026","text",500,60,150,24)]+[B(n,"text",300+i*160,120,120,24) for i,n in enumerate(["Monday","Tuesday","Wednesday","Thursday","Friday"])],
  mail=OUT+folders+bar+mails+[B("Select an item to read","text",900,400,200,24)],
  inbox=OUT+folders+bar+mails+[B("Inbox, selected","text",290,100,200,24),B("Focused","tab",290,104,80,22),B("Other","tab",380,104,80,22)],
  compose=OUT+folders+bar+[B("Send","button",680,120,80,32),B("Discard","button",770,120,80,32),B("Attach","button",860,120,80,32),B("From","button",680,165,60,26),B("To Recipients","field",680,200,700,28),B("Cc","button",1390,165,40,26),B("Bcc","button",1440,165,40,26),B("Subject","field",680,240,760,28),B("Message body","field",680,290,760,560)]),
  goes={("calendar","Mail"):(.35,"inbox"),("mail","Inbox"):(.35,"inbox"),("inbox","New Mail"):(.8,"compose"),("mail","New Mail"):(.8,"compose"),("inbox","cmd+n"):(.8,"compose"),("mail","cmd+n"):(.8,"compose"),("calendar","cmd+n"):(.8,"calendar")},
  fields=["To Recipients","Subject","Message body"],first={"compose":"To Recipients"}),
"planner":dict(open="Trello",delay=.7,start="home",pages=dict(
  home=menus("Trello","File","Edit","View")+[B("Boards","link",20,100,140,30),B("Templates","link",20,140,140,30),B("Home","link",20,180,140,30),B("Holiday plans","link",300,200,220,100),B("School","link",540,200,220,100),B("Create","button",700,44,90,30),B("Search","field",900,44,300,30)],
  board=menus("Trello","File","Edit","View")+[B("School","text",300,80,200,30)]+[B(n,"text",300+i*300,130,200,30) for i,n in enumerate(["To do","Doing","Done"])]+[B("Add a card","button",300,200,250,34),B("Share","button",1300,80,80,30),B("Filter","button",1200,80,80,30),B("Create","button",700,44,90,30),B("Search","field",900,44,300,30)],
  adding=menus("Trello","File","Edit","View")+[B("School","text",300,80,200,30)]+[B(n,"text",300+i*300,130,200,30) for i,n in enumerate(["To do","Doing","Done"])]+[B("Card title","field",300,200,250,60),B("Add card","button",300,270,100,34),B("Share","button",1300,80,80,30),B("Create","button",700,44,90,30),B("Search","field",900,44,300,30)],
  board2=menus("Trello","File","Edit","View")+[B("School","text",300,80,200,30)]+[B(n,"text",300+i*300,130,200,30) for i,n in enumerate(["To do","Doing","Done"])]+[B("History essay","link",300,170,250,40),B("Add a card","button",300,220,250,34),B("Share","button",1300,80,80,30),B("Create","button",700,44,90,30),B("Search","field",900,44,300,30)],
  card=menus("Trello","File","Edit","View")+[B("History essay","text",300,80,200,30),B("Labels","button",300,120,80,30),B("Dates","button",400,120,80,30),B("Description","field",300,250,500,200),B("Save","button",300,470,120,34),B("Cancel","button",440,470,120,34),B("Close dialog","button",900,80,40,34)],
  saved=menus("Trello","File","Edit","View")+[B("History essay","text",300,80,200,30),B("Labels","button",300,120,80,30),B("Dates","button",400,120,80,30),B("It is about Rome.","text",300,250,500,60),B("Edit description","button",300,320,140,34),B("Close dialog","button",900,80,40,34)]),
  goes={("home","School"):(.5,"board"),("board","Add a card"):(.3,"adding"),("adding","Add card"):(.4,"board2"),("adding","return"):(.4,"board2"),("board2","History essay"):(.5,"card"),("card","Save"):(.3,"saved")},
  fields=["Card title","Description"],first={"adding":"Card title"}),
"discord":dict(open="Discord",delay=.6,start="home",pages=dict(
  home=menus("Discord","File","Edit","View")+[B("Friends","link",80,80,220,36),B("Nitro","link",80,120,220,36),B("Shop","link",80,160,220,36),B("leah","link",80,240,220,36),B("sam","link",80,280,220,36),B("Message @leah","field",330,900,1000,40),B("leah","text",330,30,100,24)],
  friends=menus("Discord","File","Edit","View")+[B("Friends","link",80,80,220,36),B("Nitro","link",80,120,220,36),B("Shop","link",80,160,220,36),B("leah","link",80,240,220,36),B("sam","link",80,280,220,36),B("Online","tab",430,30,80,30),B("All","tab",520,30,60,30),B("Pending","tab",590,30,90,30),B("Add Friend","tab",700,30,110,30),B("Search","field",330,90,900,36)],
  add=menus("Discord","File","Edit","View")+[B("Friends","link",80,80,220,36),B("Nitro","link",80,120,220,36),B("Shop","link",80,160,220,36),B("Online","tab",430,30,80,30),B("All","tab",520,30,60,30),B("Pending","tab",590,30,90,30),B("Add Friend","tab",700,30,110,30),B("You can add friends with their Discord username.","field",330,140,700,50),B("Send Friend Request","button",1050,145,180,40)]),
  goes={("home","Friends"):(.25,"friends"),("friends","Add Friend"):(.25,"add")},
  fields=["You can add friends with their Discord username."],first={"add":"You can add friends with their Discord username."})}
ORD={"discord":("Open Discord, go to friends, click add friend and type dragon fan twelve in the box, but don't send it.",lambda t:"dragon" in str(t).lower()),"outlook":("Open Outlook and go to inbox and write a mail to sam at example dot com about dragons.",lambda t:"sam@example.com" in t.get("To Recipients","") and "ragon" in t.get("Subject","") and "ragon" in t.get("Message body","")),
"planner":("Open Trello, go to the School board, add a card called history essay, write in the description that it is about Rome, and save it.",lambda t:"history" in t.get("Card title","").lower() and "rome" in t.get("Description","").lower())}
A=APPS[which]; ORDER,ok=ORD[which]
# Another order for the same pretend app, and what must be in its fields.
if "SAY" in os.environ: ORDER=os.environ["SAY"]; ok=lambda t:all(x in str(t).lower() for x in os.environ["WANT"].split("|"))
d=tempfile.mkdtemp(prefix="dive-flow-"); fifo=d+"/mic.wav"; os.mkfifo(fifo); pics=os.environ["TWELVE"]; os.makedirs(pics,exist_ok=True); DRAW=pics+"/draw"
if not os.path.exists(DRAW): subprocess.run(["swiftc","-O",HERE+"/screens/things.swift","-o",DRAW],check=True)
class World:
    def __init__(s): s.page="web"; s.at=None; s.text={}; s.bad=[]; s.saved=None; s.acts=[]; s.all=False; s.lock=threading.RLock(); s.show("web")
    over=None
    def things(s): return ([B("Use this address: "+s.over,"button",680,232,700,60)] if s.over and s.page=="compose" else [])+[dict(t,value=s.text.get(t["name"],"")) if t["kind"]=="field" else t for t in (WEB if s.page=="web" else A["pages"][s.page])]
    def show(s,p):
        with s.lock:
            s.page=p; s.at=A["first"].get(p,s.at if p!="web" else None); s.draw()
    def draw(s):
        t=s.things(); f=f"{pics}/{abs(hash_(json.dumps(t)))}"
        json.dump([dict(x,name=x["name"]+(": "+x["value"] if x.get("value") else "")) for x in t],open(f+".json","w"))
        if not os.path.exists(f+".png"): subprocess.run([DRAW,f+".json",f+".png"],check=True)
        shutil.copy(f+".png",d+"/s~"); json.dump(t,open(d+"/t~","w")); open(d+"/front","w").write("Comet" if s.page=="web" or which=="planner" else A["open"]); os.replace(d+"/s~",d+"/s.png"); os.replace(d+"/t~",d+"/t.json")
    def go(s,key):
        if g:=A["goes"].get((s.page,key)): threading.Timer(g[0],s.show,(g[1],)).start()
    def see(s,l):
        try: j=json.loads(l[7:])
        except Exception: return
        t=j.get("text",""); now=time.time()
        if j.get("t")!="log": return
        with s.lock:
            for m in re.finditer(r'(?:Doing|Step \d+): type_text \{"text":"(.*)',t):
                v=re.sub(r'(?<!\\)"$','',re.split(r'"\}|…: ',m[1])[0].rstrip("…"))
                try: v=json.loads('"'+v.rstrip("\\")+'"')
                except Exception: pass
                if t.startswith("Doing"): s.queue=v; continue
                s.type(v,now)
            if t.startswith("Typed it"): s.type(s.queue,now)
            if (m:=re.search(r"licked at (\d+),(\d+)",t)):
                x,y=int(m[1])*1512/1280,int(m[2])*1512/1280; hit=next((b for b in s.things() if b["at"][0]<=x<b["at"][0]+b["at"][2] and b["at"][1]<=y<b["at"][1]+b["at"][3]),None)
                s.acts.append((now,"click "+(hit["name"] if hit else "nothing"))); s.at=None if hit and hit["name"].startswith("Use this") else hit["name"] if hit and hit["kind"]=="field" else s.at; s.over=None
                if hit: s.go(hit["name"])
            if (m:=re.search(r'^Clicked "(.+?)".* while',t)): s.acts.append((now,"click "+m[1]+" (during speech)")); s.go(m[1])
            if (m:=re.search(r'Opened ([^("]+?)(?: \(| while |$)',t)): s.acts.append((now,"open "+m[1])); (s.page=="web" and A["open"].split()[-1].lower() in m[1].lower()) and threading.Timer(A["delay"],s.show,(A["start"],)).start()
            if (m:=re.search(r"Pressed (\S+)",t.replace("Tab was pressed","Pressed tab"))):
                k=m[1]; s.over=None; s.acts.append((now,"press "+k)); s.all=k=="cmd+a"; s.go(k)
                if k=="tab" and s.at in A["fields"]: s.at=A["fields"][(A["fields"].index(s.at)+1)%len(A["fields"])]
    queue=""
    def type(s,v,now):
        s.acts.append((now,"type "+repr(v[:28])+f" ({len(v)})"))
        if s.at not in [t["name"] for t in s.things()]: s.bad.append("typed nowhere: "+v[:30]); return
        s.text[s.at]=("" if s.all else s.text.get(s.at,""))+v; s.all=False; s.over=v if s.at=="To Recipients" and "@" in v else None; s.draw()
        if v.endswith("\n"): s.go("return")
json.dump({"provider":"claude","claude_model":os.environ.get("MODEL","claude-sonnet-5-6"),"effort":os.environ.get("EFFORT","medium"),"hearing":os.environ.get("HEARING","fast"),"listen":"smart","words":25,"memory":850,"speed":"fast","instructions":os.environ.get("INSTR","")},open(d+"/settings.json","w"))
w=World(); lines=[]
p=subprocess.Popen([binary],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,cwd=d,env=dict(os.environ,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=d+"/s.png",DIVE_THINGS=d+"/t.json",DIVE_FRONT=os.environ.get("FRONT") or d+"/front",DIVE_MIC_FILE=fifo))
threading.Thread(target=lambda:[(lines.append((time.time(),l)),w.see(l)) for l in p.stdout],daemon=True).start(); threading.Thread(target=speak,args=(fifo,),daemon=True).start()
T=d+"/timings.jsonl"; count=lambda:len(open(T).readlines()) if os.path.exists(T) else 0
def order(t):
    n=count(); at=len(lines); said.append(pcm("Daniel",t)); time.sleep(len(said[0])/32000+.3); end=time.time()+45; still=time.time(); seen=0
    while time.time()<end and (count()==n or time.time()-still<1.5):
        time.sleep(.05); busy=[l for _,l in lines[at:] if '"t":"work"' in l][-1:]
        if len(lines)!=seen or busy and '"on":true' in busy[0]: seen,still=len(lines),time.time()
    return spoke[0]/1000
t=time.time()
while time.time()-t<40 and not any("Hearing with" in l for _,l in lines): time.sleep(.2)
time.sleep(6)
for r in range(int(os.environ.get("ROUNDS","1"))):
    if r==0: order("Turn off dark mode."); was=count()
    w.over=None; w.show(os.environ.get("AT","web")); w.text={}; w.acts=[]; w.bad=[]; mark=len(lines); end=order(ORDER)
    acts=w.acts; gaps=[acts[i][0]-acts[i-1][0] for i in range(1,len(acts))]
    five=min((acts[i+4][0]-acts[i][0] for i in range(len(acts)-4)),default=None)
    rounds=sum(json.loads(l)["ms"].get("rounds",0) for l in open(T).readlines()[was:]); was=count()
    print(f"== {label} {which}: {'OK' if ok(w.text) and not w.bad else 'BAD '+json.dumps(w.text)[:300]+str(w.bad)} first {acts and round(acts[0][0]-end,2)} last {acts and round(acts[-1][0]-end,2)} actions {len(acts)} rounds {rounds} longest gap {gaps and round(max(gaps),2)}")
    print("   "+" | ".join(f"{a-end:.2f} {k}" for a,k in acts))
    open(f"{pics}/flow.log","a").writelines(f"{a-end:7.2f} {l}" for a,l in lines[mark:])
ended.set(); p.stdin.close(); p.wait(); shutil.rmtree(d,ignore_errors=True)
