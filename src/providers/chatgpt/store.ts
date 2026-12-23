import { join } from "node:path";
import { z } from "zod";
import { ChatGptPrioritySchema } from "../../../shared/chatgpt";
import { loadSecrets, saveSecrets, withFileLock } from "../../config/secrets";
import { projectPaths } from "../../store/paths";

const SECRET = "chatgpt.accounts";

const StoredAccountSchema = z.object({
  id: z.string().min(1),
  accountId: z.string().min(1),
  email: z.string(),
  plan: z.string(),
  accessToken: z.string().min(1),
  refreshToken: z.string().min(1),
  expiresAt: z.number(),
  signedOut: z.boolean().optional(),
  priority: ChatGptPrioritySchema.optional(),
});
const StoredSchema = z.object({
  active: z.string().optional(),
  accounts: z.array(StoredAccountSchema),
});

export type StoredAccount = z.infer<typeof StoredAccountSchema>;
export type StoredAccounts = z.infer<typeof StoredSchema>;

export async function readAccounts(directory: string): Promise<StoredAccounts> {
  const text = (await loadSecrets(directory, [SECRET]))[SECRET];
  if (!text) return { accounts: [] };
  try {
    return StoredSchema.parse(JSON.parse(text));
  } catch {
    // A damaged record cannot be used; signing in again replaces it.
    return { accounts: [] };
  }
}

/** Every write reads first, under a lock shared by all processes of this directory. */
export function updateAccounts(
  directory: string,
  change: (stored: StoredAccounts) => void | Promise<void>,
): Promise<StoredAccounts> {
  const lock = join(projectPaths(directory).flecten, "chatgpt-accounts.lock");
  return withFileLock(lock, async () => {
    const stored = await readAccounts(directory);
    await change(stored);
    if (stored.accounts.length > 0) {
      await saveSecrets(directory, { [SECRET]: JSON.stringify(stored) });
    } else {
      await saveSecrets(directory, {}, { deletes: [SECRET] });
    }
    return stored;
  });
}
