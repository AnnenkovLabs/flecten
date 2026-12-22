import base64, http.server, json, os, pathlib, socket, subprocess, threading, time

box = pathlib.Path(os.environ["SANDBOX"])
ipc = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]) / "hypr" / os.environ["HYPRLAND_INSTANCE_SIGNATURE"]
page = b"""<!doctype html><meta charset=utf-8><title>agent</title>
<body style="margin:0;font:24px monospace;background:#615c58">
<input id=i style="display:block;width:90%;height:70px">
<input id=r type=range value=0 style="display:block;margin:0;width:350px;height:60px">
<div style="padding:20px">ordinary word</div>
<div id=src draggable=true style="position:absolute;top:250px;width:100px;height:100px;background:red">A</div>
<div id=dst style="position:absolute;top:250px;left:200px;width:100px;height:100px;background:green">B</div>
<script>
src.ondragstart=e=>e.dataTransfer.setData('text/plain','drop');
dst.ondragover=e=>e.preventDefault();
dst.ondrop=e=>{e.preventDefault();send({dropped:e.dataTransfer.getData('text/plain')})};
const send = o => fetch('/e',{method:'POST',body:JSON.stringify(o)});
i.oninput=()=>send({text:i.value}); r.oninput=()=>send({slider:+r.value});
document.onselectionchange=()=>send({selection:getSelection().toString().trim()});
document.onmouseup=()=>send({up:true});
document.onmousemove=e=>send({offset:e.screenY-e.clientY});
send({ready:true});
</script>"""
events = []
class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(page)

    def do_POST(self):
        events.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *args):
        pass
def wait(check):
    for _ in range(500):
        if result := check():
            return result
        time.sleep(.04)
    raise AssertionError((check.__code__.co_firstlineno, windows(), events[-4:], received()))
def request(*args):
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(str(ipc / ".socket.sock"))
        s.sendall(("flamewake " + " ".join(map(str, args))).encode())
        return s.makefile().read().strip()
def send(*args):
    while (result := request(*args)) == "later":
        time.sleep(.05)
    assert result == "ok", (args, result)
def windows():
    return json.loads(request("windows"))
def text(value):
    send("text", base64.b64encode(value.encode()).decode())
def received():
    return record.read_bytes() if record.exists() else b""
def point(x, y):
    send("point", chrome["id"], chrome["x"] + x, top + y)
def click(button=272):
    send("button", button, 1)
    time.sleep(.035)
    send("button", button, 0)
    time.sleep(.05)
def picture():
    time.sleep(.35)
    return subprocess.check_output(["grim", "-t", "ppm", "-"]).split(b"\n", 3)[-1]
def changed(pic):
    return sum(abs(a - b) > 20 for a, b in zip(before, pic)) // 3
def press(code, duration=.04):
    user.write(f"\x02{code} 1\n".encode())
    time.sleep(duration)
    user.write(f"\x02{code} 0\n".encode())
    time.sleep(.06)
def expect(value):
    while (line := stream.readline()) and not line.startswith("flamewake>>"):
        pass
    assert line.strip() == "flamewake>>" + value, line
record = box / "input"
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page)
threading.Thread(target=server.serve_forever, daemon=True).start()
log = open(box / "clients.log", "w")
time.sleep(.4)
user = subprocess.Popen([os.environ["SANDBOX_USER"]], stdin=subprocess.PIPE, bufsize=0).stdin
subprocess.Popen(["google-chrome-stable", "--ozone-platform=wayland", "--no-sandbox", "--no-first-run", "--disable-gpu",
                  "--password-store=basic", "--disable-background-networking", "--proxy-server=http://127.0.0.1:9", "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1", "--user-data-dir=" + str(box / "chrome"),
                  "--class=agentchrome", f"--app=http://127.0.0.1:{server.server_port}/"], stdout=log, stderr=log)
wait(lambda: {"ready": True} in events and windows())
subprocess.Popen(["foot", "--app-id=user", "python3", "-c",
                  "import tty,os,sys; tty.setraw(0); f=open(sys.argv[1],'wb',0)\nwhile True: f.write(os.read(0,1024))",
                  str(record)], stdout=log, stderr=log)
wait(lambda: record.exists() and any(w["user"] and w["app"] == "user" for w in windows()))
time.sleep(.6)
chrome = next(w for w in windows() if w["app"] != "user")
foot = next(w for w in windows() if w["user"])
sock = socket.socket(socket.AF_UNIX)
sock.settimeout(2)
sock.connect(str(ipc / ".socket2.sock"))
stream = sock.makefile()
top = chrome["y"]
point(40, 100)
top += wait(lambda: next((e["offset"] for e in events if "offset" in e), None))
letters = b"abcdefghij" * 4
phrase = 'Привет, Саша! Їжак & GitHub: "да"'
user.write(letters)
wait(received)
point(40, 35)
click()
text(phrase)
wait(lambda: {"text": phrase} in events)
wait(lambda: received() == letters)
assert next(w for w in windows() if w["user"]) == foot
print("1 Chrome:", phrase, "| foot: 40/40, focus unchanged", flush=True)

point(9, 106)
send("button", 272, 1)
for x in range(20, 345, 20):
    point(x, 106)
    time.sleep(.015)
