export function handleWorkspaceMedia(
  request: Request,
  getWorkspaceRoot: string | (() => string | undefined),
): Promise<Response>;
