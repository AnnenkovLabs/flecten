import { z } from "zod";

// What the agent's browser keeps for the person: logins, contacts, extensions, history and privacy.
// Only the person's window sends `browser.library`; no agent tool reaches it.

const Id = z.string().min(1).max(200);
const Site = z.string().min(1).max(253);

/** Whether the agent may use a login: ask in every chat, always on this site, or never. */
export const LoginUseSchema = z.enum(["ask", "always", "never"]);
export type LoginUse = z.infer<typeof LoginUseSchema>;

/** A login as lists show it. Secrets are fetched one by one with `logins.reveal`. */
export const LoginItemSchema = z.object({
  id: Id,
  title: z.string().max(200),
  sites: z.array(Site).max(50),
  username: z.string().max(500),
  hasPassword: z.boolean(),
  hasCode: z.boolean(),
  hasNotes: z.boolean(),
  hasPrevious: z.boolean(),
  passkeys: z.number().int().nonnegative(),
  /** Id of the only profile it is used in; absent for every profile. */
  profile: Id.optional(),
  use: LoginUseSchema,
  /** The same password is used elsewhere here, or it is easy to guess. */
  weak: z.boolean(),
  reused: z.boolean(),
  createdAt: z.number(),
  changedAt: z.number(),
  usedAt: z.number().optional(),
});
export type LoginItem = z.infer<typeof LoginItemSchema>;

export const LoginDraftSchema = z.object({
  id: Id.optional(),
  title: z.string().max(200),
  sites: z.array(Site).max(50),
  username: z.string().max(500),
  /** Absent keeps what is stored. */
  password: z.string().max(5_000).optional(),
  /** An `otpauth://` address or the plain key a site shows; an empty text removes it. */
  code: z.string().max(5_000).optional(),
  notes: z.string().max(20_000).optional(),
  profile: Id.optional(),
  use: LoginUseSchema,
});
export type LoginDraft = z.infer<typeof LoginDraftSchema>;

export const MAIN_PROFILE = "main";

/** Sign-ins kept apart, so that two accounts of one site can both stay signed in. */
export const BrowserProfileSchema = z.object({
  id: Id,
  /** Empty for the main one, which always exists. */
  name: z.string().max(40),
  /** How many sites it has sign-ins for. */
  sites: z.number().int().nonnegative(),
});
export type BrowserProfile = z.infer<typeof BrowserProfileSchema>;

/** Fields named after the HTML autocomplete tokens they fill. */
export const CONTACT_FIELDS = [
  "name",
  "given-name",
  "family-name",
  "email",
  "tel",
  "organization",
  "street-address",
  "address-line2",
  "address-level2",
  "address-level1",
  "postal-code",
  "country",
] as const;
export const ContactFieldSchema = z.enum(CONTACT_FIELDS);
export type ContactField = z.infer<typeof ContactFieldSchema>;

export const ContactSchema = z.object({
  id: Id,
  /** Short and unique, such as `home` or `work`; placeholders carry it. */
  label: z.string().min(1).max(40),
  fields: z.partialRecord(ContactFieldSchema, z.string().max(500)),
  /** Further addresses to be reached at. They are never used to sign in. */
  emails: z.array(z.string().max(320)).max(20),
  phones: z.array(z.string().max(40)).max(20),
});
export type Contact = z.infer<typeof ContactSchema>;

/** What the model sees as a placeholder. Passwords, codes and passkeys always are, so they are not here. */
export const BrowserPrivacySchema = z.object({
  hideUsernames: z.boolean().default(true),
  hideEmails: z.boolean().default(false),
  hideContacts: z.boolean().default(true),
  historyDays: z.number().int().min(0).max(3650).default(90),
});
export type BrowserPrivacy = z.infer<typeof BrowserPrivacySchema>;

