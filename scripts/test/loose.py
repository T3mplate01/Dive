# Speaks 33 loose orders, as in real use, about full windows (55 to 90 things) to a rehearsal of Dive, and times each until the last thing it asks for is done. Nothing on the Mac is touched.
#   python3 scripts/test/loose.py ROUNDS LABEL [numbers, also one more than once]      DIVE=, EFFORT=, HEARING= and TWELVE= as for twelve.py. About 45 requests a round, 3 minutes.
import os; exec(open(os.path.dirname(os.path.abspath(__file__))+"/twelve.py").read().split("def run(r):")[0])
def things(*rows): return [dict(name=n,kind=k,value="on" if k=="checkbox" else "",at=[round(v*1.18125) for v in (x-w/2,y-h/2,w,h)]) for k,n,x,y,w,h in rows]
bar=lambda app,m:[("menu",t,30+i*62,13,56,20) for i,t in enumerate([app]+m)]
WHO=["M. Visser","J. Okafor","School office","P. Lindqvist","T. Romero","Library","A. Moreau"]; WHAT=["Trip on Thursday","Change your password","New timetable","Test moved to January","Books to hand in","Open evening","Homework for week 1"]
SCHOOL=things(*bar("Comet",["File","Edit","View","History","Bookmarks","Window","Help"]),("button","Back",30,75,26,22),("button","Forward",62,75,26,22),("button","Reload",94,75,26,22),("field","Address and search bar",600,75,900,24),
  *[("tab",t,120+i*200,45,190,24) for i,t in enumerate(["Messages - Schoolnet","YouTube","Register - Schoolnet"])],*[("link",t,80,130+i*46,120,22) for i,t in enumerate(["Today","Agenda","Grades","Absence","Study guides","Assignments","Inbox 2"])],
  ("button","Previous",330,115,70,24),("button","Next",410,115,60,24),("text","Week 53",490,115,70,20),("button","Print",1200,115,60,24),*[("link",t,330,170+i*60,150,24) for i,t in enumerate(WHO)],*[("link",t,560,170+i*60,220,24) for i,t in enumerate(WHAT)],
  *[("text",f"{d} hour {h} {l}",800+c*150,170+r*34,140,20) for c,d in enumerate(["Mon","Tue","Wed"]) for r,(h,l) in enumerate(zip(range(1,14),["maths","biology","history","English","chemistry","geography","art","music","free","maths","French","physics","sports"]))])
CAL=things(*bar("Calendar",["File","Edit","View","Window","Help"]),*[("button",t,60+i*90,50,80,24) for i,t in enumerate(["Calendars","Add Event"])],*[("button",t,480+i*70,50,64,24) for i,t in enumerate(["Day","Week","Month","Year"])],("field","Search",1150,50,200,24),
  *[("button",t,960+i*110,90,100,24) for i,t in enumerate(["Previous week","Today","Next week"])],*[("checkbox",t,80,130+i*28,140,20) for i,t in enumerate(["Home","Work","Personal","Holidays","Birthdays"])],
  *[("text",f"{d} {t}",260+c*145,140+r*66,135,20) for c,d in enumerate(["Mon 28","Tue 29","Wed 30","Thu 31","Fri 1","Sat 2","Sun 3"]) for r,t in enumerate(["09:00","11:00 maths","13:00 lunch","15:00 history","17:00","19:00 dinner","21:00","22:00"])])
CHAT=things(*bar("Claude",["File","Edit","View","Window","Help"]),("button","New chat",110,110,150,26),("button","Search",110,145,150,26),*[("link",t,110,190+i*32,160,22) for i,t in enumerate(["Garden planner","School helper","Trip budget","Chess notes","Recipe app","Podcast script","Room layout","Essay on Rome","Weather widget","Music list","Bike repair","Old laptop","Science fair","Photo sorting"])],
  *[("text",t,700,120+i*30,520,20) for i,t in enumerate(["The plan is ready, have a look","I changed three files","All tests pass","What should I do next?"]*4)],("button","Copy",480,620,60,22),("button","Retry",550,620,60,22),("field","Write your prompt to Claude",660,690,560,40),("button","Send",980,690,50,30))
