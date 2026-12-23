export function workspaceWaits(cwd: string, location?: string): {
  apply(event: Record<string, unknown>): boolean;
  snapshot(): { cwd: string; sessionId: string; approvals: number; questions: number; location?: string }[];
};