send("button", 272, 0)
wait(lambda: any(e.get("slider", 0) > 90 for e in events))
point(65, 169)
click()
click()
wait(lambda: {"selection": "ordinary"} in events)
before = picture()
click(273)
time.sleep(.2)
point(120, 203)
after = picture()
menu = changed(after)
send("key", 1, 1)
send("key", 1, 0)
closed = changed(picture())
assert menu > 5000 and closed < menu / 3, (menu, closed)
print(f"2 drag >90%, double click ordinary, grim menu {menu} pixels, Escape {closed}", flush=True)
assert not next(w for w in json.loads(subprocess.check_output(["hyprctl","-j","clients"])) if w["class"] == chrome["app"])["floating"]
print("8 tiled unfocused Chrome menu visible", flush=True)
point(50, 300)
send("button", 272, 1)
for x in range(55, 255, 5):
    point(x, 300)
    time.sleep(.02)
time.sleep(.12)
send("button", 272, 0)
wait(lambda: {"dropped":"drop"} in events)
print("9 HTML5 drop", flush=True)
send("chord", 64, 28)
term = wait(lambda: next((w for w in windows() if w["app"] == "term"), None))
assert term["mine"] and next(w for w in json.loads(subprocess.check_output(["hyprctl", "-j", "clients"])) if w["class"] == "term")["floating"]
user.write(b"abc")
wait(lambda: received() == letters + b"abc")
print("3 chord opened floating term, mine=true, foot: 43/43", flush=True)

point(45, 35)
time.sleep(.2)
ups = events.count({"up": True})
send("button", 272, 1)
press(1)
press(1)
expect("stop")
wait(lambda: events.count({"up": True}) > ups)
print("4 double Escape: stop, button up", flush=True)
send("talkkey", 97)
press(97, .25)
expect("talk,1")
expect("talk,0")
press(97)
press(97)
expect("talk,1")
press(97)
expect("talk,0")
print("5 talk hold 1,0 and double press lock 1,0", flush=True)
user.write(b"z")
wait(lambda: received().endswith(b"z"))
target = ("point", foot["id"], foot["x"] + 50, foot["y"] + 50)
assert request(*target) == "refused busy"
time.sleep(1)
send(*target)
click()
send("key", 30, 1)
send("key", 30, 0)
wait(lambda: received().endswith(b"za"))
print("6 foot: refused busy, after 1 s received a", flush=True)
send("release")
subprocess.check_output(["hyprctl","switchxkblayout","all","1"])
send("follow")
text("follow")
wait(lambda: received().endswith(b"zafollow"))
print("7 follow then text: foot received follow", flush=True)
send("release")
user.write(b"f")
wait(lambda: received().endswith("followа".encode()))
print("10 release: Russian а", flush=True)
subprocess.check_output(["hyprctl","switchxkblayout","all","0"])
time.sleep(1)
send("follow")
text("x")
send("release")
import shlex, shutil
xterm = shutil.which("xterm")
if xterm:
    launch = [xterm, "-e", "python3", "-c", "import tty,os,sys; tty.setraw(0); f=open(sys.argv[1],'wb',0)\nwhile True: f.write(os.read(0,1024))", str(box / "xinput")]
else:
    launch = ["google-chrome-stable", "--ozone-platform=x11", "--no-sandbox", "--no-first-run", "--disable-gpu",
              "--password-store=basic", "--disable-background-networking", "--proxy-server=http://127.0.0.1:9", "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
              "--user-data-dir=" + str(box / "xchrome"), "--class=xchrome", f"--app=http://127.0.0.1:{server.server_port}/"]
ids = {w["id"] for w in windows()}
subprocess.check_output(["hyprctl","dispatch","hl.dsp.exec_cmd([[" + shlex.join(launch) + "]])"])
xwin = wait(lambda: next((w for w in windows() if w["id"] not in ids), None))
time.sleep(.7)
assert next(w for w in json.loads(subprocess.check_output(["hyprctl","-j","clients"])) if w["xwayland"])
user.write(letters)
wait(lambda: b"xa" in received())
send("point", xwin["id"], xwin["x"]+55, xwin["y"]+85)
click()
text("Hello, Їжак! Привет")
text(" ok")
wait(lambda: (box / "xinput").read_bytes().decode() == "Hello, Їжак! Привет ok" if xterm else {"text":"Hello, Їжак! Привет ok"} in events)
send("release")
wait(lambda: received().endswith(b"x" + letters))
print("11 XWayland", xterm or "Chrome", "Hello, Їжак! Привет ok; foot 40/40", flush=True)
send("release")
subprocess.check_output(["hyprctl", "dispatch", f"hl.dsp.window.move({{workspace=2,follow=false,window='class:{chrome['app']}'}})"])
find = lambda: next(w for w in windows() if w["id"] == chrome["id"])
wait(lambda: not find()["visible"])
focused = next(w["id"] for w in windows() if w["user"])
assert request("bring", chrome["id"]) == "refused moved"
wait(lambda: find()["visible"])
assert next(w["id"] for w in windows() if w["user"]) == focused
assert request("bring", chrome["id"]) == "ok"
time.sleep(1)
send("point", chrome["id"], find()["x"] + 40, find()["y"] + 35)
click()
text(" shown")
wait(lambda: any(" shown" in e.get("text", "") for e in events))
print("12 a hidden window came to the user, their focus unchanged, typing arrives", flush=True)