# What the app does not name, like some buttons in web apps: only in the picture.
DRAWN=things(("button","Chat",60,60,70,26),("button","Cowork",140,60,70,26),("button","Code",220,60,70,26))
S,C,H=("Comet",SCHOOL,"Comet=Messages - Schoolnet - Comet"),("Calendar",CAL,""),("Claude",CHAT,"")
at=lambda x,y:rf"licked at (?:{'|'.join(str(x+d) for d in range(-75,76))}),(?:{'|'.join(str(y+d) for d in range(-13,14))})\b"
shut=r"applescript.*[Ss]choolnet|[Pp]ressed cmd\+w|^Done \("; typed=r"Typed it"
ORDERS=[("Daniel",o,s,w) for s,o,w in [
(C,"Okay, can you go to my browser?",["Opened .*[Cc]omet"]),(S,"Now press on the, uh, continue with the assignments.",[at(80,360)]),(S,"Click on the first message, the first one.",[at(330,170)+"|"+at(560,170)]),(S,"No, it was the one about the password.",[at(560,230)+"|"+at(330,230)]),
(S,"Okay, whatever, okay. Close all the Schoolnet tabs.",[shut]),(S,"Next week.",[at(410,115)]),(S,"Go back to my calendar.",["Opened .*[Cc]alendar"]),(S,"Close Schoolnet and go back to Calendar.",[shut,"Opened .*[Cc]alendar"]),
(C,"Full screen.",[r'fullscreen|cmd\+ctrl\+f|ctrl\+cmd\+f|^Done \(']),(C,"Create a new event.",[at(150,50)+r"|Pressed cmd\+n|keystroke \\\"n"]),(H,"Okay, go to the coworker.",[at(140,60)]),(H,"New.",[at(110,110)+r"|Pressed cmd\+n"]),
(H,"Okay, now tell him to make it twice as short with the whole plan.",[typed,r"Pressed return|"+at(980,690)]),(H,"Now tell Claude why the sky is blue, and also how I can make my own telescope.",[typed,r"Pressed return|"+at(980,690)]),
(C,"Okay, go to the week after this one.",[at(1180,90)]),(S,"Open the one about the new timetable and print it.",[at(560,290)+"|"+at(330,290),at(1200,115)+r"|Pressed cmd\+p"]),(S,"Click on the one from the library.",[at(330,470)+"|"+at(560,470)]),(C,"Only show me my own birthdays and the holidays, turn the rest off.",[at(80,130),at(80,158),at(80,186)]),
(H,"Go to the one about my bike, the repair one.",[at(110,510)]),(S,"What about my grades? Go there.",[at(80,222)]),
(C,"Make an event for the dentist on Thursday at three.",[r"(?i)dentist"]),(S,"Open YouTube in Safari and look for quiet piano music.",[r"Opened https?://\S*youtube"]),(S,"Put this window on the left and open Notes on the right.",[r'"do":"left"|position',r'"do":"right"|position']),
(S,"Play something calm on Spotify.",[r"Opened (?:https?://open\.)?spotify\S*|open .*spotify:"]),(H,"Ask it if it can also do this in Rust, and then go to the one with the recipes.",[typed,r"Pressed return|"+at(980,690),at(110,318)]),
# What is no click or key: looking, drawing, searching, the calendar.
(S,"Make all the words that say maths pink, on my screen.",[r"(?:recolor|replace_text) .*maths"]),(S,"Draw a big red heart in the middle of my screen, like a really nice one.",[r"draw "]),(H,"Look up how tall the Eiffel Tower is and tell Claude that.",["look_up ",typed,r"Pressed return|"+at(980,690)]),
(S,"Keep an eye on this page and tell me when there is a new message from the library.",[r"watch |Looking at your screen live"]),(S,"Which of these things on my screen is the darkest, can you circle it?",[r"show "]),(C,"Can you put in my calendar to clean the garage on Wednesday?",[r"(?i)garage"]),(C,"Put on every Sunday that I have to call grandma, at five.",[r"(?i)grandma"]),
(C,"Move the dentist to four o'clock instead.",[r"(?i)dentist"])]]
def run(r):
    ended.clear(); said.clear(); d=tempfile.mkdtemp(prefix="dive-loose-"); fifo=d+"/mic.wav"; os.mkfifo(fifo)
    json.dump({"provider":"claude","claude_model":os.environ.get("MODEL","claude-sonnet-5-6"),"effort":os.environ.get("EFFORT","low"),"hearing":os.environ.get("HEARING","cohere"),"listen":"smart","words":25,"memory":200,"speed":"fast"},open(d+"/settings.json","w"))
    n=[0]; now=[S]
    def put(name,text): open(d+"/~","w").write(text); os.replace(d+"/~",d+"/"+name)
    def show(s):
        app,all_,pages=now[0]=s; key=hash_(app+str(n[0]%4)); f=f"{out}/loose-{key}.png"
        if not os.path.exists(f): json.dump(all_+DRAWN*(app=="Claude"),open(d+"/drawn.json","w")); subprocess.run(["osascript","-l","JavaScript",HERE+"/screens/loose.js",f,d+"/drawn.json",str(n[0]%4)],check=True,stdout=subprocess.DEVNULL)
        shutil.copy(f,d+"/~p"); os.replace(d+"/~p",d+"/screen.png"); put("things.json",json.dumps(all_)); put("front",app); put("pages",pages)
    # Whatever is done shows, as in a real app.
    def see(l):
        if re.search(r"licked at|Pressed |Typed it|: Opened |\"Opened |fullscreen \(",l): n[0]+=1; show(now[0])
    show(S); lines=[]
    env=dict(os.environ,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=d+"/screen.png",DIVE_THINGS=d+"/things.json",DIVE_FRONT=d+"/front",DIVE_PAGES=d+"/pages",DIVE_MIC_FILE=fifo)
    p=subprocess.Popen([binary],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=env,cwd=d)
    threading.Thread(target=lambda:[(lines.append(l),see(l)) for l in p.stdout],daemon=True).start(); threading.Thread(target=speak,args=(fifo,),daemon=True).start()
    T=d+"/timings.jsonl"; count=lambda:len(open(T).readlines()) if os.path.exists(T) else 0
    def order(v,t):
        c,a=count(),len(lines); said.append(pcm(v,t)); time.sleep(len(said[0])/32000+0.3); still=time.time(); seen=0; end=time.time()+60
        def under_way(): return '"t":"heard"' in next((l for l in reversed(lines[a:]) if any(f'"t":"{k}"' in l for k in ("heard","ack","did","said","unheard"))),"")
        while time.time()<end and (count()==c or time.time()-still<1.5 or under_way()):
            time.sleep(0.05); busy=[l for l in lines[a:] if '"t":"work"' in l][-1:]
            if len(lines)!=seen or busy and '"on":true' in busy[0]: seen,still=len(lines),time.time()
        return [json.loads(l) for l in open(T).readlines()[c:]] if count()>c else [],lines[a:]
    t=time.time()
    while time.time()-t<40 and not any("Hearing with" in l for l in lines): time.sleep(0.2)
    time.sleep(7); order(*WARM); res=[]
    for i in only or range(1,len(ORDERS)+1):
        v,o,s,want=ORDERS[i-1]
        show(s); time.sleep(0.4); trips,l=order(v,o); end=max((x["at"]-x["ms"]["done"] for x in trips),default=0); left=list(want); last=None; did=[]; idle=False
        for line in l:
            try: j=json.loads(line[7:])
            except Exception: continue
            t=str(j.get("text",""))
            # Without the AI it says the name of what it clicked, and not where.
            if (m:=re.match(r'Clicked "(.*?)"',t)) and (hit:=[x["at"] for x in s[1] if x["name"]==m[1]]): x,y,w,h=hit[0]; t=f"Clicked at {round((x+w/2)/1.18125)},{round((y+h/2)/1.18125)} {t}"
            if j.get("t") not in ("log","did") or not re.search(r"licked at|Pressed |Typed it|Opened |^Done \(|fullscreen|window|applescript|Closed|screenshot|shell|recall|look_up|recolor|replace_text|draw|watch|show",t) or t.startswith("Doing: do "): continue
            if idle: idle=False; continue
            idle=bool(re.search(r'applescript \{"script":"(return[^a-z]*|delay 0)"',t))
            if j["t"]=="log": did.append(t[:70])
            while left and re.search(left[0],t): left.pop(0); last=round(j["at"]-end)
        # Several in one step count in any order.
        if left and all(any(re.search(w,line) for line in l) for w in want): left=[]; last=max(round(int(m[1])-end) for x in l if '"t":"log"' in x and any(re.search(w,x) for w in want) for m in [re.search(r'"at":(\d+)',x)] if m)
        res.append(dict(n=i,order=o,ok=not left,last=last,rounds=sum(x["ms"].get("rounds",0) for x in trips),did=did,asked=max((x["ms"].get("asked") or 0 for x in trips),default=0)))
        x=res[-1]; print(f"{label} {r} {i:2} {'ok ' if x['ok'] else 'BAD'} last {x['last']} asked {x['asked']} rounds {x['rounds']} | {o[:44]} | "+" ; ".join(did)[:330],flush=True)
    open(f"{out}/{label}.jsonl","a").writelines(json.dumps(x)+"\n" for x in res); open(f"{out}/{label}-{r}.log","a").writelines(lines)
    ended.set(); p.stdin.close(); p.wait(); shutil.rmtree(d,ignore_errors=True)
for r in range(1,rounds+1): run(r)
