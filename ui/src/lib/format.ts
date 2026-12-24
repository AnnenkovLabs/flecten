import type { Locale } from "./i18n/locales";
import { i18n } from "./i18n.svelte";

export function plural(count: number, one: string, few: string, many: string): string {
  const form = new Intl.PluralRules("ru").select(count);
  return form === "one" ? one : form === "few" ? few : many;
}

export function formatNumber(value: number): string {
  return new Intl.NumberFormat(i18n.locale).format(value);
}

type CountKind =
  | "file"
  | "model"
  | "action"
  | "request"
  | "message"
  | "tool"
  | "server"
  | "value"
  | "language"
  | "site";
type Forms = readonly [string, string, string];
const WORDS: Record<Locale, Record<CountKind, Forms>> = {
  en: {
    file: ["file", "files", "files"],
    model: ["model", "models", "models"],
    action: ["action", "actions", "actions"],
    request: ["request", "requests", "requests"],
    message: ["message", "messages", "messages"],
    tool: ["tool", "tools", "tools"],
    server: ["server", "servers", "servers"],
    value: ["value", "values", "values"],
    language: ["language", "languages", "languages"],
    site: ["site", "sites", "sites"],
  },
  "zh-Hans": {
    file: ["个文件", "个文件", "个文件"],
    model: ["个模型", "个模型", "个模型"],
    action: ["次操作", "次操作", "次操作"],
    request: ["个请求", "个请求", "个请求"],
    message: ["条消息", "条消息", "条消息"],
    tool: ["个工具", "个工具", "个工具"],
    server: ["个服务器", "个服务器", "个服务器"],
    value: ["个值", "个值", "个值"],
    language: ["种语言", "种语言", "种语言"],
    site: ["个网站", "个网站", "个网站"],
  },
  "pt-BR": {
    file: ["arquivo", "arquivos", "arquivos"],
    model: ["modelo", "modelos", "modelos"],
    action: ["ação", "ações", "ações"],
    request: ["solicitação", "solicitações", "solicitações"],
    message: ["mensagem", "mensagens", "mensagens"],
    tool: ["ferramenta", "ferramentas", "ferramentas"],
    server: ["servidor", "servidores", "servidores"],
    value: ["valor", "valores", "valores"],
    language: ["idioma", "idiomas", "idiomas"],
    site: ["site", "sites", "sites"],
  },
  es: {
    file: ["archivo", "archivos", "archivos"],
    model: ["modelo", "modelos", "modelos"],
    action: ["acción", "acciones", "acciones"],
    request: ["solicitud", "solicitudes", "solicitudes"],
    message: ["mensaje", "mensajes", "mensajes"],
    tool: ["herramienta", "herramientas", "herramientas"],
    server: ["servidor", "servidores", "servidores"],
    value: ["valor", "valores", "valores"],
    language: ["idioma", "idiomas", "idiomas"],
    site: ["sitio", "sitios", "sitios"],
  },
  ja: {
    file: ["ファイル", "ファイル", "ファイル"],
    model: ["モデル", "モデル", "モデル"],
    action: ["操作", "操作", "操作"],
    request: ["リクエスト", "リクエスト", "リクエスト"],
    message: ["メッセージ", "メッセージ", "メッセージ"],
    tool: ["ツール", "ツール", "ツール"],
    server: ["サーバー", "サーバー", "サーバー"],
    value: ["値", "値", "値"],
    language: ["言語", "言語", "言語"],
    site: ["サイト", "サイト", "サイト"],
  },
  uk: {
    file: ["файл", "файли", "файлів"],
    model: ["модель", "моделі", "моделей"],
    action: ["дія", "дії", "дій"],
    request: ["запит", "запити", "запитів"],
    message: ["повідомлення", "повідомлення", "повідомлень"],
    tool: ["інструмент", "інструменти", "інструментів"],
    server: ["сервер", "сервери", "серверів"],
    value: ["значення", "значення", "значень"],
    language: ["мова", "мови", "мов"],
    site: ["сайт", "сайти", "сайтів"],
  },
  ru: {
    file: ["файл", "файла", "файлов"],
    model: ["модель", "модели", "моделей"],
    action: ["действие", "действия", "действий"],
    request: ["запрос", "запроса", "запросов"],
    message: ["сообщение", "сообщения", "сообщений"],
    tool: ["инструмент", "инструмента", "инструментов"],
    server: ["сервер", "сервера", "серверов"],
    value: ["значение", "значения", "значений"],
    language: ["язык", "языка", "языков"],
    site: ["сайт", "сайта", "сайтов"],
  },
};

export function countLabel(count: number, kind: CountKind): string {
  const locale = i18n.locale;
  const forms = WORDS[locale][kind];
  const form = new Intl.PluralRules(locale).select(count);
  const word =
    locale === "ru" || locale === "uk"
      ? plural(count, ...forms)
      : form === "one" && (locale !== "pt-BR" || count === 1)
        ? forms[0]
        : forms[2];
  const number = formatNumber(count);
  return locale === "ja" ? `${word} ${number} 件` : `${number} ${word}`;
}

export const modelsCount = (count: number): string => countLabel(count, "model");

export function formatTokens(value: number): string {
  if (value >= 1_000_000) {
    const millions = value / 1_000_000;
    return `${Number.isInteger(millions) ? millions : millions.toFixed(1)}M`;
  }
  if (value >= 1000) return `${Math.round(value / 1000)}K`;
  return String(value);
}

/** OS window title (taskbar, window switcher): the open task first, then the app. */
export function windowTitle(task: string): string {
  const name = task.trim();
  return name.length > 0 ? `${name} · Flecten` : "Flecten";
}
