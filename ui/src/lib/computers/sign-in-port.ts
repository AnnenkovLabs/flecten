import { call } from "./api";

/** The loopback port that a sign-in page returns to. */
export function callbackPort(page: string): number | undefined {
  const redirect = new URL(page).searchParams.get("redirect_uri");
  return (redirect && Number(new URL(redirect).port)) || undefined;
}

/**
 * A sign-in of a project on another computer waits there for the browser that is here, so its port
 * is opened here. Gives the way to close it, or nothing when this computer has the number taken.
 */
export async function openSignInPort(id: string, port: number) {
  const { local } = await call("computers.ports.open", { id, port });
  const close = () => call("computers.ports.close", { id, port });
  if (local === port) return close;
  await close();
  return undefined;
}
