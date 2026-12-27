// A scripted stand-in for the core, so the page can be developed and shown in a normal browser. Left out of the build.
// ?scene=talk|empty|evening|long|many|nokey|nomic|offline|loading|off|error|needs|fuse|line  &view=memory|settings|e2|e3|e4|e5  &fire=listening|thinking|working|waiting  &phone=1  &locale=en
import { dispatch, goto, patch, setHost, setTransport, startStudy, type Ask, type FireState, type Host, type Locale, type Settings, type Tell, type View } from "./core";

const q = new URLSearchParams(location.search);
const scene = q.get("scene") ?? import.meta.env.VITE_SCENE ?? "talk";
const view = (q.get("view") ?? import.meta.env.VITE_VIEW) as View | null;
if (view) patch({ view });
const host = (status: Host["status"]): Host => ({ status, error: status === "failed" ? "Flamewake не запустился: не нашёл программу рядом с Flecten." : "", phone: q.get("phone") === "1", locale: (q.get("locale") ?? "ru") as Locale, background: false });
setHost(host(scene === "offline" ? "failed" : scene === "loading" ? "starting" : scene === "off" ? "off" : "on"));
const tell = (t: Tell, ms = 0) => void setTimeout(() => dispatch(t), ms);

const settings: Settings = {
  key: scene !== "nokey" && scene !== "evening", model: null, lang: "ru", usd_per_hour: 3, private: ["bitwarden", "keepassxc"], terms: ["Anogram", "Fireworks", "Саша Коваленко"],
  talk_key: "ControlRight", mic: null, calm: scene === "calm", met: scene !== "evening",
};
const mics = scene === "nomic" ? [] : ["Встроенный микрофон", "USB-гарнитура Jabra", "Монитор HDMI"];
let notes = scene === "empty" ? [] : [
  "Саша это Саша Коваленко, коллега из бухгалтерии.",
  "Терминал на этом компьютере: kitty. Открывать его на втором мониторе.",
  "По пятницам до обеда нужно отвечать на письма клиентов, без смайликов.",
  "Отчёты для бухгалтерии отправлять до пятого числа каждого месяца.",
];
const models = [
  ...["Claude Opus 5", "Claude Sonnet 5", "Claude Haiku 5"].map((name) => ({ provider: "anthropic", providerName: "Anthropic", model: name.toLowerCase().replaceAll(" ", "-"), name, priced: true })),
  ...["Qwen", "Llama", "Mistral", "Gemini", "DeepSeek"].flatMap((maker) => [1, 2, 3, 4, 5, 6, 7, 8].map((n) => ({ provider: "openrouter", providerName: "OpenRouter", model: `${maker.toLowerCase()}/${maker.toLowerCase()}-${n}`, name: n === 8 ? `${maker} ${n} Vision Instruct with a very long name, extended context, preview of December` : `${maker} ${n} Vision`, priced: true }))),
  { provider: "codex", providerName: "Codex", model: "gpt-6-codex", name: "GPT-6 Codex", priced: false },
];
let nextId = 1;
const perms: Record<string, boolean> = { plugin: true, microphone: false, accessibility: false, screen: false };
let timers: number[] = [];
const later = (ms: number, f: () => void) => void timers.push(window.setTimeout(f, ms));
const hello = () => tell({ type: "hello", system: "linux", version: "0.1.0", settings, mics, needs: ["key", "ears", "plugin"] });
let booted = false;

