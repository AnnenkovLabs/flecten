import { homedir } from "node:os";
import { join } from "node:path";
import { z } from "zod";

/** Language of each keyboard layout code, written as "layouts:language". */
const LAYOUTS = new Map(
  (
    "us gb au nz za ng gh cm ie:en,ru:ru,ua:uk,by:be,kz:kk,de at ch:de,fr ca be:fr,es latam:es," +
    "pt br:pt,it:it,nl:nl,pl:pl,cz:cs,sk:sk,si:sl,hr:hr,rs me:sr,ba:bs,mk:mk,bg:bg,ro md:ro," +
    "hu:hu,gr:el,tr:tr,se:sv,no:no,dk:da,fi:fi,is:is,ee:et,lv:lv,lt:lt,mt:mt,al:sq,am:hy,ge:ka," +
    "az:az,uz:uz,kg:ky,tj:tg,tm:tk,mn:mn,il:he,ara eg iq ma sy:ar,ir:fa,pk:ur,in:hi,bd:bn," +
    "np:ne,lk:si,th:th,la:lo,kh:km,mm:my,vn:vi,id:id,my:ms,ph:en,cn tw:zh,jp:ja,kr:ko,et:am," +
    "ke tz:sw"
  )
    .split(",")
    .flatMap((group) => {
      const [layouts = "", language = ""] = group.split(":");
      return layouts.split(" ").map((layout) => [layout, language] as const);
    }),
);

const WINDOWS_SCRIPT = "(Get-WinUserLanguageList).LanguageTag -join ','";
const MAC_SCRIPT =
  "ObjC.import('Foundation');ObjC.import('Carbon');const out=ObjC.deepUnwrap($.NSLocale.preferredLanguages);try{ObjC.bindFunction('TISCreateInputSourceList',['id',['id','bool']]);ObjC.bindFunction('TISGetInputSourceProperty',['id',['id','id']]);for(const s of $.TISCreateInputSourceList($(),false).js){const l=ObjC.deepUnwrap($.TISGetInputSourceProperty(s,$('TISPropertyInputSourceLanguages')));if(l&&l[0])out.push(l[0])}}catch(e){}out.join(',')";

/** Standard output of a system command; empty when it is missing, fails or takes over 5 s. */
async function output(cmd: string[], signal: AbortSignal): Promise<string> {
  try {
    const child = Bun.spawn(cmd, {
      stdin: "ignore",
      stdout: "pipe",
      stderr: "ignore",
      signal: AbortSignal.any([signal, AbortSignal.timeout(5_000)]),
      killSignal: "SIGKILL",
      windowsHide: true,
    });
    const [text, code] = await Promise.all([new Response(child.stdout).text(), child.exited]);
    return code === 0 ? text : "";
  } catch {
    return "";
  }
}

function languageOf(tag: string): string | undefined {
  const base = tag.trim().replace("_", "-").split(".")[0]?.split("@")[0] ?? "";
  if (!base || base === "C" || base === "POSIX") return undefined;
  try {
    const code = new Intl.Locale(base).language;
    return code !== "und" && code.length <= 3 ? code : undefined;
  } catch {
    return undefined;
  }
}

/** The layouts after `label` on its line, as `setxkbmap` and `localectl` print them. */
function listed(text: string, label: string): string[] {
  const line = text
    .split("\n")
    .map((entry) => entry.trim())
    .find((entry) => entry.startsWith(label));
  return line ? line.slice(label.length).trim().split(",") : [];
}

async function desktopLayouts(signal: AbortSignal): Promise<string[]> {
  const desktops = (process.env.XDG_CURRENT_DESKTOP ?? "").toLowerCase().split(":");
  const any = (...names: string[]) => names.some((name) => desktops.includes(name));
  try {
    if (any("hyprland")) {
      const text = await output(["hyprctl", "-j", "getoption", "input:kb_layout"], signal);
      return z.object({ str: z.string() }).parse(JSON.parse(text)).str.split(",");
    }
    if (any("gnome", "unity", "cinnamon", "budgie", "pantheon")) {
      const text = await output(
        ["gsettings", "get", "org.gnome.desktop.input-sources", "sources"],
        signal,
      );
      // GVariant tuples read as JSON arrays once the brackets and quotes match.
      const json = text.replaceAll("(", "[").replaceAll(")", "]").replaceAll("'", '"');
      return z
        .array(z.tuple([z.string(), z.string()]))
        .parse(JSON.parse(json))
        .filter(([kind]) => kind === "xkb")
        .map(([, layout]) => layout.split("+")[0] ?? "");
    }
    if (any("kde")) {
      const config = process.env.XDG_CONFIG_HOME?.trim() || join(homedir(), ".config");
      return listed(await Bun.file(join(config, "kxkbrc")).text(), "LayoutList=");
    }
  } catch {
    // The desktop keeps no layouts here: ask X11 and systemd below.
  }
  return [];
}

async function linuxLayouts(signal: AbortSignal): Promise<string[]> {
  let layouts = await desktopLayouts(signal);
  if (layouts.length === 0)
    layouts = listed(await output(["setxkbmap", "-query"], signal), "layout:");
  if (layouts.length === 0)
    layouts = listed(await output(["localectl", "status"], signal), "X11 Layout:");
  return layouts.map((layout) => LAYOUTS.get(layout.trim()) ?? "");
}

async function languageTags(signal: AbortSignal): Promise<string[]> {
  if (process.platform === "win32") {
    const command = ["powershell", "-NoProfile", "-NonInteractive", "-Command", WINDOWS_SCRIPT];
    return (await output(command, signal)).split(",");
  }
  if (process.platform === "darwin") {
    return (await output(["osascript", "-l", "JavaScript", "-e", MAC_SCRIPT], signal)).split(",");
  }
  const system = [
    ...(process.env.LANGUAGE ?? "").split(":"),
    process.env.LC_ALL ?? "",
    process.env.LC_MESSAGES ?? "",
    process.env.LANG ?? "",
  ];
  return [...system, ...(await linuxLayouts(signal))];
}

/** The languages of this computer: system languages first, then keyboard layouts; English when none is set. Never throws. */
export async function computerLanguages(signal: AbortSignal): Promise<string[]> {
  const codes = (await languageTags(signal)).map(languageOf).filter((code) => code !== undefined);
  return codes.length > 0 ? [...new Set(codes)] : ["en"];
}