export const VaultStateSchema = z.object({
  /** Where the key is: the system's keychain, a private file when there is none, or a password. */
  key: z.enum(["keychain", "file", "password"]),
  locked: z.boolean(),
  lockAfterMinutes: z.number().int().min(0).max(1440),
});
export type VaultState = z.infer<typeof VaultStateSchema>;

/** Something an extension may do. The window and the runtime each put it into words. */
export const ExtensionPermissionSchema = z.object({
  /** The manifest's name for it, or `sites` for reading and changing data on websites. */
  id: z.string().min(1).max(200),
  /** For `sites`: the first of them; absent when it is every site. */
  sites: z.array(z.string().max(253)).max(8).optional(),
  /** How many further sites there are. */
  more: z.number().int().positive().optional(),
});
export type ExtensionPermission = z.infer<typeof ExtensionPermissionSchema>;

/** One extension's package for one browser: Chrome runs `devtools`, Firefox runs `browse`. */
export const ExtensionBuildSchema = z.object({
  mode: z.enum(["browse", "devtools"]),
  source: z.enum(["chrome-web-store", "firefox-add-ons", "folder"]),
  /** `adapted`: the other browser's package with a changed manifest, so parts of it may not work. */
  match: z.enum(["original", "store", "adapted"]),
  from: z.string().max(4_096),
  version: z.string().max(60),
  /** Takes effect once that browser starts again. */
  pending: z.boolean(),
  permissions: z.array(ExtensionPermissionSchema).max(200),
  /** Added by an update; the extension stays off until the person turns it on again. */
  addedPermissions: z.array(ExtensionPermissionSchema).max(200).optional(),
  hasPopup: z.boolean(),
  hasOptions: z.boolean(),
});
export type ExtensionBuild = z.infer<typeof ExtensionBuildSchema>;

export const BrowserExtensionSchema = z.object({
  id: Id,
  name: z.string().max(200),
  description: z.string().max(1_000),
  /** For both browsers at once. */
  enabled: z.boolean(),
  /** At most one for each browser. */
  builds: z.array(ExtensionBuildSchema).min(1).max(2),
  /** PNG or SVG as a data address. */
  icon: z.string().max(200_000).optional(),
});
export type BrowserExtension = z.infer<typeof BrowserExtensionSchema>;

/** What an address would install, and what there is for the other browser. */
export const ExtensionOfferSchema = z.object({
  /** Holds both builds when the pair is certain. */
  extension: BrowserExtensionSchema,
  /** Otherwise: similar ones from the other store, for the person to choose from. */
  candidates: z
    .array(
      z.object({
        from: z.string().max(4_096),
        name: z.string().max(200),
        author: z.string().max(200),
        users: z.number().int().nonnegative(),
      }),
    )
    .max(5),
  /** The same package can be tried in the other browser. */
  adaptable: z.boolean(),
});
export type ExtensionOffer = z.infer<typeof ExtensionOfferSchema>;

const Modes = z
  .array(z.enum(["browse", "devtools"]))
  .min(1)
  .max(2);
/** The other browser's package: a store address, or the same package adapted. */
const OtherBuild = z.union([z.literal("adapt"), z.string().min(1).max(4_096)]);

export const VisitSchema = z.object({
  id: Id,
  at: z.number(),
  url: z.string(),
  title: z.string(),
  sessionId: Id,
  by: z.enum(["agent", "person"]),
});
export type Visit = z.infer<typeof VisitSchema>;