function history(n: number, long = false) {
  const base = Date.now() - n * 60_000;
  const lines = [
    ["Открой терминал", "Терминал открыт на втором мониторе."],
    ["Напиши Саше, что я опоздаю на пять минут", "Готово. Написал Саше в мессенджере, что вы опоздаете на пять минут."],
    ["Найди в почте письмо от бухгалтерии за ноябрь", "Нашёл три письма за ноябрь. Самое свежее от четвёртого числа, с актом сверки во вложении."],
    ["Что сейчас на экране?", "Открыт редактор с файлом отчёта, рядом браузер с таблицей расходов за квартал."],
  ];
  for (let i = 0; i < n; i++) {
    const [a = "", b = ""] = lines[i % lines.length] ?? [];
    const id = nextId++;
    const said = long && i === n - 1
      ? "Открой терминал, потом найди в нём папку проекта, запусти там сборку, дождись, пока она закончится, и если будут ошибки, скопируй их текст в письмо Саше с темой «Сборка упала» и приложи последние пятьдесят строк журнала, а самому мне скажи только, что получилось в итоге, одним предложением, без подробностей и без извинений."
      : `${a}${n > 8 ? ` (${i + 1})` : ""}`;
    tell({ type: "said", id, text: said, kind: i % 3 === 0 ? "dictation" : "typed", at: base + i * 60_000 });
    if (scene === "line" && i === n - 1) tell({ type: "said", id: nextId++, text: "Посмотри, что сломало сборку, и скажи мне одним предложением.", kind: "line", at: base + i * 60_000 + 20_000, from: "Мира" });
    const steps = i % 4 === 2 ? 5 : i % 4 === 0 ? 2 : 3;
    if (i % 5 === 3) { tell({ type: "said", id: nextId++, text: "Не забыть позвонить в банк до обеда", kind: "dictation", at: base + i * 60_000 + 5000 }); }
    for (let k = 0; k < steps; k++) later(k * 700, () => tell({ type: "act", said: id, id: `a${k}`, text: ["Открываю окно терминала", "Нахожу поле ввода", "Печатаю текст", "Нажимаю Enter", "Проверяю результат"][k] ?? "", state: "done", why: "" }));
    if (i === n - 2 && scene === "error") tell({ type: "act", said: id, id: "f", text: "Нажимаю кнопку «Отправить»", state: "failed", why: "Кнопка не нашлась на экране, окно закрыто." });
    const ans = long && i === n - 1
      ? "Сборка закончилась с двумя ошибками. Я скопировал их текст и последние пятьдесят строк журнала в письмо Саше с темой «Сборка упала» и отправил его. Ошибки одинаковые: не найден файл манифеста в папке проекта, поэтому дальше сборка не пошла. Если нужно, я могу создать пустой манифест и запустить сборку ещё раз, но сначала скажите, правда ли он должен лежать именно там."
      : b;
    tell({ type: "answer", said: id, text: ans });
  }
}

function listen(fire: FireState = "listening") {
  tell({ type: "state", state: fire });
}

function voice(words: string[], done: () => void) {
  let t = 0;
  const lvl = window.setInterval(() => {
    t += 1;
    tell({ type: "level", value: Math.min(1, Math.max(0, 0.35 + Math.sin(t / 3) * 0.28 + Math.sin(t * 1.7) * 0.18 + Math.random() * 0.2)) });
  }, 33);
  words.forEach((_, i) => {
    later(300 + i * 280, () => tell({ type: "heard", firm: words.slice(0, i).join(" "), loose: words[i]!, done: false }));
  });
  stopVoice = () => {
    clearInterval(lvl);
    tell({ type: "level", value: 0 });
    tell({ type: "heard", firm: words.join(" "), loose: "", done: true });
    later(350, done);
  };
}
let stopVoice = () => {};

function work(id: number, text: string) {
  tell({ type: "state", state: "thinking" });
  later(900, () => {
    tell({ type: "state", state: "working" });
    tell({ type: "act", said: id, id: "1", text: "Открываю окно терминала", state: "now", why: "" });
  });
  later(2000, () => {
    tell({ type: "act", said: id, id: "1", text: "Открываю окно терминала", state: "done", why: "" });
    tell({ type: "act", said: id, id: "2", text: "Печатаю команду", state: "now", why: "" });
  });
  later(3000, () => {
    tell({ type: "act", said: id, id: "2", text: "Печатаю команду", state: "done", why: "" });
    tell({ type: "state", state: "waiting" });
    tell({ type: "answer", said: id, text: `Сделал: ${text.toLowerCase().replace(/[.!]$/, "")}.` });
  });
  later(4200, () => tell({ type: "state", state: "off" }));
}

