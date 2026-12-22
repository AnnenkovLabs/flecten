"""Asks the real model the situations of cases.json and prints what it did wrong. Costs about two cents.
   python3 tests/head/run.py [-v]      needs FIREWORKS_API_KEY in ~/.config/flamewake.env"""
import base64, http.client, json, os, pathlib, sys, time
from concurrent.futures import ThreadPoolExecutor

here = pathlib.Path(__file__).parent
prompts = here.parent.parent / "prompts"
key = next(l.split("=", 1)[1].strip() for l in open(os.path.expanduser("~/.config/flamewake.env")) if l.startswith("FIREWORKS_API_KEY="))
tools = json.load(open(prompts / "tools.json"))
system = (prompts / "head.md").read_text() + "\n\n## Your notes\n\n- Саша is Саша Коваленко in Telegram.\n\n## Desktop shortcuts\n\nMeta+Return: terminal\nMeta+B: browser\n"
places = {"page": "The keyboard of the user is in the Flamewake page in Flecten, where they talk to you.", "home": "The keyboard of the user is in your own window, where they talk to you.", "terminal": "The keyboard of the user is in window 3, a terminal.", "chat": "The keyboard of the user is in window 7, in a chat message field."}

usual = '3 foot "~/project", 7 Telegram "Саша Коваленко"'


def ask(case):
    words = case.get("partial") or case.get("final")
    first = (f'The user is still speaking. The last words may change: "{words}"\n' if "partial" in case else f'The user {"typed to you" if case.get("typed") else "said"}: "{words}"\n' if words else "")
    before = "".join(l + "\n" for l in case.get("before", []))
    now = first + "The picture shows the whole screen.\n" + f'Windows: {case.get("windows", usual)}.\n' + places[case.get("at", "terminal")] + "\n" + case.get("own", "Your keyboard is nowhere yet.") + "\nTime: 14:03."
    picture = base64.b64encode((here / case.get("screen", "screen.jpg")).read_bytes()).decode()
    say, screen = (lambda t: {"type": "text", "text": t}), {"type": "image_url", "image_url": {"url": "data:image/jpeg;base64," + picture}}
    content = [say(before + "The screen right now, after everything above:"), screen, say(now)] if words else [say(before + now + "\nThe screen right now, after everything above. Do the next step of the task:"), screen]
    messages = [{"role": "system", "content": system}, {"role": "user", "content": content}]
    body = {"model": "accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast", "messages": messages, "tools": tools, "reasoning_effort": "none", "temperature": 0, "max_tokens": 1500}
    link = http.client.HTTPSConnection("api.fireworks.ai", timeout=40)
    start = time.time()
    link.request("POST", "/inference/v1/chat/completions", json.dumps(body), {"Authorization": "Bearer " + key, "Content-Type": "application/json"})
    answer = json.loads(link.getresponse().read())
    if "choices" not in answer:
        return case, str(answer)[:200], [], 0
    message = answer["choices"][0]["message"]
    calls = [(c["function"]["name"], json.loads(c["function"]["arguments"])) for c in message.get("tool_calls") or []]
    return case, (message.get("content") or "").strip(), calls, time.time() - start


def sort(text, calls):
    text = text.strip("` ")
    if text.startswith("answer") and all(n == "wait" for n, a in calls):
        return "answer" if len(text) > 9 else "empty answer"
    if text.startswith("aside") or (not calls and not text.startswith(("task", "dictation"))):
        return "aside"
    return "dictation" if text.startswith("dictation") or any(n == "dictate" for n, a in calls) else "task"


cases = json.load(open(here / "cases.json"))
right, times = 0, []
with ThreadPoolExecutor(6) as pool:
    for case, text, calls, took in pool.map(ask, cases):
        times.append(took)
        flat = json.dumps(calls, ensure_ascii=False)
        wrong = []
        if "is" in case and sort(text, calls) != case["is"]:
            wrong.append(f"sorted as {sort(text, calls)}, should be {case['is']}")
        wrong += [f"missing {x}" for x in case.get("has", []) if x.lower() not in flat.lower()]
        wrong += [f"must not have {x}" for x in case.get("no", []) if x.lower() in flat.lower()]
        if case.get("guard") and ('"Enter"' in flat or "\\n" in flat) and '"commit"' not in flat:
            wrong.append("does it without a countdown")
        right += not wrong
        if wrong or "-v" in sys.argv:
            print("WRONG" if wrong else "ok", "|", case.get("partial") or case.get("final") or case.get("name"), "|", "; ".join(wrong), "|", text[:90], "|", flat[:420])
print(f"{right} of {len(cases)} right, median answer {sorted(times)[len(times) // 2]:.2f} s")
