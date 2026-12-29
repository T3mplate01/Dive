# How soon a model starts eight ordinary orders, with Dive's own prompt and tools; nothing really happens.
#   python3 scripts/test/models.py claude-sonnet-5-6 medium 1
# Uses the user's own Claude account: about nine requests a round.
import subprocess,json,sys,time,os,threading,queue
import tempfile
HERE=os.path.dirname(os.path.abspath(__file__)); dive=os.path.join(HERE,"../../target/release/dive"); S=tempfile.mkdtemp(prefix="dive-models-"); os.mkdir(S+"/w")
model,effort,reps=sys.argv[1],sys.argv[2],int(sys.argv[3])
os.environ.update(DIVE_DRY_RUN="1",DIVE_FAKE_SCREEN=HERE+"/screens/page.png",DIVE_SAID=S+"/said.txt",CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
sys_=subprocess.run([dive,"prompt"],capture_output=True,text=True).stdout
mcp=json.dumps({"mcpServers":{"dive":{"command":dive,"args":["mcp"]}}})
p=subprocess.Popen(["claude","-p","--input-format","stream-json","--output-format","stream-json","--verbose","--include-partial-messages","--replay-user-messages","--model",model,"--effort",effort,"--system-prompt",sys_,"--setting-sources","project","--no-session-persistence","--disable-slash-commands","--strict-mcp-config","--mcp-config",mcp,"--tools","Read,WebSearch","--allowedTools","Read","WebSearch","mcp__dive"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,cwd=S+"/w")
q=queue.Queue(); threading.Thread(target=lambda:[q.put((time.time(),l)) for l in p.stdout],daemon=True).start()
def ask(t):
    t0=time.time(); p.stdin.write(json.dumps({"type":"user","message":{"role":"user","content":[{"type":"text","text":t}]}})+"\n"); p.stdin.flush()
    start=act=word=None; tools=[]
    while True:
        at,l=q.get(timeout=90); v=json.loads(l); e=v.get("event",{})
        if e.get("type")=="content_block_start":
            b=e["content_block"]
            if b["type"]=="tool_use" and start is None: start=at-t0
            if b["type"]=="text" and word is None: word=at-t0
        if v["type"]=="assistant":
            for c in v["message"]["content"]:
                if c["type"]=="tool_use":
                    act=act or at-t0; tools.append(c["name"].split("__")[-1]+" "+json.dumps(c["input"])[:70])
        if v["type"]=="result": return act,word,at-t0,tools,v.get("result","")[:70]
O=["Mute the sound and then open my downloads folder.","Move the newest screenshot on my desktop to my documents.","Turn on dark mode.","Open Safari and go to bandlab dot com.","Make the window in front fill the left half of the screen.","Write a note that says buy milk and eggs.","Click the blue button on the right.","Write an email to Leah that I'm running late."]
ask("[10:00, Wednesday 23 December 2026] [Said to you] Hey Dive, what's 2 plus 2?")
r=[]
for n in range(reps):
    for o in O:
        open(S+"/said.txt","w").write(o+"\n")
        a,w,d,t,s=ask("[10:01, Wednesday 23 December 2026] [Heard] "+o); r.append((a,d)); print(f"{model[7:]:11} {effort:6} act {a and round(a,2)} word {w and round(w,2)} done {d:.1f} | {o[:34]} | {' ; '.join(t)[:200]} | {s}",flush=True)
a=sorted(x[0] for x in r if x[0]); d=sorted(x[1] for x in r); print("SUM",model,effort,"first act median",round(a[len(a)//2],2),"done median",round(d[len(d)//2],1),"no act",sum(1 for x in r if not x[0]))
p.kill()
