import { toast } from "../toast.svelte";

/** Runs a change the person asked for; a refusal is shown and reported as false. */
export async function attempt(change: () => Promise<unknown>): Promise<boolean> {
  try {
    await change();
    return true;
  } catch (error) {
    toast.error(error instanceof Error ? error.message : String(error));
    return false;
  }
}
