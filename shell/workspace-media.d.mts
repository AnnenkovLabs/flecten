export function handleWorkspaceMedia(
  request: Request,
  getWorkspaceRoot: string | (() => string | undefined),
  personalRoot?: string,
): Promise<Response>;
