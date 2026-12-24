export const MCP_APP_FRAME_DOCUMENT: string;
export function mcpAppCsp(csp: unknown, options?: { sameOrigin?: boolean }): string;
export function mcpAppPermissionsPolicy(permissions: Record<string, unknown> | undefined): string;
export function handleMcpAppProtocol(request: Request, options?: { sameOrigin?: boolean }): Response;
