import { z } from "zod";
import {
  BrowserPrivacySchema,
  ContactSchema,
  LoginUseSchema,
} from "../../../shared/browser-library";

/** What the vault file holds once it is decrypted. */

export const CookiesSchema = z.array(
  z.object({
    name: z.string(),
    value: z.string(),
    domain: z.string(),
    path: z.string(),
    expires: z.number(),
    httpOnly: z.boolean(),
    secure: z.boolean(),
    sameSite: z.enum(["Strict", "Lax", "None"]),
  }),
);

const StorageSchema = z.array(
  z.object({ origin: z.string(), name: z.string(), value: z.string() }),
);
export type StorageItem = z.infer<typeof StorageSchema>[number];

export const TotpSchema = z.object({
  secret: z.string(),
  algorithm: z.enum(["SHA1", "SHA256", "SHA512"]),
  digits: z.number().int().min(6).max(8),
  period: z.number().int().positive(),
});
export type Totp = z.infer<typeof TotpSchema>;

const PasskeySchema = z.object({
  credentialId: z.string(),
  rpId: z.string(),
  userHandle: z.string(),
  userName: z.string(),
  /** PKCS#8 of an ES256 key, base64. */
  privateKey: z.string(),
  createdAt: z.number(),
});

const ItemSchema = z.object({
  id: z.string(),
  title: z.string(),
  sites: z.array(z.string()),
  username: z.string(),
  password: z.string().optional(),
  notes: z.string(),
  use: LoginUseSchema,
  totp: TotpSchema.optional(),
  /** The only profile it is used in. */
  profile: z.string().optional(),
  /** Earlier passwords, newest first. */
  previous: z.array(z.string()),
  passkeys: z.array(PasskeySchema),
  createdAt: z.number(),
  changedAt: z.number(),
  usedAt: z.number().optional(),
});
export type Item = z.infer<typeof ItemSchema>;

export const DataSchema = z.object({
  cookies: CookiesSchema,
  storage: StorageSchema,
  offered: z.boolean(),
  items: z.array(ItemSchema),
  contacts: z.array(ContactSchema),
  privacy: BrowserPrivacySchema,
  /** Profiles besides the main one, whose sign-ins are `cookies` and `storage` above. */
  profiles: z
    .array(
      z.object({
        id: z.string(),
        name: z.string(),
        cookies: CookiesSchema,
        storage: StorageSchema,
      }),
    )
    .default([]),
  /** The profile each project used last; absent is the main one. */
  projects: z.record(z.string(), z.string()).default({}),
});
export type VaultData = z.infer<typeof DataSchema>;

/** The unencrypted file of the first version. */
export const PlainFileSchema = z.object({
  cookies: CookiesSchema,
  passwords: z.array(z.object({ site: z.string(), username: z.string(), password: z.string() })),
  storage: StorageSchema,
  offered: z.boolean(),
});

export const emptyData = (): VaultData => ({
  cookies: [],
  storage: [],
  offered: false,
  items: [],
  contacts: [],
  privacy: BrowserPrivacySchema.parse({}),
  profiles: [],
  projects: {},
});
