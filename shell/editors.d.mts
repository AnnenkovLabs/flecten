export interface Editor {
  name: string;
  command: string;
  zed?: boolean;
}

export function findEditor(input?: {
  platform?: NodeJS.Platform;
  env?: Record<string, string | undefined>;
  home?: string;
  exists?: (file: string) => boolean;
}): Editor | null;

export function editorArguments(editor: Editor, path: string, line?: number): string[];

export function openInEditor(path: string, line?: number): Promise<{ editor: string }>;
