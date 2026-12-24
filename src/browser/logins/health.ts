/** Judged on this computer only; passwords are never sent anywhere. */

const COMMON = new Set(
  (
    "password password1 password123 passw0rd 123456 1234567 12345678 123456789 1234567890 " +
    "qwerty qwerty123 qwertyuiop abc123 111111 123123 1q2w3e4r iloveyou admin admin123 welcome " +
    "welcome1 monkey dragon sunshine princess football baseball superman batman trustno1 letmein " +
    "master shadow michael login starwars whatever freedom secret changeme default p@ssw0rd"
  ).split(" "),
);

const classes = (password: string) => {
  const chars = [...password];
  return [
    chars.some((char) => char.toLowerCase() !== char.toUpperCase()),
    chars.some((char) => char >= "0" && char <= "9"),
    chars.some(
      (char) => char.toLowerCase() === char.toUpperCase() && !(char >= "0" && char <= "9"),
    ),
  ].filter(Boolean).length;
};

/** Short, repetitive, well known, one kind of character, or made of the account's own name. */
export function isWeak(password: string, username: string, sites: readonly string[]): boolean {
  const lower = password.toLowerCase();
  if (password.length < 8 || new Set(password).size < 5 || COMMON.has(lower)) return true;
  if (classes(password) < 2 && password.length < 14) return true;
  const names = [username.split("@")[0], ...sites.map((site) => site.split(".")[0])];
  return names.some((name) => name && name.length >= 4 && lower.includes(name.toLowerCase()));
}
