import json, os, pathlib, subprocess, sys, time

box, args, plugin = os.environ["SANDBOX"], sys.argv[1:], None
if args[:1] == ["--plugin"]:
    plugin, args = os.path.abspath(args[1]), args[2:]
open(f"{box}/hypr.lua", "w").write("""hl.config({input={kb_layout="us,ru,ua"},animations={enabled=false},misc={focus_on_activate=false},ecosystem={no_update_news=true,no_donation_nag=true}})
hl.monitor({output="",mode="1280x720@60",position="0x0",scale=1})
hl.bind("SUPER + Return", hl.dsp.exec_cmd("foot --app-id=term"))
""")

os.symlink(f"{box}/hypr.lua", f"{box}/home/.config/hypr/hyprland.lua")


def wait(check, what):
    for _ in range(60):
        try:
            if result := check():
                return result
        except Exception:
            pass
        time.sleep(0.25)
    sys.exit(f"sandbox: {what} did not start")


env = dict(os.environ)
log = lambda name: open(f"{box}/{name}.log", "w")
subprocess.Popen(["kwin_wayland", "--virtual", "--width", "1400", "--height", "900", "--no-lockscreen", "--no-global-shortcuts", "--socket", "outer-0"],
                 env=env | {"QT_QPA_PLATFORM": "offscreen"}, stdout=log("kwin"), stderr=subprocess.STDOUT)
wait(lambda: os.path.exists(env["XDG_RUNTIME_DIR"] + "/outer-0"), "outer compositor")
ctl = lambda *a: subprocess.run(["hyprctl", *a], env=env, capture_output=True, text=True, timeout=5).stdout.strip()


def ready():
    screen = json.loads(ctl("-j", "monitors"))[0]
    return screen["width"] and screen["currentFormat"]


for attempt in range(4):  # nested Hyprland sometimes aborts before its first frame
    env = dict(os.environ)
    hyprland = subprocess.Popen(["Hyprland", "--config", f"{box}/hypr.lua"], env=env | {"WAYLAND_DISPLAY": "outer-0"}, stdout=log("hyprland"), stderr=subprocess.STDOUT)
    for _ in range(40):
        time.sleep(0.25)
        try:
            it = next(i for i in json.loads(ctl("-j", "instances")) if i["pid"] == hyprland.pid)
            env |= {"WAYLAND_DISPLAY": it["wl_socket"], "HYPRLAND_INSTANCE_SIGNATURE": it["instance"]}
            if ready():
                break
        except Exception:
            if hyprland.poll() is not None:
                break
    time.sleep(1.5)
    if hyprland.poll() is None:
        break
else:
    sys.exit("sandbox: Hyprland did not start\n" + open(f"{box}/hyprland.log").read()[-1500:])
for report in pathlib.Path(box, "home/.cache/hyprland").glob("*Crash*"):
    report.unlink()
if plugin:
    print("plugin:", ctl("plugin", "load", plugin), flush=True)
code = subprocess.run(args, env=env).returncode
for report in pathlib.Path(box, "home/.cache/hyprland").glob("*Crash*"):
    lines = report.read_text(errors="replace").splitlines()
    print("HYPRLAND CRASHED", *[l[:200] for l in lines if l.startswith(("Hyprland received", "\t#", "#", " #"))][:18], sep="\n")
sys.exit(code)