function ask(m: Ask) {
  switch (m.type) {
    case "ready":
      tell({ type: "models", items: models });
      if (scene === "offline" || scene === "off") return;
      later(scene === "loading" ? 60_000 : 250, () => { hello(); if (!booted) { booted = true; boot(); } });
      break;
    case "enable":
      if (!m.on) setHost(host("off"));
      else {
        later(300, () => setHost(host("starting")));
        later(1500, () => { setHost(host("on")); hello(); if (!booted) { booted = true; boot(); } });
      }
      break;
    case "say": {
      const id = nextId++;
      tell({ type: "said", id, text: m.text, kind: "typed", at: Date.now() });
      work(id, m.text);
      break;
    }
    case "talk":
      if (m.on) {
        listen();
        voice(["Открой", "терминал", "и", "напиши", "Саше"], () => {
          const id = nextId++;
          tell({ type: "said", id, text: "Открой терминал и напиши Саше", kind: "dictation", at: Date.now() });
          work(id, "Открой терминал и напиши Саше");
        });
      } else stopVoice();
      break;
    case "stop":
      timers.forEach(clearTimeout);
      timers = [];
      tell({ type: "state", state: "off" });
      break;
    case "clear":
      nextId = 1;
      break;
    case "note":
      notes = m.old ? (m.new ? notes.map((n) => (n === m.old ? m.new : n)) : notes.filter((n) => n !== m.old)) : [...notes, m.new];
      tell({ type: "notes", items: notes }, 60);
      break;
    case "set":
      if (m.name === "key") {
        const v = String(m.value);
        const ok = v.length >= 12 && !v.startsWith("bad");
        tell({ type: "check", what: "key", ok: false, text: "", progress: 0.2 });
        later(900, () => {
          tell({ type: "check", what: "key", ok, progress: 1, text: ok ? "" : "Fireworks не принял этот ключ. Проверьте, что он скопирован целиком, без пробелов." });
          if (ok) { settings.key = true; hello(); }
        });
      } else {
        (settings as unknown as Record<string, unknown>)[m.name] = m.value;
        later(60, hello);
        if (m.name === "model") later(700, () => tell({ type: "check", what: "key", ok: true, progress: 1, text: "" }));
      }
      break;
    case "check":
      if (m.what === "ears") tell({ type: "check", what: "ears", ok: ears >= 1, progress: ears || 1, text: "" });
      else for (const [id, ok] of Object.entries(perms)) tell({ type: "check", what: id, ok, progress: 1, text: ok ? "" : "" });
      break;
    case "study": {
      const lines = ["Смотрю, какими браузерами вы пользуетесь", "Читаю журнал запусков программ", "Считаю, какие сайты открываются чаще всего", "Проверяю, чем вы читаете почту и документы", "Смотрю, какие мессенджеры и плееры у вас запущены", "Записываю то, что понял"];
      const learned = ["Почту открывает в Gmail, в Firefox.", "Основной браузер Firefox, Chrome почти не открывает.", "Документы пишет в LibreOffice Writer, таблицы в Calc.", "Музыку слушает в Spotify, обычно по вечерам.", "Мессенджеры: Telegram каждый день, Slack только по будням.", "Видео смотрит на YouTube, не в отдельном плеере.", "Код пишет в VS Code, терминал держит рядом.", "Картинки открывает в Gwenview.", "Рабочие дни с 9 до 18, чаще всего с понедельника по пятницу."];
      lines.forEach((text, i) => later(400 + i * 1300, () => tell({ type: "study", text })));
      learned.forEach((n, i) => later(1500 + i * 700, () => { notes = [...notes, n]; tell({ type: "notes", items: notes }); }));
      later(8300, () => tell({ type: "check", what: "study", ok: !q.get("fail"), progress: 1, text: q.get("fail") ? "Fireworks не ответил. Заметки, которые уже записаны, остались." : "" }));
      break;
    }
    case "fix":
      if (m.what === "ears") {
        for (let i = 1; i <= 10; i++) later(i * 300, () => { ears = i / 10; tell({ type: "check", what: "ears", ok: i === 10, progress: ears, text: "" }); });
      } else {
        later(800, () => { perms[m.what] = true; tell({ type: "check", what: m.what, ok: true, progress: 1, text: "" }); });
      }
      break;
    default:
  }
}
let ears = scene === "evening" ? 0 : 1;

function boot() {
  const spent = { hour: 0.64, limit: 3 };
  tell({ type: "spent", hour: spent.hour, limit: spent.limit });
  tell({ type: "notes", items: notes });
  if (scene !== "evening" && scene !== "empty") history(scene === "many" ? 300 : scene === "long" ? 4 : 5, scene === "long");
  if (scene === "evening") tell({ type: "check", what: "ears", ok: false, progress: 1, text: "" });
  if (scene === "error") tell({ type: "check", what: "key", ok: false, progress: 1, text: "Fireworks не отвечает. Проверьте интернет и нажмите «Проверить ключ»." });
  if (scene === "ears") tell({ type: "check", what: "ears", ok: false, progress: 1, text: "" });
  const fire = q.get("fire") ?? import.meta.env.VITE_FIRE;
  if (fire) tell({ type: "state", state: fire as FireState });
  if (scene === "needs") tell({ type: "state", state: "needs", text: "Нужен ваш выбор: в окне почты два одинаковых профиля. Какой открыть?" });
  if (scene === "fuse" || scene === "tour") {
    tell({ type: "state", state: "working" });
    let left = 5;
    const id = window.setInterval(() => {
      tell({ type: "fuse", text: "Отправляю Саше", left: Math.max(0, left), total: 5 });
      left -= 1;
      if (left < 0) clearInterval(id);
    }, 1000);
    tell({ type: "fuse", text: "Отправляю Саше", left: 5, total: 5 });
  }
  if (q.get("study") ?? import.meta.env.VITE_STUDY) later(700, startStudy);
  if (import.meta.env.VITE_TOUR) { later(9000, () => goto("memory")); later(13000, () => goto("settings")); later(17000, () => goto("talk")); }
  if (scene === "talk" && q.get("heard")) {
    tell({ type: "state", state: "listening" });
    tell({ type: "heard", firm: "Открой терминал и", loose: "напиши Саше", done: false });
  }
}

setTransport(ask);
