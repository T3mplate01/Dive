# Watches a pretend camera for something that takes a tenth of a second, with the real AI, and shows how often Dive chose to look.
#   python3 scripts/test/fast-watch.py [tell once other none do do-looking do-rule do-yes do-close do-words do-newer do-none]
# Under a minute each, and each can run beside the others; needs ffmpeg. Uses a little of the Claude limit. Nothing on the Mac is touched
import json,os,shutil,subprocess,sys,tempfile,threading,time
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
d=tempfile.mkdtemp(prefix="dive-watch-"); cam=d+"/cam.jpg"
def draw(name,boxes,seed): subprocess.run(["ffmpeg","-v","error","-y","-f","lavfi","-i","color=c=gray:s=1280x720","-vf",",".join(["drawbox=x=0:y=560:w=1280:h=160:color=brown:t=fill",*boxes,f"noise=alls=6:all_seed={seed}"]),"-frames:v","1",name],check=True)
hand=lambda gap:[f"drawbox=x=560:y=240:w=40:h=200:color=beige:t=fill",f"drawbox=x={600+gap}:y=260:w=40:h=180:color=beige:t=fill","drawbox=x=540:y=420:w=170:h=140:color=beige:t=fill"]
lamp=["drawbox=x=900:y=200:w=60:h=60:color=red:t=fill"]; off=["drawbox=x=900:y=200:w=60:h=60:color=black:t=fill"]
for i in range(4): draw(f"{d}/still{i}.jpg",hand(50)+off,i)
draw(d+"/lamp.jpg",hand(50)+lamp,9); draw(d+"/snap.jpg",hand(0)+off,9)
now=["still"]; run=[True]
def film():
    i=0
    while run[0]:
        shutil.copyfile(f"{d}/still{i%4}.jpg" if now[0]=="still" else f"{d}/{now[0]}.jpg",d+"/next.jpg"); os.replace(d+"/next.jpg",cam); i+=1; time.sleep(1/15)
threading.Thread(target=film,daemon=True).start()
def go(orders,what,at,front="Finder",rules=()):
    own=tempfile.mkdtemp(prefix="dive-watch-"); json.dump({"provider":"claude","hearing":"fast","muted":True},open(own+"/settings.json","w")); json.dump(list(rules),open(own+"/rules.json","w"))
    p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=dict(os.environ,DIVE_DIR=own,DIVE_DRY_RUN="1",DIVE_FAKE_CAMERA=cam,DIVE_FAKE_SCREEN=HERE+"/screens/page.png",DIVE_FRONT=front),cwd=own); t0=[0]
    def read():
        for l in p.stdout:
            try: j=json.loads(l[7:])
            except Exception: continue
            if isinstance(j,dict) and j.get("t") in ("log","said","ack") and "Hearing" not in j.get("text",""): print(f"{time.time()-t0[0]:6.2f} {j['t']} {(j.get('text') or j.get('word') or '')[:230]}",flush=True)
    threading.Thread(target=read,daemon=True).start(); time.sleep(6); t0[0]=time.time()
    for t,do in sorted([(t,o) for t,o in orders]+[(t,None) for t in at],key=lambda x:x[0]):
        time.sleep(max(0,t0[0]+t-time.time()))
        if do: print(f"{time.time()-t0[0]:6.2f} ASKED {do}",flush=True); p.stdin.write(do+"\n"); p.stdin.flush()
        else: now[0]=what; print(f"{time.time()-t0[0]:6.2f} ---- it happens, for 0.13 s",flush=True); time.sleep(.13); now[0]="still"
    time.sleep(9); p.stdin.write("Stop watching\n"); p.stdin.flush(); time.sleep(3); p.stdin.close(); p.wait(); shutil.rmtree(own,ignore_errors=True)
TAB="every time the little lamp in front of me turns red, open a new tab. It's only on for a tenth of a second."
CASES={
"tell":lambda:go([(0,"Watch my camera and tell me every time the little lamp turns red. It's only on for a tenth of a second.")],"lamp",(5,10,15,21,27)),
"once":lambda:go([(0,"Watch my camera and tell me when the two upright white bars touch, it is very quick.")],"snap",(5,)),
"other":lambda:go([(0,"Watch my camera and tell me when I clap my hands.")],"lamp",(5,9)),
"none":lambda:go([(0,"Watch my camera and tell me when somebody comes in.")],"still",(12,)),
# Doing something at that moment: each should press cmd+t once.
"do":lambda:go([(0,"E"+TAB[1:])],"lamp",(9,15,21,27),"Safari"),
"do-looking":lambda:go([(0,"Keep looking at my camera."),(5,"E"+TAB[1:])],"lamp",(12,18,24),"Safari"),
"do-rule":lambda:go([(0,"Keep looking at my camera.")],"lamp",(14,20,26),"Safari",["Every time the little lamp in front of me turns red for a tenth of a second, you open a new tab."]),
"do-yes":lambda:go([(0,"Whenever the lamp turns red, you have to open a new tab, okay?"),(8,"Yes, okay."),(14,"Are you watching?")],"lamp",(20,26),"Safari"),
"do-close":lambda:go([(0,"As soon as the two upright white bars on my camera touch, which is very quick, close this tab.")],"snap",(9,14),"Safari"),
# Two rules for one moment, as the user has them: only the newer one may happen, so nothing is ever sent.
"do-newer":lambda:go([(0,"Keep looking at my camera.")],"lamp",(13,18,23,28),"Safari",["Whenever the lamp turns red for a tenth of a second, send it.","When whenever the lamp turns red, you send it, okay?","Whenever the lamp turns red, you have to open a new tab, okay?"]),
# How it was said on 2026-12-29, when nothing happened: each should be taken on, with the camera opened for the first.
"do-words":lambda:go([(0,"Whenever I snap my finger, you have to open a new tab, okay?"),(10,"Every time I snap this, you open a new tab immediately after I snap."),(20,"As soon as I snap my finger, what I need you to do is to open up a new tab.")],"still",(28,),"Safari"),
"do-none":lambda:go([(0,"Look at my camera, and every time I clap my hands, open a new tab.")],"lamp",(9,14,19),"Safari"),
}
for c in sys.argv[1:] or ["tell","once","other","none"]: print("==",c,flush=True); CASES[c]()
run[0]=False; time.sleep(.3); shutil.rmtree(d,ignore_errors=True)
