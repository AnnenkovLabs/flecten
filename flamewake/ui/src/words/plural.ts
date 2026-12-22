/** The form of a word for a number in a language: [one, few, many]. Languages with two forms repeat the second. */
export const forms = (locale: string, n: number, f: [string, string, string]) => {
  const c = new Intl.PluralRules(locale).select(n);
  return c === "one" ? f[0] : c === "few" ? f[1] : f[2];
};
