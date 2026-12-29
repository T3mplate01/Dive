# Speaks sentences into a file with this Mac's own voices and lets Dive hear that instead of the microphone. Prints what it would show; nothing on the Mac is touched.
#   python3 scripts/test/voice.py SECONDS "Daniel|Open my downloads folder.|3" "Karen|Stop.|2"      voice | sentence | silence after it
# Uses the user's own Claude account for whatever needs the AI.
import subprocess,sys,os,json,time,wave,tempfile,shutil,threading
HERE=os.path.dirname(os.path.abspath(__file__))
binary,secs=os.environ.get("DIVE",os.path.join(HERE,"../../target/release/dive")),float(sys.argv[1])
d=tempfile.mkdtemp(prefix="dive-voice-")
q=lambda s:b"\0\0"*int(16000*s)
pcm=q(0.6)
for i,part in enumerate(sys.argv[2:]):
    v,t,p=part.split("|"); f=f"{d}/{i}.wav"
    subprocess.run(["say","-v",v,"-o",f,"--data-format=LEI16@16000",t],check=True)
    w=wave.open(f); pcm+=w.readframes(w.getnframes())+q(float(p))
# a room is never quite silent
import array,random
a=array.array("h",pcm); random.seed(1); a=array.array("h",[max(-32768,min(32767,x+random.randint(-14,14))) for x in a])
w=wave.open(f"{d}/all.wav","wb"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes((a+array.array("h",[random.randint(-14,14) for _ in range(16000*90)])).tobytes()); w.close()
json.dump({"provider":"claude","claude_model":"claude-sonnet-5-6","effort":"medium","hearing":os.environ.get("HEARING","fast"),"listen":"smart","words":15,"memory":200},open(f"{d}/settings.json","w"))
if os.environ.get("HISTORY"): shutil.copy(os.environ["HISTORY"],f"{d}/history.jsonl")   # what was said before
env=dict(os.environ,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=os.environ.get("SCREEN",f"{HERE}/screens/page.png"),DIVE_MIC_FILE=f"{d}/all.wav")
p=subprocess.Popen([binary],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=env)
threading.Timer(secs,lambda:p.stdin.close()).start()
drop=("level","config","access","auth","init","muted","work","hearing","unheard")
for l in p.stdout:
    try: j=json.loads(l[7:])
    except Exception: j={}
    if j.get("t") in drop: continue
    print(l.rstrip()[:230],flush=True)
p.wait()
t=f"{d}/timings.jsonl"
if os.path.exists(t): print(open(t).read())
shutil.rmtree(d)
