import socket,json,time,os,sys
P=os.path.expanduser("~/Library/Application Support/Dive/hand.sock")
def ask(m):
    s=socket.socket(socket.AF_UNIX); s.settimeout(40); s.connect(P); s.sendall((json.dumps(m)+"\n").encode()); d=b""
    while not d.endswith(b"\n"):
        c=s.recv(4096)
        if not c: break
        d+=c
    return json.loads(d) if d else None
if sys.argv[1]=="wait":
    end=time.time()+float(sys.argv[2]); t0=time.time()
    while time.time()<end:
        t=time.time(); r=ask({"go":None}); ms=(time.time()-t)*1000; ask({"did":None})
        if ms>30 or r!={"ok":True}: print(f"{t-t0:5.1f}s asked, got {r} after {ms:.0f} ms",flush=True)
        time.sleep(.2)
    print("done",flush=True)
else: print(ask(json.loads(sys.argv[1])))
