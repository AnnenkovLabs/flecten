import { DESK_MESSAGES } from "./messages/desk";
import { GAME_MESSAGES } from "./messages/games";
import { MENU_MESSAGES } from "./messages/menu";
import { SESSION_MESSAGES } from "./messages/session";
import { SHARE_MESSAGES } from "./messages/share";

export const MESSAGES = {
  ...DESK_MESSAGES,
  ...GAME_MESSAGES,
  ...MENU_MESSAGES,
  ...SESSION_MESSAGES,
  ...SHARE_MESSAGES,
} as const;
