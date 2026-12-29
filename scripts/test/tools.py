# Types orders to a rehearsal of Dive with the real AI and looks whether it picks the right tool. Nothing on the Mac is touched.
#   python3 scripts/test/tools.py [numbers]      DIVE= tries another build. Uses the user's own Claude account: about 25 requests.
import json,os,re,subprocess,sys,tempfile,threading,time,shutil
HERE=os.path.dirname(os.path.abspath(__file__)); DIVE=os.path.abspath(os.environ.get("DIVE",HERE+"/../../target/release/dive"))
ORDERS=[("Sort everything in my downloads into one folder for each month.",r'files .*"by":"month"'),
("Rename all pictures in the folder Trip on my desktop to Trip 1, Trip 2 and so on.",r'files .*rename'),
("What is the total on invoice.pdf in my downloads?",r'files .*read'),
("Make the last ten seconds of movie.mp4 on my desktop into its own clip.",r'film .*"last":10'),
("Make all photos in Pictures, in the folder Trip, smaller than 500 kilobytes.",r'film .*"kb":500'),
("When does the dog jump in the pool in movie.mp4 on my desktop?",r'film .*look'),
("In this mail, make the words big dragon bold.",r'edit .*bold'),
("Change small into big everywhere in the text I am writing.",r'edit .*"all":true'),
("Which tabs do I have open about cats?",r'tabs .*list'),
("Read this whole page in my browser and give me every price on it.",r'tabs .*read'),
("What is making my Mac so slow?",r'desk .*busy'),("Put Spotify in my Dock.",r'desk .*dock'),("Let Discord open by itself when I log in.",r'desk .*login'),("How fast is my internet?",r'desk .*speed'),
("Show me all my windows at once.",r'mission control'),("Put Notes in the top left corner and Safari in the bottom right.",r'top_left[\s\S]*bottom_right'),
("Save a picture of just this window for me.",r'record .*clip'),("Record my screen for thirty seconds with my voice.",r'record .*30'),
("Put the files back where they were before you sorted them.",r'files .*undo'),("Move a little slower from now on.",r'setting .*(slower|deliberate)')]
only=[int(n) for a in sys.argv[1:] if a!="-v" for n in a.split(",")] or range(1,len(ORDERS)+1)
d=tempfile.mkdtemp(prefix="dive-tools-"); json.dump({"provider":"claude","claude_model":"claude-sonnet-5-6","effort":"low","hearing":"fast","listen":"smart","words":25,"muted":True},open(d+"/settings.json","w"))
env=dict(os.environ,DIVE_DIR=d,DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=HERE+"/screens/mail.png",DIVE_THINGS=HERE+"/screens/mail.json",DIVE_FRONT="Outlook",DIVE_MIC_FILE="/dev/null")
def read(l):
    try: return json.loads(l[7:])
    except ValueError: return {}
lines=[]; p=subprocess.Popen([DIVE],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,env=env,cwd=d)
threading.Thread(target=lambda:[lines.append(l) for l in p.stdout],daemon=True).start(); time.sleep(8); bad=0
T=d+"/timings.jsonl"; count=lambda:len(open(T).readlines()) if os.path.exists(T) else 0
for n in only:
    say,want=ORDERS[n-1]; c,a,t=count(),len(lines),time.time(); p.stdin.write(say+"\n"); p.stdin.flush()
    while time.time()-t<60 and (count()==c or time.time()-t<4): time.sleep(0.1)
    time.sleep(1.5); got=[read(l) for l in lines[a:]]; text="\n".join(j.get("text","") for j in got if j.get("t")=="log")
    ok=bool(re.search(want,text)); bad+=not ok
    print("ok  " if ok else "BAD ",n,say,f"({time.time()-t-1.5:.1f} s)","" if ok and "-v" not in sys.argv else "\n"+text[:1800]+"\n   said: "+" | ".join(str(j.get("text")) for j in got if j.get("t")=="said"),flush=True)
p.stdin.close(); p.wait(); shutil.rmtree(d,ignore_errors=True); print("wrong:",bad,"of",len(list(only)))
