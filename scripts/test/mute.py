# "Dive, mute" and "Dive, unmute" by voice, from a sound file: what must not count comes first each time. Nothing on the Mac is touched, no account is used.
#   python3 scripts/test/mute.py        about a minute; VOICES="Daniel:cohere,Karen:fast" for others (voice:hearing)
import array,json,os,random,shutil,subprocess,sys,tempfile,threading,time,wave
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
FAKE='''#!/usr/bin/env python3
import json,sys
def say(v): print(json.dumps(v),flush=True)
for l in sys.stdin:
    v=json.loads(l)
    if v["type"]=="user": say({**v,"isReplay":True}); say({"type":"result","result":"[[QUIET]]"})
'''
# Starts muted. A sentence, and whether Dive is muted after it.
SAID=[("Unmute.",True),("Open Safari.",True),("Dive, unmute my Mac.",True),("Dive, unmute.",False),("Mute.",False),("Dive, mute the music.",False),("Hey Dive, mute.",True),("Mute.",True),("Open Notes.",True),("Hey Dive, unmute.",False),("Dive, mute.",True),("Hey Dive. [[slnc 700]] Unmute.",False),("Hey Dive. [[slnc 700]] Mute.",True)]
LEAD,GAP=12.0,2.2
both=threading.Lock(); bad=[0]
def run(voice,hearing):
    d=tempfile.mkdtemp(prefix="dive-mute-"); home,own=os.path.expanduser("~"),d+"/home"; os.makedirs(own+"/.local/bin")
    for a in [x for x in os.listdir(home) if x!=".local"]+[".local/"+x for x in os.listdir(home+"/.local") if x!="bin"]+[".local/bin/"+x for x in os.listdir(home+"/.local/bin") if x!="claude"]: os.symlink(f"{home}/{a}",f"{own}/{a}")
    open(own+"/.local/bin/claude","w").write(FAKE); os.chmod(own+"/.local/bin/claude",0o755)
    json.dump({"provider":"claude","hearing":hearing,"listen":"smart","muted":True},open(d+"/settings.json","w"))
    q=lambda s:array.array("h",bytes(2*int(16000*s))); pcm=q(LEAD); at=[]
    for i,(t,_) in enumerate(SAID):
        f=f"{d}/{i}.wav"; subprocess.run(["say","-v",voice,"-o",f,"--data-format=LEI16@16000",t],check=True)
        w=wave.open(f); a=array.array("h",w.readframes(w.getnframes())); loud=[k for k,x in enumerate(a) if abs(x)>600]; at.append((len(pcm)+loud[0])/16000); end=(len(pcm)+loud[-1])/16000; at[-1]=(at[-1],end); pcm+=a+q(GAP)
    random.seed(1); pcm=array.array("h",[max(-32768,min(32767,x+random.randint(-14,14))) for x in pcm+q(20)])
    w=wave.open(d+"/all.wav","wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(pcm.tobytes()); w.close()
    env=dict(os.environ,HOME=own,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=HERE+"/screens/mail.png",DIVE_THINGS=HERE+"/screens/mail.json",DIVE_FRONT="Notes",DIVE_MIC_FILE=d+"/all.wav")
    seen=[]; p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env,cwd=d)
    threading.Thread(target=lambda:[seen.append((time.time(),json.loads(l[7:]))) for l in p.stdout if l[7:8]=="{"],daemon=True).start()
    time.sleep(at[-1][1]+4); p.stdin.close(); p.wait(); kept="".join(open(d+"/"+f).read() for f in ("activity.log","history.jsonl") if os.path.exists(d+"/"+f)); shutil.rmtree(d,ignore_errors=True)
    out=[]; on=[t for t,j in seen if j.get("text","").startswith(("Microphone is on","Muted: only"))]
    def check(what,ok,why=""): out.append(("ok  " if ok else "BAD ")+f"{voice} ({hearing}) {what}"+("" if ok else f" -> {why}")); bad[0]+=not ok
    if not on: check("the microphone file started",False,seen[-5:])
    else:
        rel=[(t-on[0],j) for t,j in seen]; muted=True
        for i,(t,want) in enumerate(SAID):
            to=at[i+1][0]+.2 if i+1<len(SAID) else 1e9; now=[(x-at[i][1],j) for x,j in rel if at[i][0]<=x<to]; flips=[(x,j["v"]) for x,j in now if j["t"]=="muted"]; was=muted; muted=flips[-1][1] if flips else muted
            check(f"\"{t}\" leaves it {'muted' if want else 'listening'}"+(f", {flips[-1][0]:.2f} s after the last word" if flips else ""),muted==want and len(flips)==(was!=want),flips)
            if was and want: check("  and shows nothing of it",not any(j["t"] in ("heard","hearing","said","did","called","log","problem") and not j.get("text","").startswith("Hearing with") for _,j in now),[j for _,j in now])
        check("nothing heard while muted is kept",not any(x in kept for x in ("Safari","Notes.","my Mac")),[l for l in kept.splitlines() if "Safari" in l or "my Mac" in l])
    with both: print("\n".join(out),flush=True)
who=[v.split(":") for v in os.environ.get("VOICES","Daniel:cohere,Samantha:cohere,Karen:fast").split(",")]
all_=[threading.Thread(target=run,args=w) for w in who]; [t.start() for t in all_]; [t.join() for t in all_]
print("wrong:",bad[0]); sys.exit(bad[0]>0)
