# Agent browser

Every chat can have a browser of its own. The agent works in it, you watch in the Browser tab and can take over at any moment. It is separate from the browsers you use yourself.

## Two modes

The agent starts with one tool, `browser_open`, and chooses a mode. The answer brings the tools of that mode and a short guide.

| Mode | Browser | For |
|---|---|---|
| `browse` | Camoufox, a Firefox | Reading and using ordinary sites |
| `devtools` | The Chrome, Chromium or Edge on this computer | Building and debugging pages: console, network, styles, performance, memory, audits, emulation |

In `devtools` mode a self-signed certificate of this computer itself is accepted, so a local site with HTTPS opens: `localhost`, names under `.localhost`, `127.0.0.1` and `[::1]`. Every other address, also one in the local network, is checked in full. `browse` mode checks every certificate.

Camoufox is downloaded on first use, about 180 MB, and checked against sums that ship with Flecten. All tools are listed in [TOOLS.md](TOOLS.md#agent-browser).

## Who acts

The agent acts, you watch. Clicks on the page do nothing until you press **Take control**. The agent's next browser call then waits. It goes on when you press **Give control back** or go to another tab, and is told what changed.

While you have control, a click on a file field of the page opens the file dialog of the computer you sit at, also a phone, and what you choose goes into the page. All files of one choice must stay under 50 MB. The agent gets neither the files nor their place on your computer.

When something needs you, a card appears in the chat: a picture of the page, what to do and one button. The agent asks this way for a sign-in, a code, a human check such as a CAPTCHA, a payment, a choice, or a last look before sending. Pressing it opens the page with control in your hands. The request ends with **Done** or **I can't do this**, not by leaving the tab, because a code is often in the mail. Flecten does not solve human checks itself.

**Pause and draw** freezes the page. Mark what you mean with a pen, arrow, box or text and continue. The agent gets one picture with your marks and the elements they point at.

## Sign-ins and passwords

On first use Flecten offers to bring cookies and passwords from an installed browser. Nothing is read before you choose the browser and the sites. Newer Chrome versions on Windows let no other program read them; there a CSV export works.

**Settings, Browser, Passwords** keeps logins with one-time codes, passkeys, notes and earlier passwords, and marks weak and reused ones. A login can be used by the agent after asking you, always on its site, or never.

**Profiles** keep sign-ins apart, so two accounts of one site can both stay signed in. A project remembers the profile it used last. Passwords, contacts, extensions and history are shared between profiles.

## What the model sees

- Passwords, one-time codes and passkeys: never. Once one was used, every request to any model carries a name such as `[[password:github.com]]` in its place.
- Usernames, contacts and emails: by **Settings, Browser, Privacy**. You see the real values in the answer.
- A password goes only into the site it was saved for, also when a page asks for it elsewhere.

What this does not cover: a password that a page shows as readable text is visible in a picture of that page. Passwords under four characters are not replaced.

## Where it is kept

The folder `browser` of the profile holds the encrypted vault, extensions, history and the downloaded browser. The vault uses AES-256-GCM. Its key is in the keychain of the system, or in a file only you can read when there is none. With a password of your own the key is wrapped with that password, and the vault locks after a time you choose. Nobody can restore a forgotten one. Sign-ins made while the vault is locked wait in memory and are saved when you unlock it; closing Flecten before that loses them.

The agent's file tools and sandboxed commands cannot read this folder. In full access mode commands run without a sandbox, with your own rights. They can then reach the file and the system keychain, so set a password if you use that mode.

## Extensions

Install once from the Chrome Web Store, Firefox Add-ons or a folder, and the extension works in both modes. Flecten finds the other browser's version in the list Mozilla publishes. When it is not there, you choose from similar ones or try the same package with an adapted manifest, which can lose some functions. Each browser keeps an extension's own settings for itself. The agent can open an extension's popup only in Chrome.

The agent asks before it installs or removes one, except in full access mode. `extensions: false` starts a clean browser to see whether an extension causes a problem.

## History

Pages the agent and you visited in this browser, kept for 90 days unless you change it. Common sign-in codes and tokens in addresses are removed before they are stored; a site's own unusual ones can stay. The agent can search it.