export const BrowserLibraryCommandSchema = z.discriminatedUnion("action", [
  z.object({ action: z.literal("vault.state") }),
  z.object({ action: z.literal("vault.unlock"), password: z.string().max(1_000) }),
  z.object({ action: z.literal("vault.lock") }),
  /** Sets, changes or removes (`next` empty) the password that locks the vault. */
  z.object({
    action: z.literal("vault.password"),
    current: z.string().max(1_000).optional(),
    next: z.string().max(1_000),
    lockAfterMinutes: z.number().int().min(0).max(1440),
  }),
  z.object({ action: z.literal("logins.list"), find: z.string().max(200).optional() }),
  z.object({ action: z.literal("logins.save"), login: LoginDraftSchema }),
  z.object({ action: z.literal("logins.delete"), ids: z.array(Id).min(1).max(5_000) }),
  z.object({
    action: z.literal("logins.reveal"),
    id: Id,
    what: z.enum(["password", "code", "notes", "previous"]),
  }),
  z.object({
    action: z.literal("logins.generate"),
    /** Characters, 8 to 128. */
    length: z.number().int().min(3).max(128),
    digits: z.boolean(),
    symbols: z.boolean(),
    /** Words instead of characters; `length` then counts words from 3 to 12. */
    words: z.boolean(),
  }),
  z.object({ action: z.literal("profiles.list") }),
  /** Without an id a new one is made. */
  z.object({
    action: z.literal("profiles.save"),
    id: Id.optional(),
    name: z.string().trim().min(1).max(40),
  }),
  /** Signs out of everything in it; its logins stay, for every profile. */
  z.object({ action: z.literal("profiles.delete"), id: Id }),
  z.object({ action: z.literal("contacts.list") }),
  z.object({ action: z.literal("contacts.save"), contact: ContactSchema }),
  z.object({ action: z.literal("contacts.delete"), id: Id }),
  z.object({ action: z.literal("privacy.get") }),
  z.object({ action: z.literal("privacy.save"), privacy: BrowserPrivacySchema }),
  z.object({ action: z.literal("extensions.list") }),
  /** Reads what an address or folder would install, so the person sees its permissions first. */
  z.object({ action: z.literal("extensions.inspect"), from: z.string().min(1).max(4_096) }),
  z.object({
    action: z.literal("extensions.install"),
    from: z.string().min(1).max(4_096),
    /** For which browsers; both unless the person chose one. */
    modes: Modes,
    /** Needed only when the offer was not certain about the pair. */
    other: OtherBuild.optional(),
  }),
  /** Adds the missing browser to an installed extension. */
  z.object({ action: z.literal("extensions.pair"), id: Id, other: OtherBuild }),
  z.object({ action: z.literal("extensions.enable"), id: Id, enabled: z.boolean() }),
  z.object({ action: z.literal("extensions.update"), id: Id }),
  z.object({ action: z.literal("extensions.remove"), id: Id }),
  z.object({
    action: z.literal("history.list"),
    find: z.string().max(200).optional(),
    before: z.number().optional(),
    limit: z.number().int().min(1).max(500),
  }),
  z.object({ action: z.literal("history.delete"), ids: z.array(Id).min(1).max(5_000) }),
  z.object({ action: z.literal("history.clear"), since: z.number() }),
]);
export type BrowserLibraryCommand = z.infer<typeof BrowserLibraryCommandSchema>;

export const BrowserLibraryReplySchema = z.object({
  vault: VaultStateSchema.optional(),
  logins: z.array(LoginItemSchema).optional(),
  login: LoginItemSchema.optional(),
  /** The one secret asked for. A code also says when it changes and how many seconds it lasts. */
  secret: z
    .object({ value: z.string(), until: z.number().optional(), period: z.number().optional() })
    .optional(),
  profiles: z.array(BrowserProfileSchema).optional(),
  contacts: z.array(ContactSchema).optional(),
  privacy: BrowserPrivacySchema.optional(),
  extensions: z.array(BrowserExtensionSchema).optional(),
  extension: BrowserExtensionSchema.optional(),
  offer: ExtensionOfferSchema.optional(),
  /** The build that could not be installed or updated while the other one was. */
  failedBuild: z.object({ mode: z.enum(["browse", "devtools"]), reason: z.string() }).optional(),
  visits: z.array(VisitSchema).optional(),
});
export type BrowserLibraryReply = z.infer<typeof BrowserLibraryReplySchema>;
