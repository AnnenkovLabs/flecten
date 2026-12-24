import type { Row } from "./desk";

/** The hall, the library and the doors between them. */
export const PLACES_MESSAGES = {
  Library: ["Библиотека", "Бібліотека", "Biblioteca", "Biblioteca", "書庫", "书房"],
  Projects: ["Проекты", "Проєкти", "Proyectos", "Projetos", "プロジェクト", "项目"],
  "More projects": [
    "Ещё проекты",
    "Ще проєкти",
    "Más proyectos",
    "Mais projetos",
    "ほかのプロジェクト",
    "更多项目",
  ],
  Today: ["Сегодня", "Сьогодні", "Hoy", "Hoje", "今日", "今天"],
  "Past week": [
    "За неделю",
    "За тиждень",
    "Últimos 7 días",
    "Últimos 7 dias",
    "過去7日間",
    "过去7天",
  ],
  Earlier: ["Раньше", "Раніше", "Antes", "Antes", "それ以前", "更早"],
  Older: ["Старые", "Давніші", "Anteriores", "Mais antigas", "古いもの", "更早的"],
  Newer: ["Новые", "Новіші", "Más nuevos", "Mais novas", "新しいもの", "更新的"],
  "That project did not open.": [
    "Проект не открылся.",
    "Проєкт не відкрився.",
    "El proyecto no se abrió.",
    "O projeto não abriu.",
    "プロジェクトを開けませんでした。",
    "这个项目没有打开。",
  ],
  "That chat did not open.": [
    "Чат не открылся.",
    "Чат не відкрився.",
    "El chat no se abrió.",
    "A conversa não abriu.",
    "チャットを開けませんでした。",
    "这个聊天没有打开。",
  ],
} as const satisfies Record<string, Row>;
