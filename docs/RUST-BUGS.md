# Bugs of the TypeScript core, fixed in Rust

The core was rewritten from TypeScript to Rust after version 0.2.12. This file lists the 474 bugs of the old code that were found on the way, or reported by people at that time, and are fixed in the new one. Most were found by reading the code, so not every one was seen to happen.

Each entry says what a person or the model noticed, where the cause was in the old sources (paths of the tag `v0.2.12` or before), and what the Rust core does instead. The names below the headings are the crates in `crates/`.

| Part | Bugs |
|---|---|
| [Safety: commands, paths and secrets](#safety-commands-paths-and-secrets) | 50 |
| [Files, edits and undo](#files-edits-and-undo) | 43 |
| [Commands, terminals and sandboxes](#commands-terminals-and-sandboxes) | 57 |
| [Chats and their storage](#chats-and-their-storage) | 63 |
| [Context, memory and prompts](#context-memory-and-prompts) | 34 |
| [Models and providers](#models-and-providers) | 57 |
| [Subagents, plans and the agent's own tools](#subagents-plans-and-the-agents-own-tools) | 23 |
| [Lines, GitHub and git](#lines-github-and-git) | 34 |
| [Computers, moving chats and the background service](#computers-moving-chats-and-the-background-service) | 21 |
| [Extensions: MCP and modules](#extensions-mcp-and-modules) | 23 |
| [Browser and web](#browser-and-web) | 28 |
| [Twin](#twin) | 22 |
| [Pictures, telemetry, the app and the window](#pictures-telemetry-the-app-and-the-window) | 19 |

## Safety: commands, paths and secrets

### policy

#### A delete behind `sudo -n`, `time -p`, `exec -c` or `setsid` runs without a question
- Where: src/security/destructive.ts:189, src/security/destructive.ts:206
- Cause: every wrapper shares one list of options that take a value, so `sudo -n rm -rf d` drops `rm`. `setsid`, `coproc`, `pkexec`, `busybox` and others are not known as wrappers, and `env -S` and `eval` are not read.
- In Rust: each wrapper has its own options, and `env -S` and `eval` are parsed as lines.

#### `A+=1 rm -rf build` and `A[0]=1 rm -rf build` run without a question
- Where: src/security/shell-lexer.ts:74
- Cause: only `NAME=value` counts as an assignment, so the word is taken for the program.
- In Rust: both forms count before a program. In the names of variables for a server they still do not.

#### A delete inside `bash -ec`, `sudo sh -c` or `find -exec sh -c` runs without a question
- Where: src/security/shell-lexer.ts:330
- Cause: a script is looked for only after the exact words `-c` or `-lc`, and only when the shell is the first word.
- In Rust: `c` counts in any group of letters, the shell is found behind wrappers and in `find -exec`, and a script given by `<<` or `<<<` is read too.

#### A command in a here-document runs without a question
- Where: src/security/shell-lexer.ts:271
- Cause: the body is skipped, but bash runs `$(...)` in it unless the end word is quoted.
- In Rust: the body of an unquoted here-document is searched for commands.

#### A command after `<< -EOF` is taken for text, or text for a command
- Where: src/security/shell-lexer.ts:301
- Cause: the dash of a word such as `-EOF` is taken for the one in `<<-`.
- In Rust: only a dash that touches `<<` strips tabs; any other belongs to the end word.

#### `git push origin +main`, `git push origin :main` and `git push --prune` are not seen as destructive
- Where: src/security/destructive.ts:113
- Cause: only options are compared, and only in full. Git also takes a refspec with `+` or `:` and shortened options such as `--forc`.
- In Rust: these refspecs, `--prune` and unique beginnings of long options count.

#### `git branch -d -f` deletes a branch that is not merged without a question
- Where: src/security/destructive.ts:120
- Cause: only `-D` is known.
- In Rust: `-d` or `--delete` together with `-f` or `--force` counts too.

#### `kubectl -n prod delete` and `docker --context x rm` are not seen as destructive
- Where: src/security/destructive.ts:318
- Cause: the value of an option before the subcommand is taken for the subcommand. Only git had a list of such options.
- In Rust: the subcommand is also looked for after the value of an option.

#### `cargo +nightly publish` runs without a question
- Where: src/security/destructive.ts:318
- Cause: the toolchain is taken for the subcommand.
- In Rust: a word with `+` before the subcommand is skipped.

#### A write to `//dev/sda` runs without a question
- Where: src/security/destructive.ts:364
- Cause: the start of the text is compared with `/dev/`. For the same reason `/dev/../etc/x` counts as a disk.
- In Rust: the path is made plain first.

#### `docker container rm`, `docker image rm` and `helm delete` run without a question
- Where: src/security/destructive.ts:60, src/security/destructive.ts:156
- Cause: these names of known operations are missing.
- In Rust: rules `docker-container-rm`, `docker-image-rm`, the same for podman, and `helm-delete`.

#### A git reset is judged and saved in the wrong folder
- Where: src/security/destructive.ts:277, src/security/destructive.ts:439
- Cause: of several `-C` only the last one counts, `--work-tree dir` is ignored, and `-C $DIR` is taken for a folder with that name.
- In Rust: the folders are joined in order, and one that is not known makes the target unknown.

#### A delete after `cd` is called undoable although it happens somewhere else
- Where: src/security/destructive.ts:439
- Cause: `cd .. && rm -rf build` is judged in the folder where the line started.
- In Rust: `SimpleCommand::directories` has every folder the command may run in, and each of them gets a verdict.

#### `xargs rm -rf` is allowed as if it deleted nothing
- Where: src/security/destructive.ts:449
- Cause: without operands there are no verdicts, and the files come from a pipe.
- In Rust: the words `xargs` adds are an operand that is not known.

#### A delete through a link inside the project is called undoable although the files are outside
- Where: src/security/destructive.ts:454
- Cause: targets are compared by name only.
- In Rust: the folder of a target is resolved first. The link itself still counts as a file of the project.

#### `rm -rf link/../x` is called undoable although the files are outside
- Where: src/security/destructive.ts:453
- Cause: `resolve` drops `link/..` from the text, but the system goes to the parent of what the link names.
- In Rust: a `..` after a link leads to that parent, also after `cd link`.

#### `find -L /etc -delete` is judged as a delete in the current folder
- Where: src/security/destructive.ts:298
- Cause: the first option ends the paths, and `-L`, `-H`, `-P`, `-O3` and `-D x` stand before them.
- In Rust: these options are skipped.

#### Deleting the `.git` of a nested repository is called undoable
- Where: src/security/destructive.ts:427
- Cause: only `.git` at the root is compared, and with exact case.
- In Rust: `.git` counts at any depth and in any case.

#### A delete in `function f { ... }`, `for x do ...` or `{ A=1 rm ...; }` runs without a question
- Where: src/security/shell-lexer.ts:321, src/security/shell-lexer.ts:363
- Cause: the word after `function` is taken for the program, everything after `for x` is skipped up to the next operator, and an assignment after `{` or `if` is taken for the program.
- In Rust: these words are read by their place. A line that defines a function is also never read-only, because `function ls { touch x; }; ls` changes files.

#### `case a in esac > file` writes without a question
- Where: src/security/shell-lexer.ts:321
- Cause: the redirections of a clause are dropped together with its words.
- In Rust: they stay as a command without words.

#### A command in `$(case a in a) ...)` is not seen
- Where: src/security/shell-expansions.ts:130
- Cause: the `)` of the pattern closes the substitution for the reader, and the rest is lost.
- In Rust: after a `case` the rest of the line is searched for commands as well.

#### A command nested nine levels deep is not seen
- Where: src/security/shell-lexer.ts:63
- Cause: deeper levels are dropped, and the caller that looks for destructive commands does not ask whether the reading was complete.
- In Rust: 32 levels are read.

#### `cat ~/notes.txt`, `cat ..`, `cat /etc/*` and `cat a/../../b` read outside the project without a question
- Where: src/security/shell-paths.ts:20, src/security/shell-paths.ts:34
- Cause: a `~` counts as an expansion that is dropped, a pattern is dropped with its folder, and only paths that begin with `/`, `./` or `../` are seen.
- In Rust: `~` is resolved, a pattern gives its folder, and any word with a `..` part counts.

#### `echo x >& /etc/file` writes outside the project without a question
- Where: src/security/shell-paths.ts:24
- Cause: `>&` is always taken for a copy of a descriptor.
- In Rust: it is a file unless the target is a number or `-`.

#### The sandbox lets `env sudo` and `timeout 5 curl` through
- Where: src/security/sandbox.ts:134
- Cause: only the first word of a command is compared with the refused programs.
- In Rust: every program behind wrappers is compared.

#### A path that the system does not let us resolve makes a permission check fail with a raw error
- Where: src/security/lines-refusal.ts:55, src/security/permission-request-key.ts:87
- Cause: `canonicalPath` throws `EACCES`, `ENOTDIR` or `ELOOP` out of the permission check.
- In Rust: a closed place is refused by its name first, and any other path that cannot be verified is refused with the reason.

#### A request to the model fails with "Cannot register an empty or tagged secret"
- Where: src/security/provider-secrets/vault.ts:50, src/security/provider-secrets/vault.ts:120
- Cause: a credential that already has a tag inside, such as `password=x[[secret_...]]`, is registered as a new secret, which throws. The text stays in the chat, so every later request fails too.
- In Rust: such a value is left as it is; its secret part is a tag already.

#### The password of a URL reaches the provider when it has a bare `%`
- Where: src/security/provider-secrets/scanner.ts:102
- Cause: `decodeURIComponent` throws on `p4ss%word`, and the whole URL is skipped.
- In Rust: the password is protected as it is written, and decoded only where that works.

#### The model loses a tool, or a call its id, when a short secret has the same text
- Where: src/security/provider-protection.ts:22, src/security/provider-protection.ts:82
- Cause: every string of a request is replaced, so a key `read` turns the tool name `read` into a tag.
- In Rust: only free text is replaced; names, ids, model settings and image data stay.

#### A running subagent keeps the old answer for destructive commands after the setting changes
- Where: src/security/permissions.ts:55
- Cause: an engine without its own answer copies the one of its parent when it starts.
- In Rust: it asks the parent each time.

#### A folder approved by a relative name is saved for another folder
- Where: src/security/session-grant.ts:36
- Cause: the name is resolved from the folder the process runs in, not from the folder of the request.
- In Rust: it is resolved from the folder of the request.

#### The agent can read the config with inline API keys
- Where: src/security/critical-paths.ts:60
- Cause: `PROFILE_CLOSED` does not name `flecten.config.json` (or the former `liquid.config.json`), which may hold keys and headers of providers.
- In Rust: both are closed to the agent on every system, and so is `browser`, the sign-ins of the agent browser.

#### On Windows the agent can change files that are read-only elsewhere
- Where: src/security/critical-paths.ts, the Windows branch
- Cause: it leaves out `HOME_READ_ONLY`, so the shell and Git settings in the home folder are writable.
- In Rust: the Windows list has them too.

### base

#### Large numbers in tool arguments and outputs change in the stored history
- Where: src/util/redact.ts:158, src/util/redact.ts:160
- Cause: every string that is JSON is parsed and written again to mask secrets, also when it has none: `12345678901234567890` becomes `12345678901234567000` and the original spacing is lost.
- In Rust: only the bytes of a masked value are replaced; a text without secrets comes back untouched.

#### A secret deep inside nested data is stored unmasked
- Where: src/util/redact.ts:172
- Cause: objects and lists below 32 levels are returned as they are.
- In Rust: every level is masked.

#### A quoted password shows when the text was cut before its closing quote
- Where: src/util/redact.ts:41
- Cause: the pattern for `password = "..."` needs the closing quote, so a shortened output keeps the visible part of the value.
- In Rust: without a closing quote the value is masked up to the end of the line.

#### A registered secret with spaces shows in the live output
- Where: src/util/redaction-stream.ts:60
- Cause: the stream masks whole secrets only from its own list; registered ones are looked up word by word, where one with spaces never matches.
- In Rust: registered secrets are in the same list, also those registered while the stream runs.

#### A private key behind a quote shows in the live output
- Where: src/util/redaction-stream.ts:203
- Cause: a key block is recognised only when `-----BEGIN` is a word of its own, so `tls = "-----BEGIN PRIVATE KEY-----` and a key inside one line of JSON pass through.
- In Rust: the marker opens a block at the end of a word too. Code that only names the marker stays visible.

#### Live output disappears after a private key that ends with a quote
- Where: src/util/redaction-stream.ts:186
- Cause: the end of a block must be the end of a word; after `-----END PRIVATE KEY-----"` everything else is hidden until the command ends.
- In Rust: the block ends at the marker, and the rest of the word is ordinary text.

#### A file with a long name cannot be written
- Where: src/util/atomic.ts:46
- Cause: the temporary file is named after the whole target plus 42 bytes, which exceeds the limit of 255 bytes (ENAMETOOLONG) for names over 213 bytes, about 106 Cyrillic letters.
- In Rust: the temporary name holds at most the first 100 bytes of the target's name.

#### A git call waits past its deadline when a hook leaves a process behind
- Where: src/store/checkpoints/shadow-git.ts:295
- Cause: the call also waits for the end of stdout and stderr, which a background process of the hook keeps open; killing git does not close them.
- In Rust: one second after git has ended the output read so far is the result.

#### Two processes write the same settings file at once
- Where: src/config/secrets.ts:138
- Cause: after 10 seconds of waiting the lock of a live holder is deleted and the work runs without any lock. A holder that works longer than 15 seconds loses its lock as well, because nothing refreshes it.
- In Rust: a holder refreshes its lock every 5 seconds, a live lock is never deleted, and after a minute the caller gets the error `file_locked`.

#### Flecten hangs at start with a busy processor when another user has the project open
- Where: src/app/project-lock.ts:299
- Cause: a lock file that cannot be read (mode 0600 of another user) counts as gone, so taking the lock is tried again and again without a pause or an end.
- In Rust: such a lock counts as held; after the usual wait the start fails with a message that names the file.

#### A start after a crash can keep the processor busy for five seconds
- Where: src/app/project-lock.ts:302
- Cause: when the guard file of an interrupted cleanup is left, the loop retries without a pause until the guard is five seconds old.
- In Rust: it pauses between the tries.

#### A restart of the background host that takes too long reports "The operation was aborted"
- Where: shared/daemon-protocol.cjs:116
- Cause: the deadline of 30 seconds rejects the pause inside the loop, so the message behind the loop is never reached.
- In Rust: the deadline itself carries the message `the replacement host did not start in time`.

#### A tool whose arguments are a recursive union breaks every request to the provider
- Where: src/util/schema-flatten.ts:95
- Cause: references are followed without remembering them between union branches, so a union that contains itself ends in "Maximum call stack size exceeded".
- In Rust: the expansion has a limit of depth and size; past it the schema is sent as it is.

#### An output of two lines gets the note "0 lines omitted"
- Where: src/util/truncate.ts:86
- Cause: with a limit of one line both the first and the last line are kept, and the note is added although nothing is missing.
- In Rust: the text stays whole when both halves cover it.

#### A lock of a process that died is kept by a new process with its number (issue 24)
- Where: src/store/storage-migration/state.ts:52
- Cause: `engine.lock` holds only a process number. After a restart of the computer it often belongs to another program, and Flecten waits for it for ever.
- In Rust: the lock also holds the start time of the process. A lock without one counts only while the process is `flecten-agent` or `bun`.

### hooks

#### A module that was unloaded during a call can leave other modules never cleaned up
- Where: src/core/services/registry.ts:152
- Cause: `layers.map((layer) => layer.acquire(...))` throws on the unloaded layer and drops the release functions of the layers taken before it, so their user count never returns to zero.
- In Rust: each acquired layer is an `OnDrop` handle held at once, so a failed call releases what it took.

#### A header of an HTTP hook that names the content type is sent doubled
- Where: src/core/hooks/execute.ts:178
- Cause: the headers of the hook and the fixed ones are merged in a plain object, so `Content-Type` and `content-type` both survive and `fetch` joins them to `text/plain, application/json`.
- In Rust: the fixed headers replace those of the hook, whatever their case.

## Files, edits and undo

### tools-fs

#### A content search without a match can print lines of `secrets.json`
- Where: src/tools/grep/run.ts:48
- Cause: the search without ripgrep had a shorter exclusion list, and the related-word search ran it.
- In Rust: one walk with one exclusion list serves every search.

#### `afterContext` or `beforeContext` alone loses leading context and reorders lines
- Where: src/tools/grep/ripgrep.ts:213
- Cause: blocks were kept together only for `context`.
- In Rust: any context option keeps neighbouring lines in one block.

#### Reading a large file from the end returns its start
- Where: src/tools/read/run.ts:363
- Cause: the tail was cut from the whole text, which files over 20 MiB do not keep.
- In Rust: the streamed read keeps the last lines.

#### Editing a file with a BOM or in UTF-16 after a search says it changed
- Where: src/tools/grep/ripgrep.ts:95
- Cause: the search remembered another decoding than the edit compares.
- In Rust: every record uses `decode_file_bytes`; the same holds for notebooks.

#### Listing an ignored folder shows it as empty
- Where: src/tools/read/formats.ts:28, src/tools/glob/run.ts:156
- Cause: ignore rules were matched against the folders above the listed one.
- In Rust: only the listed entries are judged.

#### A folder rule such as `skip/` does not hide the folder in a listing
- Where: src/tools/glob/gitignore.ts:60
- Cause: the last part of a path was always taken for a file.
- In Rust: the listing says whether an entry is a folder.

#### A search that finds nothing fails for some file types or for a large folder
- Where: src/tools/grep/run.ts:183, src/tools/grep/run.ts:374
- Cause: after no match it searched once more with fewer types and a 10 second limit.
- In Rust: there is no second search of that kind; the result is "No matches found".

#### One unreadable file turns a search into an error
- Where: src/tools/grep/ripgrep.ts:387
- Cause: ripgrep exits with 2 after any file error, and its matches were thrown away.
- In Rust: the unreadable file is skipped.

#### The related-word search shows the same page for every `offset`
- Where: src/tools/grep/ripgrep.ts:487
- Cause: the offset was not passed to the rendering.
- In Rust: it is passed.

#### A missing path with `..` is reported as another path
- Where: src/tools/read/run.ts:224
- Cause: `replace("..", ".")` ran over the whole message.
- In Rust: only the period after the path is left out when the path ends in one.

#### A file ending in a cut UTF-8 sequence counts as changed right after it was read
- Where: src/tools/read/run.ts:181
- Cause: the last piece of the decoder was not added to the remembered text.
- In Rust: the remembered text is the decoded file.

#### Undoing a `write` over a UTF-16 file brings it back as UTF-8
- Where: src/tools/write/run.ts:104
- Cause: the checkpoint got the decoded text in place of the file.
- In Rust: it gets the bytes.

#### Writing text that starts with a byte order mark over a UTF-16 file makes the next change say the file changed
- Where: src/tools/write/run.ts:117
- Cause: the content was remembered with the mark, which the next decoding drops.
- In Rust: the remembered text is the decoded file.

#### A read of the last lines says the file continues after its end
- Where: src/tools/read/run.ts:455
- Cause: a read from the end counted as one that stopped after `limit` lines.
- In Rust: the footer is left out.

#### A notebook in UTF-16 is shown as raw JSON
- Where: src/tools/read/run.ts:300
- Cause: the notebook was read as UTF-8 whatever its byte order mark said.
- In Rust: it is decoded first.

#### A read says "Long lines truncated in place" although no line is long
- Where: src/tools/read/run.ts:432
- Cause: the note also appears when the byte budget ran out in lines after the shown range, which "Showing lines ... to continue" already explains. The model then looks for a cut line that does not exist.
- In Rust: the note appears only when a line is cut.

#### A read shows nothing of a short line that follows a very long one
- Where: src/tools/read/run.ts:408
- Cause: a cut line uses up the byte budget with its whole length, so the next one says "line truncated, 3 chars" without its text.
- In Rust: only what is shown counts.

### tools-edit

#### Editing a file that is not UTF-8 turns its other characters into U+FFFD
- Where: src/tools/edit/run.ts:232, src/tools/apply-patch/run.ts:66
- Cause: the whole file was decoded with replacement characters and written back.
- In Rust: `edit` and patch updates refuse such a file and say why.

#### Editing through a link inside the project turns the link into a copy
- Where: src/tools/edit/run.ts:266, src/tools/apply-patch/run.ts:118
- Cause: the new file was renamed over the link, so the file it named stayed as it was.
- In Rust: the content is written to the file the link leads to.

#### `apply_patch` with `Move to` drops the executable bit
- Where: src/tools/apply-patch/run.ts:87
- Cause: the mode was taken from the target path, which does not exist yet.
- In Rust: the moved file gets the mode of the old one.

#### A failed patch can bring files back with other bytes or without their mode
- Where: src/tools/apply-patch/run.ts:128
- Cause: the rollback encoded the decoded text again and found no mode for a removed file.
- In Rust: it writes back the old bytes with the old mode.

#### A failed rename by letter case alone removes the file on macOS and Windows
- Where: src/tools/apply-patch/run.ts:128
- Cause: the rollback restored the old name first and then removed the new name, which is the same file there.
- In Rust: new files are removed before old ones are restored.

#### Undoing an edit of a UTF-16 file brings it back as UTF-8
- Where: src/tools/edit/run.ts:259, src/tools/apply-patch/run.ts:300
- Cause: the checkpoint got the decoded text in place of the file.
- In Rust: it gets the bytes and the mode.

#### One CRLF line makes `apply_patch` turn every line of the file into CRLF
- Where: src/tools/apply-patch/hunks.ts:280
- Cause: the ending was chosen once for the whole file.
- In Rust: each line keeps its own ending.

#### The escape fallback writes a literal `\n` into the file
- Where: src/tools/edit/match.ts:393
- Cause: `oldString` was unescaped to find the text, `newString` was not.
- In Rust: when the unescaped text matched, `newString` is unescaped too.

#### Undo of an edit takes the executable bit from a script
- Where: src/tools/edit/run.ts:260
- Cause: the checkpoint gets the old text without the permissions of the file, and undo then writes a new file with the default ones.
- In Rust: the checkpoint has the permissions too.

### tool-util

#### A file with a UTF-8 BOM, or in UTF-16, is reported as changed by someone else although its text is the same
- Where: src/tools/util/read-tracker.ts:140
- Cause: the recorded hash is over text decoded by `decodeFileBytes` (BOM kept, UTF-16 understood), the check reads with `Bun.file().text()`, which drops the BOM and assumes UTF-8.
- In Rust: `detect_external_changes` decodes with the same `decode_file_bytes`.

#### The model is told that a list or null it sent "received object" where an object was expected
- Where: src/tools/repair/index.ts:185
- Cause: the message uses `typeof`, which answers `object` for arrays and null.
- In Rust: the message names `array` or `null`.

#### Symbol ranges end at the first line for code with a lone lifetime or an escaped backslash before a brace
- Where: src/tools/util/code-symbols.ts:247
- Cause: `braceDelta` takes the `'` of `&'a` for an opening quote and `\\'` for an escaped quote, so the `{` after it is not counted.
- In Rust: lifetimes are not quotes and a backslash consumes the next character.

#### The repository map lists `from` as a declaration of a file that only re-exports types
- Where: src/tools/util/ast-symbols.ts:240
- Cause: the parser of the editor reads `export type * from "./a"` as a type alias named `from`, and the name is taken from it. `export type * as x` gives `as`.
- In Rust: the parser knows the statement, and a re-export declares nothing.

### checkpoints

#### Redo of a shell command deletes an ignored file that the command never touched
- Where: src/store/checkpoints/shell.ts:176, src/store/checkpoints/snapshots.ts:81
- Cause: the snapshot taken after a command is cached although it still lists ignored files that were added for the command and then released from the index. The next command records them as deleted.
- In Rust: a snapshot is cached only while the index is still the one it was written from.

#### Two shell commands at once record an ignored file as deleted
- Where: src/store/checkpoints/snapshots.ts:173
- Cause: one command releases the ignored files it added to the shared index while another is between its two snapshots.
- In Rust: added files leave the index only after every shell step under way has ended.

#### Undo or prune loses a checkpoint object ("Checkpoint object is missing")
- Where: src/store/checkpoints/store.ts:80
- Cause: the capture and prune lock belongs to one store object while several share the folder, so a sweep removes an object whose manifest is not written yet.
- In Rust: the lock is keyed by the canonical store folder.

#### A delete that cannot be undone is treated as undoable
- Where: src/store/checkpoints/snapshots.ts:296, src/store/checkpoints/shell.ts:100
- Cause: when listing the ignored files times out or git fails, the list is empty and the check answers "0 files, within limits".
- In Rust: an unfinished listing counts as over the limit.

#### Undo of a shell command makes a private file readable by others
- Where: src/store/checkpoints/shell.ts:319
- Cause: git knows only 644 and 755, and that mode is written back over a 0600 file.
- In Rust: the permissions of a file that is still there are kept when its executable bit agrees with git.

#### A restore writes over `.GIT` or `.Env`
- Where: src/store/checkpoints/restore.ts:27
- Cause: `isProtectedPath` compares names with their case, while Windows and macOS do not tell the cases apart.
- In Rust: names are compared without case everywhere, and on Windows `\` separates folders.

### text

#### A long command output excerpt can contain more lines than the line limit
- Where: src/terminal/output-fold.ts:228
- Cause: the line budget for error windows reserves six lines for "lines omitted" markers, but every window adds its own marker, so output with many scattered errors overruns `maxLines`.
- In Rust: each window also counts the marker before it against the line limit.

### workspace

#### On macOS the file explorer can rename or trash `.git`, `.flecten` and other internal folders
- Where: src/app/workspace-files.ts:13
- Cause: protected folder names are compared case-sensitively except on Windows, while the default macOS file system ignores case.
- In Rust: names are compared without case on Windows and macOS.

#### On macOS a preview can show the stored secrets under another letter case
- Where: src/app/file-preview.ts:108
- Cause: the `secrets.json` and internal folder checks are case-sensitive on macOS.
- In Rust: the checks ignore case on Windows and macOS.

#### Pull request links of every chat disappear after a passing read error
- Where: src/app/pull-links.ts:55
- Cause: any read error other than a missing file renames pulls.json aside and starts an empty list.
- In Rust: only a file that does not parse is set aside; a read error is reported and the next call reads again.

#### The SQLite viewer shows large integers rounded
- Where: src/app/sqlite-viewer.ts:242
- Cause: integers above 2^53 pass through a JavaScript number.
- In Rust: such integers are returned as text with every digit.

#### A file with a backslash in its name cannot be opened, saved or replaced on Linux
- Where: src/app/file-preview.ts:100
- Cause: `realpath` of the runtime takes the backslash for a folder separator, so the file is not found, or `sub\y.ts` opens `sub/y.ts`; `src/app/workspace-files.ts:11` also replaces the backslash in the returned path.
- In Rust: a backslash is a part of the name except on Windows.

#### `readme.md` cannot be renamed to `README.md` (issue 28)
- Where: src/app/workspace-files.ts:47
- Cause: on a disk that ignores case the new name exists: it is the same file.
- In Rust: a target that is the same file is allowed.

## Commands, terminals and sandboxes

### exec

#### Work done in a sandbox after "apply" is deleted without a warning
- Where: src/sandbox/manager.ts:327
- Cause: `applied: true` is never cleared, so commits made later count as disposable and go with `branch -D`.
- In Rust: the applied commit is stored (`appliedCommit`) and compared with HEAD; a record without it needs a merge or force.

#### A sandbox with uncommitted work is deleted without a warning when git cannot read it
- Where: src/sandbox/manager.ts:320
- Cause: a failed `git status` reads the same as a folder that is gone, and the folder is then removed.
- In Rust: the failure of git is the answer, and only force removes such a sandbox.

#### A move onto an existing branch orphans the commits of another checkout
- Where: src/sandbox/worktree.ts:113
- Cause: the branch is moved before `worktree add`, which then fails because the branch is checked out elsewhere.
- In Rust: a branch in use is refused first, and a failed checkout puts the branch back.

#### Two sandboxes get the same ports
- Where: src/sandbox/manager.ts:352
- Cause: `finish` gives the ports back, and a later `remove` deletes the lease again although another sandbox holds it by then.
- In Rust: a lease is deleted only for its owner.

#### Applying a sandbox corrupts files that are not UTF-8, or fails for people who color their diffs
- Where: src/sandbox/git.ts:59, src/sandbox/worktree.ts:214
- Cause: the patch is decoded as text; `color.diff=always`, `diff.noprefix` and external diff tools change it.
- In Rust: the patch stays bytes and is made without those settings.

#### A new sandbox never opens when its setup starts something in the background
- Where: src/sandbox/setup.ts:98
- Cause: the setup waits for the end of a pipe that the background process keeps open.
- In Rust: the output is read for at most half a second after the command ended.

#### A background job stays "running" after its command ended
- Where: src/terminal/jobs.ts:307
- Cause: a process that left the scope of the job holds the pipe, and the end waits for the pipe without a limit.
- In Rust: the output is read for at most half a second after the command ended.

#### The end of a terminal's output is missing
- Where: src/terminal/session.ts:439
- Cause: the PTY is closed as soon as the process ends, before its last output was read.
- In Rust: the reader finishes first, for at most half a second.

#### Escape codes show in the output although colors are off
- Where: src/terminal/session.ts:353, src/terminal/jobs.ts:289
- Cause: each piece is cleaned alone, so a sequence split between two reads stays.
- In Rust: `fl_text::AnsiStripper` keeps its place between the pieces.

#### The screen of a terminal is overwritten from its first line
- Where: src/terminal/vt100.ts:185
- Cause: keyboard sequences such as `ESC[>1u` and `ESC[=5u` are read as "restore the cursor".
- In Rust: sequences with `<`, `=` and `>` are ignored.

#### Output is lost after leaving vim or less in a terminal that was resized
- Where: src/terminal/vt100.ts:53
- Cause: the main screen behind the alternate one keeps its old size.
- In Rust: both are resized.

#### Making a terminal lower drops its newest lines
- Where: src/terminal/vt100.ts:53
- Cause: the grid is cut from below, where the cursor is.
- In Rust: lines above the cursor go into the scrollback.

#### The app freezes or fails on a sequence with a huge count
- Where: src/terminal/vt100.ts:279, src/terminal/vt100.ts:263
- Cause: `ESC[2000000000S` scrolls line by line that often, and `L`, `@` allocate that many cells.
- In Rust: a count never passes the size of the screen.

#### The agent does not see that `cat` waits for input
- Where: src/terminal/input-wait.ts:6
- Cause: new versions of `cat` wait in `splice`, and only `read` is known.
- In Rust: `splice` counts too.

#### A confined terminal never reports that a program waits for input
- Where: src/terminal/input-wait.ts:83
- Cause: the known process is `bwrap`, which has no controlling terminal.
- In Rust: the shell below `bwrap` is looked up.

#### Memory limits are four or sixteen times too generous on machines with large pages
- Where: src/terminal/process-tree.ts:20
- Cause: a page is taken for 4096 bytes; some ARM Linux systems have pages of 16 or 64 KiB.
- In Rust: the system is asked.

#### A job that cannot start is reported as finished before it is reported as started
- Where: src/terminal/manager.ts:94
- Cause: the failure is published inside `start`, before the event of the start.
- In Rust: the start always comes first.

#### Waiting for a persistent job never ends after its session closed
- Where: src/terminal/jobs.ts:362
- Cause: a detached job tells nobody that it ended, and `settledJob` waits for that.
- In Rust: the wait ends when nobody will tell it any more.

#### The log of a background job starts with a broken character
- Where: src/terminal/jobs.ts:294
- Cause: a log over its limit is cut at a byte, which can be inside a character.
- In Rust: the cut is between two characters.

#### The output of a confined command has a broken character in its middle
- Where: src/security/os-sandbox-output.ts:65
- Cause: the first and the last part are decoded on their own, also when nothing between them is missing.
- In Rust: `OutputEnds::text` decodes them together, and drops the rest of a cut character at a gap.

#### A terminal of the agent with fish as its shell closes at once
- Where: src/terminal/session.ts:209
- Cause: `setsid` runs without `-c`, so the shell has no controlling terminal, and fish ends with "No TTY for interactive shell".
- In Rust: the terminal always controls its session. fish starts without its questions to the terminal, because nobody answers them there and it waits ten seconds.

#### Questions of a program to the terminal show up as text on the screen
- Where: src/terminal/vt100.ts:151
- Cause: `ESC P`, `ESC X`, `ESC ^` and `ESC _` start a text for the terminal itself, and only `ESC ]` is known. fish and vim send such texts. After `ESC %` or `ESC *` one more character is part of the sequence.
- In Rust: `Vt100Screen` skips all of them.

#### The rest of a sequence shows up as text when another one follows before its end
- Where: src/terminal/vt100.ts:175
- Cause: `ESC` inside a sequence counts as a part of it. Output of a program that was killed ends like that.
- In Rust: `ESC` always starts a new sequence.

#### A job that ran out of time is shown as stopped by the user
- Where: src/terminal/jobs.ts:219
- Cause: a stop in the half second between the end of the time and the forced end replaces the reason.
- In Rust: the first reason stays.

#### A background job runs on for ever after a crash
- Where: src/terminal/process-scope.ts
- Cause: only the process that started a command knows how to end it. When that process is killed, nobody is left who ends its jobs.
- In Rust: `ProcessScope` names its owner, and `end_orphans` ends the commands of owners that are gone at the next start.

#### A process that starts during the end of its command stays
- Where: src/terminal/process-tree.ts
- Cause: the processes are listed once and then killed one after the other. What starts between the two has no parent any more, so nothing finds it. A dictation that is cancelled right after its start hangs until its engine ends by itself.
- In Rust: `kill_process_tree` stops the processes and looks again until nothing new is there, and kills them then.

#### The end of a large output is missing
- Where: src/security/os-sandbox.ts:15, src/tools/bash/run.ts:35
- Cause: the output that is still queued in the core half a second after the command ended is dropped, and it can hold megabytes. The answer then has neither the last lines nor a word about it.
- In Rust: the pipes are read as fast as the command writes, so only what the pipe holds is left at its end.

#### On macOS a confined command loses its terminal and its streams by name
- Where: src/sandbox, the seatbelt profile
- Cause: the profile closed the device of the terminal, `/dev/fd`, `/dev/stderr` and `/dev/zero`. Programs believed there was no terminal, and `> /dev/stderr` failed.
- In Rust: these are open. They belong to the command itself.

#### On Windows the copy of a project stays half removed
- Where: src/sandbox/worktree.ts, `removeWorktree`
- Cause: a program that has just ended may hold the folder for a moment. Git then forgets the worktree, deletes its files and reports an error, and the removal stopped there: the folder and the branch stayed.
- In Rust: once git has forgotten the worktree, the rest of the folder is deleted, with a few seconds for Windows to let go of it, and then the branch.

### tools-shell

#### A script that takes too long or is stopped never gives its result
- Where: src/tools/batch-exec/run.ts:105, src/tools/batch-exec/rpc.ts:207
- Cause: only the script itself is killed. A program it started keeps the pipes open, and the call waits for their end without a limit; the file of the script stays on disk as well.
- In Rust: the whole process tree ends, and the pipes are read for at most half a second after that.

#### A script that timed out still waits for the tools it called
- Where: src/tools/batch-exec/run.ts:190
- Cause: the calls are awaited, but nothing tells them to stop, so a slow command inside the script runs to its own end.
- In Rust: they get a signal of the script, which stops them with it.

#### The output of a remote job with a long log cannot be read
- Where: src/tools/jobs/remote.ts:139
- Cause: the answer of the other machine is parsed from the output that was already cut for the model, so it is broken JSON and the job counts as unconfirmed.
- In Rust: the answer is taken from the data of the result, which is whole.

#### Reading a long background log by offset skips lines or shows nothing
- Where: src/tools/jobs/run.ts:59
- Cause: the offset counts from the start of the kept part, which moves when the log drops its oldest lines.
- In Rust: offsets count from the start of the job, and output that is no longer kept is named.

#### A full disk turns a working command into a timeout
- Where: src/tools/bash/collector.ts:48
- Cause: a failed write to the log ends the reading of the pipe. The command then waits for room in it until its time is over, and its output is lost.
- In Rust: the pipe is read on, and the result comes without the path of a log.

#### A repeated submit through bash starts the remote workload twice
- Where: src/tools/bash/dispatch.ts:57
- Cause: `id` and `timeoutMs` of the call are left out, so every submit gets a new id.
- In Rust: both are passed on, and the same id finds the job that is already there.

#### A script gets a strange error for a tool named like a property of every object
- Where: src/tools/batch-exec/rpc.ts:235, src/tools/batch-exec/rpc.ts:249
- Cause: `callTool("constructor")` finds an inherited property of the table of tools instead of nothing.
- In Rust: only the names of tools are looked up, and the answer is that the tool is not available.

#### Commands draw colors and cursor movements into their output under an access policy
- Where: src/tools/bash/run.ts:338
- Cause: the allowed variables of the host come after the ones for quiet output, and `TERM` is among them.
- In Rust: `TERM=dumb` goes over the host; only the variables of the session itself come after it.

#### A broken character stands at the gap of long output
- Where: src/tools/bash/collector.ts:31
- Cause: both kept parts are cut at a byte and decoded on their own.
- In Rust: the cut falls between characters.

#### Long output keeps three megabytes and says one kilobyte is missing
- Where: src/tools/bash/collector.ts:62
- Cause: the first part grows to 2 MiB before the rolling end of 1 MiB starts, so a result of up to 3 MiB is whole and still carries the note of an omission.
- In Rust: the first and the last MiB are kept, as the limit of 2 MiB says.

#### A background command in a missing folder reports a missing system program
- Where: src/tools/bash/background.ts:38
- Cause: the folder is not looked at before the start, so the failed spawn names the program that was to run, such as `/usr/bin/prlimit`.
- In Rust: the error is `Folder not found` with its path.

### tool-exec

#### `~/file` is checked as a file of the project and opened in the home folder
- Where: src/core/loop/permission-request.ts:168
- Cause: the path was joined to the project folder without the meaning of `~` that the file tools and `bash` give it. The sandbox, denies and the question for an outside folder all saw `<project>/~/file`.
- In Rust: `~` is resolved the same way for the check and for the tool, so the home folder is asked for like any other folder outside.

#### A command typed into a running terminal is judged in the wrong folder
- Where: src/core/loop/permission-request.ts:140, src/core/loop/shell-risk.ts:55
- Cause: the check used `cwd` of the arguments or the project folder, while a terminal that runs keeps its own folder. `rm -rf build` outside the project counted as inside.
- In Rust: the folder of the running terminal is used for the request, the sandbox and the risks.

#### The check that runs after an edit has no sandbox and asks nobody
- Where: src/core/loop/shadow-verify.ts:33
- Cause: it started the command itself with the whole environment, past the permission rules, the sandbox and the hooks.
- In Rust: it runs through `bash` of the session, and only where the same call would need no question and no hook watches calls.

#### `bun test` fails with "Command timed out after 30000ms" although nobody set that limit
- Where: src/core/loop/shadow-verify.ts:88
- Cause: the limit of the check in the background was handed to the model as the result of its own command. Cancelling the call did not end the wait, and only the shell was stopped, not what it had started.
- In Rust: a check that a call waits for has the time of an ordinary command, one that did not finish is thrown away and the command runs, and cancelling stops the whole process tree.

#### A file read ahead of time comes back as "unchanged since earlier read" though the model never saw it
- Where: src/core/loop/stream-dispatch.ts:140
- Cause: a read that started during the answer marked its lines, file and instructions as shown even when its result was thrown away. The next read of the same lines sent no content.
- In Rust: the marks are taken back together with the result.

#### A hook that changes arguments behind a protected provider writes `[[secret_...]]` into files
- Where: src/core/loop/tools.ts:207
- Cause: the hook saw tags and gave them back, and nothing put the secrets in their place again.
- In Rust: the arguments of the hook get their secrets back before they are used.

#### Cancelling one call of a paused subagent, or a file that cannot be read any more, ends the whole run
- Where: src/core/loop/tools.ts:309, src/core/loop/tools.ts:314
- Cause: the wait for the mailbox and the second look at the paths threw through every call of the answer.
- In Rust: both become the result of that call.

#### One failing call loses the results of the calls beside it
- Where: src/core/loop/tools.ts:461
- Cause: `Promise.all` gave up at the first error, while the other calls went on without anybody waiting for them.
- In Rust: every call that started ends with a result, and only a journal that cannot be written ends the run.

#### Two edits at once of one file under two names lose one of them
- Where: src/core/loop/path-locks.ts:11
- Cause: the lock knew a file by its spelling, so a link or `~` made it a second file.
- In Rust: the lock uses the resolved path.

#### A program that calls a tool stops the reads that were started ahead
- Where: src/core/loop/tools.ts:497
- Cause: calls inside a call shared the reads of the outer answer and cancelled all of them at their end.
- In Rust: calls inside a call have nothing to do with them.

#### A note written while allowing a folder never reaches the model
- Where: src/core/loop/tool-authorization.ts:122
- Cause: only the words of the last question were kept, not those of the questions for folders before it.
- In Rust: all of them are added to the result.

#### A command that is refused again and again is never noticed
- Where: src/core/loop/command-repeat.ts:123, src/core/loop/command-repeat.ts:183
- Cause: a shell failure without an exit code counted neither as a failed command nor as a failed tool.
- In Rust: it counts as a failed tool.

#### Looking at a background command through `bash` never counts as polling
- Where: src/core/loop/command-repeat.ts:77
- Cause: only `bash` with a command was known, not its operations `read`, `list`, `status`, `output` and `wait`.
- In Rust: these are polls too.

#### A job that makes progress is reported as "the exact same output"
- Where: src/core/loop/command-repeat.ts:81
- Cause: of a long output only the length, the start and the end were compared.
- In Rust: the whole output is compared.

#### `chats computers` is refused while planning
- Where: src/core/loop/permission-request.ts:37
- Cause: the operation was missing in the list of those that only read, so it counted as a change.
- In Rust: it is a read.

#### A new file in the root of a Windows drive is checked under a wrong name
- Where: src/core/loop/permission-request.ts:83
- Cause: `C:\` ends with a separator of its own, but only `/` was looked for, so the name lost its first letter.
- In Rust: paths are put together from their parts.

#### `bun test` runs before the edits it was sent with
- Where: src/core/loop/path-locks.ts:86, src/core/loop/path-locks.ts:103
- Cause: a waiting command held back the paths asked for after it but went ahead of the ones asked for before it, so of `write a.ts`, `edit a.ts`, `bash` in one answer the command ran second. An edit of a new file also came to the lock later than the command after it, because its path took longer to resolve.
- In Rust: the calls get their turn in the order they were asked for, and wait only for earlier calls that change the same files.

## Chats and their storage

### session

#### After one failed write the rest of the chat is never saved
- Where: src/core/session/persistence.ts:41
- Cause: Every write is chained with `then` onto the promise of the one before it. Once a write fails, that promise stays rejected, so no later event or queue is written although the disk works again, and every later run ends with the old error because it waits for the journal. The error is told once.
- In Rust: What could not be written stays first in line and is tried again with the next write. The chat goes on without a hole in its journal, and a new failure is told again.

#### A message sent again after an error is silently dropped
- Where: src/core/session/session.ts:482
- Cause: The id of the send is remembered before the run is accepted. When the run is refused or its attachments cannot be read, the client that repeats the send with the same id gets `duplicate`, and no run starts.
- In Rust: The id is forgotten when the run did not begin.

#### The model never hears that a background command ended
- Where: src/core/session/session.ts:296
- Cause: The notices of finished commands are taken out of their list before the attachments of the waiting messages are loaded. When one of those cannot be loaded, the run ends and the notices are gone.
- In Rust: The notices are taken after the attachments are loaded, so they wait for the next run.

#### Old settings come back after a message that could not be sent
- Where: src/core/session/session.ts:177
- Cause: Settings changed while a message is being prepared are put aside until the end of the run. When the preparation fails, they stay aside. Settings changed later apply at once, and then the end of the next run puts the older ones over them.
- In Rust: What was put aside applies when the preparation fails.

#### Calibrating one model can erase the profiles of all others
- Where: src/core/session/calibrated-profiles.ts:117
- Cause: A file that cannot be parsed is read as empty, and the save then writes only the new profile over it. The save is not atomic, so a crash in the middle leaves exactly such a file.
- In Rust: The save is atomic, and a file that is not valid JSON is an error that names it and stays as it is.

#### A time limit of more than 24 days stops the run at once
- Where: src/core/session/budget.ts:62
- Cause: `setTimeout` takes at most 2147483647 ms. A longer limit, which the settings accept, becomes 1 ms, and the run ends with "time limit" before its first request.
- In Rust: The timer takes any limit.

#### Large open models are led like small ones
- Where: src/core/session/model-profile.ts:41
- Cause: The sizes of small models are looked for anywhere in the name, so `3b` is found in `devstral-2-123b` and `8b` in `jamba-398b`. Such a model gets the prompts and tools for models of a few billion parameters.
- In Rust: A size counts only as a whole number. 13 and 27 billion, which were found as `3b` and `7b`, are sizes of their own.

#### The end of a background job can fill the whole context
- Where: src/core/session/jobs.ts:20
- Cause: the notice carries the last 12 lines of the log, however long they are. A progress bar or a packed file is one line, so 800 KB of output take 130,000 tokens and start a compaction.
- In Rust: `notice_text` shortens the lines in their middle to 8 KB. The tool named in the notice still gives the whole log.

### session-host

#### A long message or tool result with a quoted key is never saved, and its run fails
- Where: src/app/session-storage.ts:91, src/app/session-logs.ts:102
- Cause: keys are masked in the JSON text of the event. Above 1,000,000 characters the text is no longer parsed first, so the patterns run over the raw JSON: `say "token=abc"` loses the backslash before the closing quote and `JSON.parse` throws.
- In Rust: every text inside the event is masked on its own, at any size.

#### An event is missing from a chat after the chat list could not be written once
- Where: src/app/session-logs.ts:91
- Cause: the failed write of the index is thrown by the next `persist` before that one appends its own event, so the event never reaches the journal.
- In Rust: the event is written first, and the failure of the index is reported after it.

#### More tasks run at once than `sessions.maxConcurrent` allows
- Where: src/app/session-pool.ts:347
- Cause: only sessions that are already busy count. Runs that start at the same time, or while another one is still being prepared, all see a free place.
- In Rust: a run reserves its place before it is prepared, and starting runs count each other.

#### No new chat can be started until the project is opened again
- Where: src/app/session-pool.ts:418
- Cause: the promise of the handle for a new chat is kept also when it failed, so every later run without a session gets the same error.
- In Rust: only a handle that was made is kept, and one that was closed or already belongs to a session is not used again.

#### A new chat runs with the model or settings from before the last change
- Where: src/app/session-pool.ts:239, src/app/session-pool.ts:445
- Cause: `update` skips the prepared handle of a new chat once another chat came to the front, because `#all` knows only the registered sessions and the focused one.
- In Rust: the prepared handle gets every change.

#### A run goes on in a project that was closed while the run was being prepared
- Where: src/app/session-pool.ts:278
- Cause: `dispose` ends the handles it knows. A handle that is still being made arrives later, gets the run and is never stopped.
- In Rust: a handle that arrives after the end is disposed at once and its command fails.

#### Part of a key shows up in the live stream
- Where: src/app/event-journal.ts:116
- Cause: the end of a run in the conversation also flushes the unfinished words of its Worker and subagents, which go on writing. A key that was split at that moment leaves in two halves that no pattern recognizes.
- In Rust: the end of a run flushes only its own streams.

#### Export says that the chat does not exist when the state is kept elsewhere
- Where: src/app/session-export.ts:41
- Cause: the folder is always looked up as `<project>/.flecten`, while the sessions live under `FLECTEN_STATE_DIR` when it is set.
- In Rust: the export uses the same state folder as the sessions.

#### Deleted chats stay on the disk for ever when the state is kept elsewhere
- Where: src/app/session-history.ts:34
- Cause: the trash that expires is looked for in `<project>/.flecten/trash`, while deleted chats go to the trash of `FLECTEN_STATE_DIR`.
- In Rust: the trash of the state folder is emptied.

#### One damaged list of a line hides every chat of the project and blocks every tool call
- Where: src/app/line-origin.ts:15
- Cause: a `lines.json` or `tasks.json` that cannot be read throws. The chat list and the permission check of each tool call both read them.
- In Rust: a damaged list or row is skipped, and the other lines still count.

#### One old chat that cannot be moved to the trash hides the whole chat list
- Where: src/app/session-history.ts:108
- Cause: the list and the search wait for the retention first and fail with its error, and the retention stops at the first chat it cannot archive.
- In Rust: the retention goes on with the other chats, and the list is shown in any case.

### conversation

#### After a very long message the Worker cannot be started
- Where: src/app/conversation-acceptance.ts:72
- Cause: When the Talker gives only a task, the last message of the user goes into the assignment whole, as a constraint. The schema allows 8,000 characters for a constraint and 64,000 for the assignment, so it refuses a longer message and every such `start` fails until the user writes something shorter.
- In Rust: The quote is cut to both limits.

#### Work that was cut off breaks the next request of the Talker
- Where: src/app/worker-execution.ts:113
- Cause: When the Worker runs out of turns or budget, a notice and an answer are put at the end of the history of the Talker, also while he is in the middle of a turn. They then stand between a tool call and its result, and the provider refuses the request.
- In Rust: A Talker at work takes the notice between two of his turns, like any other. The pair goes only into the history of an idle Talker.

#### One failed change of settings blocks a chat of one agent for good
- Where: src/app/session-restore.ts:127
- Cause: `update` keeps the promise that makes the new prompt, and a run waits for it. When the prompt cannot be made, for example because the mark of a moved chat is damaged, every later message fails with that old error.
- In Rust: The failure is told once, as an error of the chat. The last prompt that could be made stays in force and messages go through.

#### A long task keeps the output of every tool in memory
- Where: src/app/conversation-acceptance.ts:103
- Cause: Each result is kept under two ids, the raw one and the one the Talker sees, but only one entry is dropped when there are more than 2,048. The map grows by one with every call, and each entry holds the whole output.
- In Rust: The limit counts results, and a dropped one loses both ids.

#### What a stopped Worker had ready is lost
- Where: src/app/worker-recovery.ts:83
- Cause: The report of a finished page is read again with the strict schema of the command. The `context` tool itself also takes a command without `op` or with nulls in it, as models send them. Such a report was accepted by the tool, but it is missing from the state for recovery and from the answer about the stopped work.
- In Rust: The report is read the way the tool reads it.

#### Twin seems to give up right after he sent work back
- Where: src/app/session-twin.ts:365
- Cause: The final look stays open until the run that its own correction starts is over. The end of that run begins the next final look, which ends the one still open, so "cancelled" appears after "revise". While the run goes on, Twin does not look at its steps either.
- In Rust: The look ends before the correction is sent.

#### An assignment stays "running" with nobody at work
- Where: src/app/worker-execution.ts:143
- Cause: `steer` checks that the Worker is busy, then reads the attachments, then opens the assignment again. When the Worker ends in between, the result he has just delivered is no longer accepted, and the message only waits in the queue of an idle session.
- In Rust: The check is made again when the attachments are ready, and the Talker learns that he has to start a task.

#### The result of the Worker is not told until the user writes again
- Where: src/app/worker-notices.ts:97
- Cause: The Talker is woken by a timer that gives up when he is busy, because the end of his run looks again. A Talker who compacts his history after a run is busy too, and the end of that looks at nothing. A result that comes in this moment waits for the next message of the user.
- In Rust: The chat looks again when the Talker is at rest, not only when his run is over.

#### A message that waits for the user's chat goes to the Worker as well after a restart
- Where: src/app/conversation.ts:309
- Cause: The queue of the Worker is put into his options only when he has one of his own. Without it he keeps the queue of the options he is made from, which is the restored queue of the Talker. A message left in the queue when the app closed is then held twice, and the Worker counts it as his.
- In Rust: The Worker gets his own queue or none.

#### The last progress of a headless run says it was stopped
- Where: src/app/single-session.ts dispose, src/app/session-twin.ts:320
- Cause: the process ends the chat before the final look has answered, and a look that is cut off settles the task as stopped. The run itself finished.
- In Rust: a run without a final look ends as "unverified", as in the window.

### store

#### The memory of a project stops taking changes for good
- Where: src/store/memory-mutations.ts:130, src/core/memory/schema.ts:95
- Cause: every change appends the replaced version to the history and nothing ever removes one, but the file is refused above 5000 of them, above 5000 records with the forgotten ones, and above 32 MiB. From then on every save and every forget fails with "Memory storage boundary exceeded".
- In Rust: the oldest replaced versions go when a limit is reached, and the oldest forgotten records go before a live one is refused.

#### An old memory file with an entry that starts with 300 blank characters is refused whole
- Where: src/store/memory.ts:63
- Cause: the summary is the first 300 characters of the text, and a blank summary fails the schema of the whole file.
- In Rust: such an entry gets its first 300 characters after the blanks.

#### Messages vanish from a chat after an older version had it open
- Where: src/store/events/envelope.ts:198
- Cause: the next event number is taken from the lines this version can read. When the last lines have an event type it does not know, their numbers are given out again, and the replay skips the new events as repetitions.
- In Rust: the numbers of lines that cannot be read count too.

#### A copy of a chat loses what a newer version wrote
- Where: src/store/events/envelope.ts:101, src/store/events/index.ts:290
- Cause: an event type that this version does not know counts as a damaged line, and the copy is made from the readable lines only.
- In Rust: unknown events are kept in the journal and in its copy, and are only left out of what is shown.

#### A deleted chat stays in the list
- Where: src/store/events/index.ts:267
- Cause: when moving the scratch files to the trash fails, the function ends before it writes the list, although the chat itself is already in the trash.
- In Rust: the list is written first and the error is reported after it.

#### A copy of a chat that failed appears in the list half finished
- Where: src/store/events/index.ts:307
- Cause: when copying the logs or the pages fails, as on a full disk, the new folder with its journal stays, and the next listing finds it.
- In Rust: a failed copy removes its folders.

#### A second window opened at the same moment fails with "Storage migration is already running"
- Where: src/store/storage-migration/lock.ts:51
- Cause: looking at a shared folder takes the same lock as a migration, and a lock that is held is an error at once.
- In Rust: it waits up to five seconds for the lock.

#### A migration that was interrupted in a container never goes on
- Where: src/store/storage-migration/lock.ts:13
- Cause: the holder of a lock is known by its pid only. After a restart of the container the new process has the same pid and takes the old lock for a live one, which is itself.
- In Rust: a lock with the pid of this process counts only when this process took it.

#### A leftover lock file blocks the migration although no window is open
- Where: src/store/storage-migration/active-core.ts:25
- Cause: the pid in `sidecar.lock` may belong to another program by now, or to this process. The start time that the file also has is not compared.
- In Rust: the start time is compared, and the pid of this process is not taken for another core.

#### A migration interrupted while it restores its merged copy ends with a damaged store
- Where: src/store/storage-migration/index.ts:201
- Cause: the merged folder is made again only when it is missing. One that an interruption left half made is published unchecked; the check after that fails, and it fails on every later start too.
- In Rust: a folder that this run did not make is compared first, and made again from the saved copies when it is not whole.

#### A message with a rare line separator disappears from the chat
- Where: src/store/events/envelope.ts:155, src/store/pages.ts:57
- Cause: `readline` also ends a line at U+2028 and U+2029, which text copied from a web page or a PDF can hold and which JSON writes unescaped. The journal line falls into two damaged halves, so the message is missing from the chat and from its copies. In pages only the line numbers shift.
- In Rust: a line ends at the line feed only.

#### A project with both the old and the new store folder never finishes its migration
- Where: src/store/storage-migration/fs.ts:221, src/store/storage-migration/merge.ts:99
- Cause: two lists of files are compared as JSON text, and the entry of the merged session index has its keys in another order than the entry read back from the disk. Equal lists count as different, and every start fails with "Merged storage verification failed".
- In Rust: the values are compared.

#### A title or an old memory entry ends in a broken character
- Where: src/store/events/index.ts:199, src/store/events/index.ts:224, src/store/events/index.ts:349, src/store/events/session-scan.ts:21, src/store/events/session-scan.ts:95, src/store/memory.ts:63
- Cause: the text is cut at a fixed number of UTF-16 units, which can fall inside an emoji and leaves half of it.
- In Rust: the cut is made before such a character.

#### A migration cannot finish on a network disk (issue 22)
- Where: src/store/storage-migration/state.ts:135
- Cause: SMB shares and some other disks refuse the link with the former folder name, and the refusal failed the whole migration.
- In Rust: the migration finishes without the link, and makes it later when the disk allows it.

#### On Windows two store folders with chats are never merged
- Where: src/store/storage-migration/merge.ts:101
- Cause: the merged list of chats is expected to have the file mode 0600, but Windows reports 0666 for every file that can be written, so the last check always fails.
- In Rust: the check expects the mode that the system reports.

### loop

#### A message to a subagent is accepted during its last answer and never read
- Where: src/core/loop/loop.ts:413, src/core/loop/loop.ts:316
- Cause: Only an answer without a completion signal looks into the mailbox before the end (line 468). Subagents usually end with `done` or `<summary>`, and those return at once. The sender was told that the message is on its way.
- In Rust: Every end of a subagent closes the mailbox as its last step. A message that waits there gets a turn first and the goal is open again. That turn also ends with `turn.finished` and the reason `steer`, which line 468 leaves out.

#### After a new message the reviewer of permissions still judges a Worker by the old request
- Where: src/core/loop/loop.ts:84, src/core/loop/turn.ts:322
- Cause: `takeSteering` deletes `userSource` from the options, but for a Worker with pages the tools run with a copy that was made before the first turn.
- In Rust: The execution takes the words of the user from the options after every message.

#### The critic passes work that consists of new files
- Where: src/core/loop/diff-critic.ts:90
- Cause: `git diff` compares with the index, so files that are not tracked and changes that are staged are missing. With an empty diff the critic is skipped as passed.
- In Rust: The diff is taken against `HEAD`, and new files that the run wrote are added to it.

#### A slow check of the project is reported to the model as a failure
- Where: src/core/loop/diff-critic.ts:54, src/core/loop/completion-verify.ts:140
- Cause: After 45 seconds, or when the user stops the run, the shell is killed and its missing exit code counts as failed: "failed with exit code null". The processes the shell started go on, and the command runs past the sandbox and the permissions of the chat.
- In Rust: The check goes through the `bash` tool of the session with its sandbox and permissions. A check that did not finish says nothing.

#### An old check counts for changes made after it
- Where: src/core/loop/completion-verify.ts:151
- Cause: `lastCheckPassed` stays true when a file changes after the check. Without a check command a small change after a green test run is never reviewed.
- In Rust: A check counts as passed only when nothing changed after it.

#### The tokens of the critic are missing from the usage of the chat
- Where: src/core/loop/diff-critic.ts:208
- Cause: Only the text of the answer is read, its receipt is dropped. The cost and the budget of the chat do not know about the request.
- In Rust: The receipt becomes a `usage` event with the purpose `small_tasks`, and a missing one `usage.unavailable`.

#### The turn meter tells the model that its context is full
- Where: src/core/loop/loop.ts:238, src/core/loop/completion-verify.ts:67
- Cause: The meter divides the input of all requests of the run by the context window. After five requests of 40k tokens it says 200k.
- In Rust: The meter shows the size of the last request.

#### An answer cut by the output limit loses a part of what its finished calls did
- Where: src/core/loop/truncated-calls.ts:35
- Cause: The finished calls run on a path of their own. Images they read are not shown to the model, a changed checklist does not reach the goal, edits are unknown to the check at the end, `context` operations are not carried out and the results have no time.
- In Rust: They go through the same steps as any other batch. A `done` among them does not end the run, because more was to come.

#### A reopened chat has the same memories twice
- Where: src/core/loop/stream.ts:143, src/core/loop/stream.ts:385
- Cause: A failed request takes its memories out of the history again, but the event that recorded them stays in the journal. The next attempt records them once more.
- In Rust: The attempts of one answer share what was announced, so the same memories are recorded once.

#### The first tool call after an empty `<summary>` ends the run with an empty report
- Where: src/core/loop/loop.ts:178, src/core/loop/loop.ts:396
- Cause: The empty summary sets `done` and marks the goal as met. The model is then asked for an answer, but both stay set, and line 316 takes them for the result of the next batch.
- In Rust: A report belongs to its turn, and asking again opens the goal.

#### A goal counts as reached while the critic sends the work back
- Where: src/core/loop/loop.ts:414, src/core/loop/loop.ts:318
- Cause: The goal was marked as met before the review. After "critic_repair" any text of the model ends the run as a success, also "I could not fix it".
- In Rust: Work that is sent back opens the goal again.

#### Parts of an answer stay in English, or lose their formatting, when the chat is translated
- Where: src/translation/document.ts:74, src/translation/document.ts:120, src/translation/document.ts:178
- Cause: A block of HTML inside a list item or a quote is skipped, because its parent is treated as a paragraph with inline HTML. In a quote the `>` of the next line goes to the translator as text. While the answer is written, a paragraph with bold text or code that is not closed yet is cut at a sentence, and each half is translated without its other mark.
- In Rust: Only paragraphs look for inline HTML, lines are cut after the marks of a quote, and a paragraph is not cut behind a mark that may still open something.

#### The context meter drops to almost nothing when a provider counts only the answer
- Where: src/core/loop/stream.ts:312
- Cause: A usage with `input: 0`, which some compatible servers send, still counts as the size of the request. A chat of 100k tokens shows the few tokens of its last answer until the next request.
- In Rust: Without a count of the input the estimate stays.

### events

#### Some JPEG pictures are never scaled down and take a wrong share of the context
- Where: src/core/media.ts:20
- Cause: the search for the picture size expected each marker right after the previous segment. The format allows extra 0xFF bytes before a marker, so a file with them had no size: it counted as 2048 tokens and was sent in full.
- In Rust: the extra bytes are skipped.

#### An emoji right after an inline image chip is stored as half a character
- Where: src/core/inline-images.ts:17
- Cause: the character beside the chip was cut as one UTF-16 unit, so the journal holds a lone surrogate, which other JSON readers refuse or replace.
- In Rust: the whole character is kept, and the half from an older journal still finds its chip.

#### A text that mentions `%PDF-` opens as a broken PDF (issue 29)
- Where: src/tools/read/formats.ts:237, src/app/file-preview.ts
- Cause: the mark is accepted anywhere in the first 1024 bytes, so notes or code about PDF files count as one.
- In Rust: away from the first byte the mark counts only when the name ends in `.pdf` or the bytes are not text. The preview and the read tool share the check.

### proto

#### A public provider address that starts like a private one is saved as plain HTTP, so the key travels unencrypted
- Where: shared/provider-url.ts:119
- Cause: local hosts were recognised by the text prefixes "10.", "192.168." and "172.", which names such as `10.example.com` also have.
- In Rust: only real IPv4 addresses count as private.

#### A file just under 1 MB is shown as "1024 KB"
- Where: shared/file-preview.ts:96
- Cause: the unit was chosen before rounding.
- In Rust: a value that would round to 1024 moves to the next unit.

### ports

#### A setting changed while a module installs or a provider is checked is lost
- Where: src/app/provider-ops.ts:158, src/app/provider-ops.ts:174, src/app/modules.ts:33, src/app/modules.ts:88
- Cause: these commands copy the settings, wait for the network or the disk, often for many seconds, and then save the whole copy. Everything the user changed meanwhile goes back to its old value.
- In Rust: `ConfigHost::commit` takes only a change, never whole settings. It gets the settings as they are at the moment of saving, so the slow work comes first and both changes are kept.

## Context, memory and prompts

### context

#### A trimmed prompt section can end with a broken character
- Where: src/context/prompt-budget.ts:232
- Cause: The section is cut at a UTF-16 index, which can split a surrogate pair.
- In Rust: The cut moves back to the start of the character.

#### All project instructions fail to load because of one bad import line
- Where: src/context/instructions.ts:164
- Cause: `canonicalPath` throws on errors other than "not found", for example `@AGENTS.md/x`.
- In Rust: A path that cannot be resolved is skipped.

#### A truncated instruction file ends with a replacement character
- Where: src/context/instructions.ts:127
- Cause: The byte budget can cut inside a multibyte character, which is then decoded as U+FFFD.
- In Rust: The split character is left out.

### agent-context

#### After `/compact` in an idle chat the agent does not get its files back and a repeated read says "unchanged"
- Where: src/core/session/compaction.ts:371
- Cause: The tool context of an idle compaction has no `reads`, so `clearShownRanges` and `recentPaths` do nothing. The text of the files is gone from the history, but the read tool still thinks it was shown.
- In Rust: `CompactionOptions` takes a whole `ToolContext`, where the read tracker is not optional.

#### The approved plan disappears from the summary while steps are still open
- Where: src/core/loop/carried-plan.ts:23
- Cause: `finished` looks at the last `todo` call alone. The tool keeps open steps that an update leaves out, so `[one: completed]` counts as a finished plan although step two is open.
- In Rust: The steps are followed through all `todo` calls since the approval.

#### A compaction with a focus in another language fails or waits for a second translation
- Where: src/core/loop/page-compact.ts:169
- Cause: `context.ts:254` translates the focus and passes the English text on, and it is translated again as if the user wrote it. The cache knows only the original, so this is one more request, and its failure ends the compaction.
- In Rust: The focus is translated once by whoever starts the summary.

#### A notice of the harness counts as words of the user after a compaction
- Where: src/core/loop/context-messages.ts:33
- Cause: When the kept end of the history is cut to fit, the user message is built again without `synthetic`, its time and its mode. The next compaction takes it for the start of a page. Its pictures are lost too: they are looked up by the message before the cut (line 17).
- In Rust: Only the text changes; the references to memory, modules and skills go, because their text may be cut.

#### A compaction that was stopped during the translation of its summary leaves no trace in the chat
- Where: src/core/loop/context.ts:477
- Cause: The history is replaced first. If `language.display` then fails, the row says cancelled and `context.compacted` is never sent, so the journal still has the long history.
- In Rust: The event is always sent; without a translation it shows the English text.

#### A saved full text belongs to another message
- Where: src/core/loop/microcompact.ts:231
- Cause: The file is named by the index of the message (`overflow-3.log`). Indexes repeat after a compaction, so a later text overwrites the one an older pointer names.
- In Rust: The name has a hash of the text.

#### A long tool output is cut without being saved
- Where: src/core/loop/microcompact.ts:136, 230, 312
- Cause: Any `[full output: ` in the text counts as a pointer to a saved file. Output that only quotes one, such as a search through logs, is cut and its rest is lost.
- In Rust: Only a line of its own with an absolute path counts.

#### A memory or a module cut out of a message is never sent again
- Where: src/core/loop/microcompact.ts:240
- Cause: The emergency cut keeps `memoryReferences`, `moduleReferences` and `skillReferences` of the message, so the harness still counts their text as shown. The other places that cut a tool result drop them (lines 148, 323).
- In Rust: Every cut drops the references.

### memory

#### A compaction report sent without `op` is run but then forgotten
- Where: src/core/pages/summary.ts:129
- Cause: The runtime accepts a `context` call without `op` as a compaction, but the page builders re-read the arguments with the schema that requires it. The report is lost and the model is asked to summarize again.
- In Rust: Every reader of the arguments uses the same parser.

#### A second memory outage goes unannounced
- Where: src/core/memory/runtime.ts:76
- Cause: The remembered failure is cleared only when no record was withdrawn, so after a recovery with withdrawals the same failure is treated as already reported.
- In Rust: It is cleared as soon as the records can be listed.

#### Part of a secret can show in the list of memory sources
- Where: src/core/memory/runtime.ts:177
- Cause: The quote is cut to 2400 characters before known secrets are masked, so a secret across the cut no longer matches.
- In Rust: The quote is masked first and then cut.

### prompt

#### An apostrophe inside a Cyrillic word leaves the raw summary tags in the reply
- Where: src/core/goal/completion.ts:28
- Cause: the word-character test is ASCII only, so the apostrophe opens a quote.
- In Rust: any letter or digit of any alphabet counts as a word character.

#### A server that asks to retry after a minute is retried after a second
- Where: src/core/goal/retry.ts:405
- Cause: server and network failures compute the backoff without the delay the provider named.
- In Rust: the named delay or reset time is used; one above the wait cap ends the run.

#### The prompt says the tree is clean when git status failed or timed out
- Where: src/core/git-context.ts:92
- Cause: a missing output is read as an empty list of changes.
- In Rust: the status lines are left out when git could not tell.

#### A skipped attachment names the wrong reason
- Where: src/core/attachments.ts:204
- Cause: empty, over the count limit and unsupported files share two messages.
- In Rust: each has its own reason.

#### The check command `bun test` runs Bun's runner instead of the project's test script
- Where: src/core/preflight.ts:178
- Cause: the script is ignored when Bun is the runner.
- In Rust: `bun run test`, unless the script itself is `bun test`.

#### Dot folders, absolute paths and paths that end a sentence are not preloaded
- Where: src/core/preflight.ts:137
- Cause: every leading dot and slash is stripped and the trailing full stop is kept.
- In Rust: only leading `./` and trailing dots are removed.

#### A link inside the workspace brings a file from outside into the model's context
- Where: src/core/preflight.ts:261
- Cause: the workspace check is lexical and reading follows links.
- In Rust: both paths are resolved before the check.

#### A file the rules forbid to read is sent to the model on the first turn
- Where: src/core/preflight.ts:324
- Cause: preloading asks no permission.
- In Rust: the caller passes the read rule and files it refuses are skipped.

#### A file shown only in part can be overwritten without being read
- Where: src/core/preflight.ts:344
- Cause: the whole file is recorded as read although the model saw 90 lines.
- In Rust: only files shown whole are recorded.

#### `$` sequences in the arguments of a slash command are changed
- Where: src/commands/custom.ts:158
- Cause: the arguments are used as a replacement pattern, and `$1` to `$9` are expanded inside the inserted `$ARGUMENTS`.
- In Rust: one pass over the template; what the user typed is inserted as it is.

#### A custom command with a dot, a space or a name that is not Latin is ignored (issue 26)
- Where: src/commands/custom.ts
- Cause: names had to be lower-case Latin letters, digits and dashes, and a file that did not fit was skipped without a word. A `$1` inside an argument was also filled in again.
- In Rust: letters of every language and dots are allowed, a space becomes a dash, `/Name` matches in any case, and arguments are filled in once.

### atlas

#### Editing a thread fails with "Unknown thread" after a blocker was archived
- Where: src/lines/ledger.ts:180
- Cause: the cycle check looks up every blocker, also ids of archived, handed-off or undone threads.
- In Rust: a missing id is an error only when the change names it for the first time.

#### Every turn of a line fails after a memory page was removed
- Where: src/lines/memory.ts:108
- Cause: the rejected system prompt promise stays cached.
- In Rust: only a built prompt is cached, and a missing page reads as empty.

#### Approving a skill fails with a raw ENOTEMPTY or EXDEV
- Where: src/lines/proposals.ts:36
- Cause: a bare rename over an existing folder or across devices.
- In Rust: an existing name is reported as such; another device gets a copy.

#### Renaming a page only by case is refused with "exists" on macOS and Windows
- Where: src/atlas/space.ts (move)
- Cause: the target exists because it is the source.
- In Rust: one file under two names counts as free.

#### A request fails as cancelled because another request timed out
- Where: src/atlas/space.ts (catalog)
- Cause: the shared cached scan carries the signal of its first caller.
- In Rust: the scan has no caller's signal; each caller waits under its own.

#### Atlas keeps showing removed pages when the system has no file watches left
- Where: src/atlas/space.ts (catalog), src/atlas/watch.ts
- Cause: the cached scan is dropped only by an event of the watcher, and a watcher that could not start gives none.
- In Rust: the cached scan is used only while the watch is alive; otherwise the folder is read again.

#### One odd file name hides the whole Atlas and its search
- Where: src/atlas/catalog.ts (scan)
- Cause: a name such as `a\b.md`, or a file removed between listing and stat, throws out of the scan.
- In Rust: such an entry is left out.

### skills

#### A skill's tool limit never applies when the background choice added it first
- Where: src/skills/tool.ts:239
- Cause: an explicit `skill({ name })` found the delivered entry with the same revision and answered "already active", keeping its empty list of allowed tools.
- In Rust: entries the harness added are marked `by_harness`; an explicit request never reuses them and activates the skill with its declared tools.

#### A large non-Latin skill resource cannot be opened
- Where: src/skills/resource.ts:28
- Cause: the cut at 256 KiB can split a UTF-8 character and the strict decoder throws.
- In Rust: an incomplete last character is left out before decoding.

## Models and providers

### provider-wire

#### A used-up Gemini quota is reported without its waiting time and its kind
- Where: src/providers/http.ts:67, src/providers/transport.ts:166
- Cause: The error body is cut to 2000 characters before it is parsed. A longer body is no longer JSON, so the retry delay, the kind of the limit, the provider code and a too long prompt are not recognized.
- In Rust: The whole body is read for facts and only the shown text is cut.

#### A stalled OpenAI-compatible answer ends the run instead of being tried again
- Where: src/providers/response.ts:56
- Cause: The error with the receipt takes its kind from `cause.kind`. A stall is a `TransportError`, which has a `reason` and no `kind`, so it becomes `bad_request`.
- In Rust: The kind follows from the step that failed, so a stall is a timeout and a lost connection is a network failure.

#### With a fallback configured, a prompt that is too long is reported as an invalid request
- Where: src/providers/failover.ts:172
- Cause: Anthropic and Gemini name the overflow only in a sentence. The HTTP layer recognizes it and sets the code, but failover looks only at status and body and calls it `invalid`.
- In Rust: The provider code decides first, and the failure stays a context overflow.

#### With a fallback configured, an outage of a few minutes ends the run
- Where: src/providers/failover.ts:333, src/providers/failover.ts:380
- Cause: After three failures every circuit is open. The next request skips all targets and fails with "provider failover exhausted every target without a result", which is not retryable, so the run stops retrying.
- In Rust: When every target rests, they are asked anyway, and the real failure is reported with its retry.

#### Too long prompts and invalid requests send the chat to the fallback model
- Where: src/providers/failover.ts:366
- Cause: Every failure counts for the circuit, also one that comes from the request. After three of them the main model is skipped for 30 seconds.
- In Rust: Overflows and invalid requests do not count against the target.

#### A long rate limit delays the fallback by 30 seconds
- Where: src/providers/failover.ts:372
- Cause: A limit that ends in an hour is still marked retryable. Failover waits for the longest allowed delay and then asks the same model, which is refused again.
- In Rust: A limit longer than 30 seconds moves the request to the next model at once.

#### Skills are picked without approval on a protected provider that has a fallback
- Where: src/providers/failover.ts:419, src/app/skill-scout.ts:212
- Cause: The protection of a provider with fallbacks is known only after its first request, and the skill scout checks it before that.
- In Rust: The failover provider gets the protection when it is made and always returns it.

#### Behind a proxy a short network failure is not retried
- Where: src/providers/transport.ts:322
- Cause: With a proxy configured every failed request is called "Proxy connection failed" and marked as final, also when the proxy worked and the provider dropped the connection.
- In Rust: Only a failure to connect blames the proxy. Everything else is a network failure that can be retried.

#### A good answer in JSON is shown as a provider error
- Where: src/providers/http.ts:199
- Cause: `error !== undefined` is also true for `"error": null`, which the Responses format has in every successful answer.
- In Rust: A null error is no error.

#### The reason of a provider is replaced by "provider returned a stream error"
- Where: src/providers/sse.ts:116
- Cause: `{"error": "text"}` is read as an object without a message.
- In Rust: The text is shown.

#### A wait of a few seconds is taken for no wait or for no known end
- Where: src/providers/rate-limit.ts:227
- Cause: `retry_after: "5"` in a body has no unit, so it is parsed as a date, which is in the past. `"30"` is no date at all.
- In Rust: A plain number is seconds.

#### A model whose quota ran out once stays blocked until the program restarts
- Where: src/providers/http.ts:126
- Cause: `model_quota_exhausted` without a reset time is remembered without an end.
- In Rust: After ten minutes the provider is asked again.

#### One more request goes into a limit that is already known
- Where: src/providers/rate-limit.ts:337
- Cause: An older limit of the model or its group is found first, also when it is over, and hides the limit of the provider.
- In Rust: Only limits that still hold are looked at.

#### A stopped answer is recorded as a broken one
- Where: src/providers/sse.ts:392
- Cause: After a stop the rest of the buffer is still given out as an event. It is half of a JSON text, so the receipt says `malformed_json`.
- In Rust: A stopped stream ends at once with the reason of the stop.

#### A Gemini key in the custom headers is not kept with the other secrets
- Where: src/providers/transport.ts:9
- Cause: `x-goog-api-key` is missing from the list of secret headers, so its value is not removed from texts by name.
- In Rust: The header is in the list.

#### An event is cut in two when an empty piece arrives inside a line end
- Where: src/providers/sse.ts:363
- Cause: After a piece that ends with CR the next one may start with the LF of the same line end. An empty piece between them uses up this mark, so the LF counts as an empty line and ends the event.
- In Rust: An empty piece changes nothing.

#### A refusal from the OpenAI endpoint of Google has no waiting time and no kind
- Where: src/providers/rate-limit.ts:166
- Cause: This endpoint puts the error body into a list, and only an object is read.
- In Rust: The first entry of a list is read like the body itself.

#### An empty limit header counts as a used-up limit
- Where: src/providers/rate-limit.ts:84
- Cause: `Number("")` is 0, so `x-ratelimit-remaining-requests` without a value reads as nothing left, and the next request is held back.
- In Rust: An empty value is no number.

#### An error the provider will not take back is sent up to 27 times (issue 27)
- Where: src/providers/sse.ts:114, src/providers/http.ts:144
- Cause: an error inside a 200 answer with a code the core does not know, such as `model_error`, counted as passing, and an exhausted quota as a rate limit to wait for.
- In Rust: an unknown code ends the run at once with the text of the provider. An exhausted quota does too, unless the provider says when it resets. Overloads and server errors are still asked again for about two minutes, as before.

### provider-protocols

#### A tool loses its parameter named `format`
- Where: src/providers/schema.ts:213
- Cause: The keyword `format` is removed at every depth, also inside `properties`, where the keys are names of parameters. The name can still stand in `required`.
- In Rust: Names of parameters are never read as keywords.

#### A tool loses its parameter named `definitions`
- Where: src/providers/schema.ts:191
- Cause: `definitions`, `$defs`, `$id`, `$schema`, `$comment` and `$ref` are dropped inside `properties` too, for every protocol.
- In Rust: Names of parameters are never read as keywords.

#### A good answer fails with a provider error
- Where: src/providers/chat-stream.ts:172
- Cause: `"error": null` in a chunk counts as an error, because only a missing field is accepted.
- In Rust: `null` is no error.

#### A Claude answer that reaches the output limit inside a call fails instead of continuing
- Where: src/providers/anthropic.ts:311
- Cause: The arguments are parsed at `content_block_stop`, before `stop_reason: "max_tokens"` arrives, and half of a JSON text is an error.
- In Rust: Arguments are parsed at the end of the answer. The cut call is left out and the turn ends as `max_tokens`.

#### A Claude call with broken arguments disappears and the turn ends as if a tool had run
- Where: src/providers/anthropic.ts:348
- Cause: When the block of a call has no stop event, a parse error skips the call silently, and the stop reason stays `tool_use`.
- In Rust: The answer fails with `incomplete_tool_arguments`, as for every other broken call.

#### A Claude answer cut by the context window counts as finished
- Where: src/providers/anthropic.ts:69
- Cause: `stop_reason: "model_context_window_exceeded"` is not known and becomes `end` or `tool_use`.
- In Rust: It ends as `max_tokens`.

#### A beta header from the settings is lost
- Where: src/providers/anthropic.ts:146
- Cause: The earlier value is looked up as `anthropic-beta` in a plain object, so a setting written `Anthropic-Beta` is not merged with the betas of the request.
- In Rust: Header names have no case.

#### A header of a model variant is sent together with the one it replaces
- Where: src/providers/compat.ts:62
- Cause: The headers of the provider, the model and the variant are merged by exact spelling. `x-shared` and `X-Shared` both stay and go out joined as `model, variant`.
- In Rust: The later one wins, whatever its case.

#### A Responses answer that reaches the output limit inside a call fails or runs half of it
- Where: src/providers/openai-responses.ts:320
- Cause: An item with `status: "incomplete"` counts as done. A function call with half of its arguments is an error, and a custom call runs with half of its text.
- In Rust: Such an item is not done. It is left out, also from what the next request sends back, and the turn ends as `max_tokens`.

#### Reasoning from OpenRouter is damaged on its way back
- Where: src/providers/chat-stream.ts:37
- Cause: Pieces are merged by their place in a list that takes `index` as the place. A gap leaves holes, and an encrypted piece with the index of a text overwrites the type of the text.
- In Rust: Pieces are merged by index and type, everything else is added at the end.

#### A Gemini answer breaks on an empty frame
- Where: src/providers/gemini.ts:316
- Cause: A frame with `null` is valid JSON, and reading its fields throws.
- In Rust: Frames that are no objects are skipped.

#### Claude 3.5 and 3.7 refuse a request with tools that are loaded later
- Where: src/providers/anthropic-deferred.ts:11
- Cause: In `claude-3-5-sonnet-20241022` the date after the family is read as major version 20241022, so the model seems new enough for `defer_loading`.
- In Rust: A date is never a version, and the version before the family is used.

#### Qwen3 on Alibaba ignores the chosen thinking level
- Where: src/providers/thinking.ts:50
- Cause: In `qwen3-235b` the size is read as version 3.235, which is above 3.8, so the level goes out as `reasoning_effort` and not as `thinking_budget`.
- In Rust: A number followed by `b` is a size.

#### An example or a default value of a tool parameter loses some of its keys
- Where: src/providers/schema.ts:190, src/providers/schema.ts:213
- Cause: The cleaning of a schema goes into `default`, `examples`, `enum` and `const` too. Keys such as `format`, `definitions` or `$ref` in a value are taken for keywords of the schema.
- In Rust: These values are data and stay as they are.

#### A version header from the settings is sent joined with the built-in one
- Where: src/providers/anthropic.ts:104
- Cause: The headers are merged by exact spelling. A setting written `Anthropic-Version: 2024-01-01` goes out as `2023-06-01, 2024-01-01`.
- In Rust: The setting replaces the built-in header, whatever its case.

#### A Responses call without an id goes back to the model twice
- Where: src/providers/openai-responses.ts:455
- Cause: Only items with a `call_id` count as recorded. A call without one stays in the output and is added once more with the id it was given, so the first copy never gets an answer.
- In Rust: The call goes back once, with the id it was given.

### provider-runtime

#### A huge picture hidden in a tiny PNG can exhaust memory
- Where: src/providers/image-codec.ts:108
- Cause: only the header dimensions are capped; the compressed data is inflated without a limit.
- In Rust: the decoder of the `image` crate reads no more than the declared picture and has an allocation limit.

#### Probing one provider can report "rate limit active" for another
- Where: src/providers/probe.ts:82
- Cause: every probe uses the provider id `probe`, so all of them share the reported limits.
- In Rust: `probe_model` takes the id of the probed provider and uses it.

#### A failed token renewal stops the chat although another account is healthy
- Where: src/providers/chatgpt/pool.ts:250
- Cause: the error of the renewal leaves `lease` before the other accounts are tried.
- In Rust: the account is passed over; the error is returned only when no account serves. `request` does the same.

#### A connection test says a model works while a fallback model answered
- Where: src/providers/provider-test.ts:56, src/providers/probe.ts:33
- Cause: the temporary settings leave failover on, so `failoverModels` of the provider answer for the tested model.
- In Rust: the temporary settings turn failover off.

### provider-catalog

#### Automatic discovery never finds routes that reject an empty request
- Where: src/providers/discovery-auto.ts:93
- Cause: the probe used a fetch that throws on non-2xx, so a live route answering 400 or 422 to `{}` counted as dead.
- In Rust: probes read the status; only 401, 403, 404, 405 and 501 mean dead.

#### A wrong API key shows a generic discovery error without its status
- Where: src/providers/discovery.ts:99
- Cause: the thrown HTTP error was caught as status 0.
- In Rust: refusals are answers with a status, so 401 stays a transport error with status 401.

#### After one failed catalog refresh the old catalog counts as fresh for 12 hours
- Where: src/providers/catalog-source.ts:159
- Cause: the disk cache used as a fallback was memoised with the time of the failed fetch.
- In Rust: it is kept for five minutes, then the fetch is tried again.

#### The first catalog status says "stale" right after the catalog was fetched
- Where: src/providers/catalog.ts:353
- Cause: the cache file time was read before the load that writes it.
- In Rust: it is read after loading.

#### Models with a variable price (such as openrouter/auto) are missing from discovery
- Where: src/providers/discovery-models.ts:81
- Cause: a price of -1 became a negative cost, which fails validation and drops the whole model.
- In Rust: a negative price means no price; the model stays.

#### The first start of the day waits for the model catalog
- Where: src/providers/catalog-source.ts
- Cause: a catalog older than twelve hours is fetched again before the first answer, seven megabytes, or a wait of up to 20 seconds without a network. A current one is read whole on every start to learn about one model.
- In Rust: what the catalogs said about a model is kept in `.flecten/cache/models-found.json` until they change. A known model starts at once and an old catalog is fetched in the background.

### config

#### An environment override is written into the settings file and the key store

- Where: src/config/load.ts:207
- Cause: `FLECTEN_MODEL`, `FLECTEN_BASE_URL`, `FLECTEN_API_KEY` and the like are written into the loaded settings, which any later save persists; `apiKeyEnv` is deleted.
- In Rust: the loaded settings remember what the environment replaced, and saving puts the file's values back.

#### A partial override of a built-in provider loses its behaviour settings

- Where: src/config/load.ts:64
- Cause: the schema fills defaults into the user's entry before it is laid over the built-in one, so `thinkingParam` and `reasoningReplay` become `auto`.
- In Rust: the raw entry is laid over the built-in one before defaults apply.

#### A damaged secrets.json loses every stored key on the next save

- Where: src/config/secrets.ts:283
- Cause: a file that cannot be read or parsed reads as empty and is then overwritten, or removed on the keychain path.
- In Rust: only a missing file is empty; a save refuses the damaged file and leaves it.

#### Two processes can lose each other's settings changes

- Where: src/config/secrets.ts:135
- Cause: after 10 s the lock of a live holder is deleted and the work runs unlocked; removing a stale lock also races.
- In Rust: `fl_base::fs::FileLock` keeps the lock alive and reports `file_locked` instead of running unlocked.

#### Keys that the app does not know disappear from the settings file on save

- Where: src/config/load.ts:283
- Cause: the schema strips unknown nested keys and the parsed result is what gets written.
- In Rust: unknown keys of the existing file are carried into the new one.

#### A settings file broken by hand while the app runs is overwritten

- Where: src/config/load.ts:288
- Cause: saving writes without reading the current file.
- In Rust: a file that does not parse or validate stops the save with the same message as loading.

#### On macOS a key of several lines comes back as hexadecimal digits
- Where: src/config/secrets.ts
- Cause: `security find-generic-password -w` prints a value with a line break or a letter that is not ASCII as bare digits, and the two forms look the same. The private key of a GitHub App has many lines, so Lines could never sign in to GitHub on a Mac.
- In Rust: the value is read from the form that marks digits with `0x`.

### app-config

#### Settings saved while a model probe or a model refresh of a provider runs are reverted
- Where: src/app/provider-ops.ts:157-233
- Cause: probe and actualize committed a copy of the whole config taken before the network calls.
- In Rust: the commit closure changes only the probed provider of the config in force at the moment of saving; a provider that was removed or moved meanwhile is left alone.

#### Model and variant headers reach the UI in the provider list
- Where: src/app/provider-state.ts:119-133
- Cause: `providerView` copied the models without masking their headers.
- In Rust: `provider_view` masks them like the settings view does.

#### Deleting or moving a hook makes saving settings fail for the other hooks
- Where: src/app/provider-secrets.ts:231-247
- Cause: saved hooks were matched to edited ones by their place in the list.
- In Rust: matched by type, address and command, preferring the same place.

#### Turning catalog auto refresh on in settings does nothing until a restart
- Where: src/app/provider-auto-refresh.ts:160-178
- Cause: the catalog timer was created only when the setting was on at start.
- In Rust: the timer always runs and reads the setting at each tick.

#### Closing the app waits for a slow model catalog or provider
- Where: src/app/provider-auto-refresh.ts:202
- Cause: the end of the core waits until the requests of the refresh have come back.
- In Rust: the end cancels the requests. A change of the settings that has begun is still finished.

## Subagents, plans and the agent's own tools

### agent-services

#### A failed isolated subagent leaves its worktree and branch behind
- Where: src/app/subagent-child.ts:338
- Cause: `isolation.finish()` runs only when the child run resolves; a rejected prompt build or run skips it.
- In Rust: the sandbox is finished after the run whether it succeeded or failed.

#### A chat title or command explanation ends with half an emoji
- Where: src/app/small-tasks.ts:84
- Cause: the reply is cut at 72 or 80 UTF-16 units, which can fall inside an emoji, so the title ends with a broken character.
- In Rust: the cut moves back to the whole character before it.

### agent-tools

#### A chat switches to a more expensive model on a confirmation another chat was shown
- Where: src/app/agent/chat.ts:35
- Cause: the pending confirmation of `chat_change_model` is keyed by the arguments only; without `chatId` two chats share the key.
- In Rust: the offer keeps the chat that asked, and only that chat can use it.

#### Stored data is deleted on numbers another chat was shown
- Where: src/app/agent/storage.ts:71
- Cause: the pending cleanup is keyed by kind and age, shared by every chat, so the second call of another chat runs the first chat's plan.
- In Rust: the plan keeps the chat it was listed for; another chat gets its own listing first.

#### A search excerpt misses the match or shows part of a secret when the message holds one
- Where: src/app/agent/chat/history.ts:59
- Cause: the position of the match is found in the raw text and used to cut the redacted text, which has other offsets.
- In Rust: the text is redacted first, then searched and cut.

### delegation

#### The end of a long-running subagent is lost when many later ones have finished
- Where: src/core/subagents/tasks.ts:319
- Cause: Finished subagents are pruned in the order they were created. One that started before the last 32 finished ones is forgotten in the same step that announces its end, and its notice goes with it, so the parent never hears of its result and `task` calls it unknown.
- In Rust: They are pruned in the order they ended, and one whose end the parent has not heard of yet stays.

### orchestration

#### A schedule that starts new chats fills the history with empty chats while too many chats work
- Where: src/app/schedule/service.ts:244
- Cause: every tick takes a new id and writes the model down for it before the run is refused at the task limit, so each second leaves one empty chat.
- In Rust: the id and the chosen model stay with the entry until its run starts.

#### All schedules or led chats are gone after a read error
- Where: src/app/schedule/store.ts:36, src/app/chats/links.ts:60
- Cause: any error but a missing file renames the file to `.invalid-<id>` and starts empty, also when the file is fine and could not be read for a moment.
- In Rust: only a file that does not parse is set aside; another error is returned and the next read tries again.

#### The list of schedules fails as a whole because of one cron expression edited by hand
- Where: src/app/schedule/edit.ts:16
- Cause: the file is accepted with any text as `cron`, and describing it throws for the whole list.
- In Rust: such an entry is shown with its raw expression and the others as usual.

#### The history of a line range names no commits when the range reaches the end of the file
- Where: src/app/agent/peers/history.ts:220
- Cause: the text after the last newline counts as a line, git refuses to blame it, and the error is swallowed.
- In Rust: a file has as many lines as git counts.

#### On Windows the history of a long range names no commits
- Where: src/app/agent/peers/edits.ts:181
- Cause: each line gets its own `-L`, which overflows the command line, and the error is swallowed.
- In Rust: neighbouring lines go as one range.

### tools-session

#### A tool that ran is reported as failed when its log cannot be written

- Where: src/tools/registry.ts:364 (`writeToolLog`), src/tools/logs.ts:35
- Cause: a failed `mkdir` or write of the full output throws out of `ToolRegistry.run`, so on a full disk the result of a finished, possibly mutating, call is lost.
- In Rust: the result stands with its excerpt; a truncated one says that the full output could not be saved.

#### `generate_image` saves `pics\` as `pics.png` instead of putting a file into the folder

- Where: src/tools/image/files.ts:39
- Cause: only a trailing `/` marks a folder.
- In Rust: a trailing `\` counts too.

#### `ask` is refused when a model sends `null` for an optional answer setting

- Where: src/tools/ask/schema.ts:73, :74
- Cause: `isMultiSelect: null` and `isOther: null` pass through `??` as `null`, which is not `undefined`, so the schema gets `multiple: null` and refuses the whole question.
- In Rust: `null` counts as not given.

### diagnostics

#### Errors that were already in a file are reported as new after its first edit
- Where: src/tools/diagnostics/service.ts:214
- Cause: the first answer of `tsserver` or the language server is compared with the result of the syntax-only check.
- In Rust: the text from before the write goes to the server in the background and is the baseline; without one the first answer only becomes the baseline.

#### A Python syntax check runs code of the project
- Where: src/tools/diagnostics/checkers.ts:133
- Cause: `python -c` puts the working folder on `sys.path`, so a `json.py` or `ast.py` of the project is imported.
- In Rust: Python runs with `-I`.

#### Cancelling two runs turns TypeScript diagnostics off for the session
- Where: src/tools/diagnostics/tsserver.ts:203, src/tools/diagnostics/lsp.ts:205
- Cause: an abort counts as a failure of the server and restarts it.
- In Rust: an abort is neither counted nor a reason to restart.

#### A language server request can resolve with nothing and the server never gets an answer
- Where: src/tools/diagnostics/lsp.ts:363
- Cause: a request of the server has an `id`, so it is taken for a response.
- In Rust: a message with a `method` and an `id` is answered as a request.

#### No diagnostics on Windows with pyright
- Where: src/tools/diagnostics/lsp.ts:377
- Cause: waiters are keyed by the exact URI text, and servers encode URIs differently.
- In Rust: the published URI is compared as a file path.

#### `lsp` gives empty or wrong results for a file over 512 KB
- Where: src/tools/diagnostics/service.ts:181
- Cause: an empty text is sent as the document.
- In Rust: the call fails and says that the file is too large.

#### A language server stays running after its session closed
- Where: src/tools/diagnostics/service.ts:267
- Cause: a background check in flight during `dispose` starts a new server.
- In Rust: no server is handed out once the service is closed, and `dispose` waits for the background checks.

#### TSX and JSX files show false errors with `typescript-language-server`
- Where: src/tools/diagnostics/lsp.ts:36, src/tools/diagnostics/service.ts:308
- Cause: `.tsx` is opened as `typescript` and `.jsx` as `javascript`, and one client keeps the language id of its first file.
- In Rust: each document is opened with its own id, `typescriptreact` and `javascriptreact` included.

#### `lsp` diagnostics stay the same after the cause was fixed in another file
- Where: src/tools/diagnostics/service.ts:281
- Cause: server results are cached by the text of the file alone.
- In Rust: only the local syntax check is cached.

## Lines, GitHub and git

### lines

#### A queued task disappears for the line that got it by hand-off
- Where: src/lines/hand-off.ts:50
- Cause: the task moves to the other line, its entry in queue.json does not. The old line starts it without knowing it, the new one shows it as queued forever.
- In Rust: the queue entries move with the tasks and both queues are saved.

#### A watch hangs although its check has a time limit
- Where: src/lines/watches.ts:56
- Cause: the limit kills only the shell. What the shell started keeps the output open, so the run waits for it and the watch stays busy.
- In Rust: the limit ends the whole process group and the reading.

#### Watches are switched off right after a long pause
- Where: src/lines/runtime.ts:292
- Cause: resuming keeps the old date of the last report, so the next tick finds two weeks without news.
- In Rust: the two weeks count from the moment a watch is enabled again.

#### A new line starts with the journal of a deleted one
- Where: src/lines/runtime.ts:271
- Cause: deleting a line does not wait for its background runs. Their last save makes the folder again, and a line with the same name loads it.
- In Rust: the work of the line has ended before its folder is deleted.

#### A plugin never comes back after its module changed while it started
- Where: src/lines/plugins.ts:160
- Cause: the copy of the module is made outside the retried part, so its failure ends the plugin and makes stopping fail.
- In Rust: making the copy is part of each attempt.

#### The digest loses its messages when the turn fails
- Where: src/lines/line.ts:184
- Cause: the held messages are deleted before the turn that tells them.
- In Rust: they go back when the turn failed or was skipped.

#### The task list fails because of one deleted project folder
- Where: src/lines/tasks.ts:316
- Cause: the projects are read together and one error fails them all.
- In Rust: that project gets a line "Could not read <path>: ...". A project asked for by name is still an error.

#### Stopping a queued task removes another task
- Where: src/lines/queue.ts:33
- Cause: the row is removed by its index, and an index of -1 removes the last row. A thread that was closed or handed off makes the command fail before anything is saved.
- In Rust: rows are removed by their id, and a missing thread is passed over.

#### The person reads "Error: The daemon is not running." after Lines starts, although nothing failed
- Where: src/lines/queue.ts:45
- Cause: the start of queued tasks asks the daemon for its computers before it looks whether a task is queued at all.
- In Rust: without a queued task nothing is asked. With one the error is still shown.

### lines-github

#### A mention in a repository with a long name never wakes the line
- Where: src/lines/github/wake.ts:43
- Cause: the thread id made from owner, name and number can exceed the 80 characters a thread id may have, so saving the thread throws and the event is lost.
- In Rust: the id is cut to 80 characters and keeps the number.

#### A request made on GitHub is silently never answered after a short outage
- Where: src/lines/github/events.ts:26
- Cause: events are marked as seen, and the ETags and cursors of the poll advance, before the event is handled; a 502, a timeout or a rate limit in between drops it for good.
- In Rust: an event is marked as handled only when it succeeded or failed in a way that cannot pass; a feed keeps its ETag, cursor and label list until then.

#### Putting the flecten label on an issue starts the work twice
- Where: src/lines/github/github.ts:206
- Cause: the webhook keys the event by the time it arrived and the poll by the time of the label, so both wake the line.
- In Rust: the webhook reads the time of the label from the issue's events, so both make the same key.

#### A file path with .. reads another repository
- Where: src/lines/github/reports.ts:177
- Cause: the path is put into the request address as given and URL normalisation folds `..` away, leaving the checked repository.
- In Rust: a request path with `.` or `..` segments, a backslash or `#` is refused before it is sent.

#### A search returns results of repositories the line does not own
- Where: src/lines/github/read.ts:31
- Cause: the model's query may carry its own `repo:` qualifier, which GitHub adds to the one appended.
- In Rust: results outside the checked repository are dropped.

#### Comments stop arriving in a busy repository
- Where: src/lines/github/poll.ts:129
- Cause: each feed reads one page of 100; the rest is never read, and an unchanged first page answers 304 for good.
- In Rust: feeds follow up to ten pages and a full first page is not asked conditionally.

#### A deleted comment of the line is never written again
- Where: src/lines/github/comments.ts:86
- Cause: editing the deleted comment answers 404 and its id stays in the record, so every later reply fails.
- In Rust: a 404 forgets the id and the reply posts a new comment.

#### Replying on a thread fails after the line that first replied was removed
- Where: src/lines/github/comments.ts:28
- Cause: the record keeps the removed line's id and looking that line up throws while the comment is being built.
- In Rust: the replying line takes the record over, and a missing line leaves only its name out.

#### Files the person ignores globally are published in a pull request
- Where: src/lines/github/publish.ts:43
- Cause: `git add -A` runs against a scratch repository that does not see `core.excludesFile` or the project's `info/exclude`. Flecten ignores its own `.flecten` folder through `info/exclude`, so checkpoints and other state of a task are published too.
- In Rust: both are copied into the scratch repository's `info/exclude` first.

#### An event of GitHub that came shortly before a restart is handled a second time
- Where: src/lines/github/github.ts:84
- Cause: `fresh` marks the id in memory only. It reaches the disk when something else happens to be saved, so after a restart a delivery that GitHub repeats counts as new.
- In Rust: the state is saved after every delivery.

### git

#### A commit is reported as failed and the index shows staged reverts, although the commit exists
- Where: src/git/commit.ts:108
- Cause: every failed `git commit` restores the old index, also when a later hook failed or hung after HEAD had moved.
- In Rust: the index is restored only when HEAD did not move; otherwise the commit is returned.

#### Commit all fails with "pathspec did not match any file(s)"
- Where: src/git/commit.ts:104
- Cause: a file that was added and then removed is named for `commit --only`, but is neither in the index nor in HEAD.
- In Rust: only paths that are in the index or deleted from it are named.

#### Commit all fails with "does not have a commit checked out" when a file became a folder
- Where: src/git/commit.ts:104
- Cause: the deleted file is named for `commit --only` beside the files of the folder that took its place, and git reads the name of a folder as a submodule.
- In Rust: such a file is not named; the files of the folder delete it.

#### The line below a running commit shows the path of the index and lists of files
- Where: src/git/commit.ts:77
- Cause: the progress callback also hears `rev-parse` and `ls-files`, which run before the commit.
- In Rust: only `add` and `commit` are heard.

#### A push moves a local branch and reports the chat's branch as pushed
- Where: src/git/actions.ts:189
- Cause: an upstream on the remote `.` (tracking a local branch) is used as the push target.
- In Rust: such an upstream is ignored; the branch is pushed with `-u` to the selected remote.

#### After "new branch" in a sandbox chat, apply, merge and status miss its commits
- Where: src/git/actions.ts:147
- Cause: the worktree switches to the new branch without updating the sandbox record.
- In Rust: the sandbox is renamed after the switch.

#### A commit fails on an empty message when the message field holds only spaces
- Where: src/git/actions.ts:135
- Cause: the trimmed message is an empty string, which `??=` does not replace with a written one.
- In Rust: a blank message counts as absent.

#### The default branch of one remote is shown for another
- Where: src/git/status.ts:79
- Cause: the `ls-remote` answer is cached by repository only.
- In Rust: cached by repository and remote.

#### A local Windows origin shows up as another host
- Where: src/git/origin.ts:14
- Cause: `D:/repos/app` is read as host `D`, repository `repos/app`.
- In Rust: a one-letter host is not a host.

#### Rerunning failed checks stops after the first one with "GitHub returned an unexpected response."
- Where: src/github/write.ts:145
- Cause: the answer has to be empty, but GitHub documents 201 with `{}`.
- In Rust: any body is accepted.

#### A pull request template that is a link sends a file outside the repository to the model
- Where: src/git/writing.ts:104
- Cause: the template is opened through symbolic links.
- In Rust: the real path of the template has to be inside the repository.

### review

#### The size of a change counts patch lines as files
- Where: src/app/review/change.ts:139
- Cause: `--numstat` runs together with `-U3`, which also prints the patch; a patch line with two tabs looks like a count line.
- In Rust: the numstat call has no `-U3`.

#### Every changed file is skipped as missing when git is set to other diff prefixes
- Where: src/app/review/change.ts:13
- Cause: with `diff.mnemonicprefix` or `diff.noprefix` the headers carry other prefixes than `a/` and `b/`.
- In Rust: `--src-prefix=a/ --dst-prefix=b/` are passed.

#### A finding in an untouched file is not marked as pre-existing
- Where: src/app/review/checks.ts:165, src/app/review/runner.ts:110
- Cause: `preExisting` is computed before the runner sets `inChange` to false.
- In Rust: the check knows that the file is outside the change.

#### Marking two findings at once loses one of the marks
- Where: src/app/review/service.ts:224
- Cause: triage of a finished run reads, changes and writes the run and the decisions without a lock.
- In Rust: triage runs one at a time.

## Computers, moving chats and the background service

### daemon

#### After an agent runtime crashes, Lines keeps reporting the chat as silent and the project is never released
- Where: src/daemon/lines.ts:145
- Cause: `agent.exit` carries no `sessionId`, so the observer drops it; the chats of the dead runtime stay running and keep their task lease.
- In Rust: `agent.exit` ends the chats of that workspace and releases their leases.

#### A headless run in a project that another process holds leaves its temporary settings behind
- Where: src/cli/index.ts:295
- Cause: the project lock is taken after the temporary settings are written and outside the block that removes them, so `flecten-cli-*` with `headless.config.json` (which may hold an API key) stays.
- In Rust: a drop guard removes the folder however the run ends.

### daemon-core

#### A client of the event stream that is far behind reconnects forever and the workspace never stops
- Where: src/daemon/sse.ts:63
- Cause: The limit of 4096 waiting events also counts the replay, which is queued before anyone can read. The ring holds 5000. The stream is cut during `start`, before `detach` and the heartbeat timer are set, so the client gets a stream that ends, comes back with the same position, and every attempt leaves an attached client and a timer behind.
- In Rust: What the ring still holds is sent whole. Only events that come after it count toward the limit.

#### A socket client that missed a lot of text reconnects forever
- Where: src/daemon/socket.ts:50
- Cause: The replay is written at once and counts toward the 32 MiB backpressure limit. The ring is limited to 16 Mi UTF-16 units, which is up to 48 MiB of UTF-8 in Cyrillic or Chinese text. The socket is closed, and the client asks for the same replay again.
- In Rust: The replay does not count toward the limit.

#### Every change in Lines stays in the replay of a workspace after its window is gone
- Where: src/daemon/socket.ts:127
- Cause: The first Lines command waits until the home wakes. When the socket closes meanwhile, `unsubscribe` is set after `close` has looked at it, so the listener stays forever and each state of Lines is added to the replay ring for a client that is gone. It pushes out events that others still need.
- In Rust: A socket that has closed never starts to listen.

#### The person reads "Error: ..." or "DaemonError: ..." in front of a failed Lines answer
- Where: src/daemon/socket.ts:136
- Cause: `String(error)` puts the name of the class before the message.
- In Rust: The answer has the message alone.

#### A daemon started from another program starts that program again as its runtime
- Where: crates/daemon-core/src/runtime_process.rs (only in Rust)
- Cause: the runtime was `current_exe()`. In a test that is the test itself, which ran all tests again without end.
- In Rust: only the main function of the agent names the program; without it a start is an error.

### daemon-remote

#### Moving Lines from a Windows computer to a Linux server is refused as outside lines/
- Where: src/server/migrate.ts:25
- Cause: relative paths are sent and digested with the operating system's separator, so `lines\x` is one file name on Linux.
- In Rust: paths are sent and digested with `/`, and the server also reads `\` as a separator.

#### Moving Lines always fails when a long file has an emoji on a chunk boundary
- Where: src/server/migrate.ts:30
- Cause: chunks are cut by UTF-16 units, which splits a surrogate pair into two replacement characters, so the digests differ.
- In Rust: chunks end on character boundaries.

#### A crafted move can write outside the staging folder on a Windows server
- Where: src/server/lines-import.ts:61
- Cause: the containment check accepts the absolute result `relative()` gives for a path on another drive.
- In Rust: only paths made of plain components under `lines/` or `atlas/lines/` are accepted.

#### After a computer reconnects, its old calls hang and the old folders keep sending to a dead socket
- Where: src/server/hub.ts:113
- Cause: a replacing link drops the old entry without releasing its sinks or failing its pending calls.
- In Rust: replacing a link releases its attachments and fails its calls.

#### Linking to a server that never comes online leaves a timer running every 50 ms
- Where: src/server/link-client.ts:246
- Cause: the waiting loop keeps rescheduling itself after its timeout has rejected.
- In Rust: the wait is on a state channel with a timeout.

#### A malformed address on the remote listener answers 500
- Where: src/daemon/remote/files.ts:26
- Cause: `decodeURIComponent` throws on broken escapes.
- In Rust: a path that does not decode gets the single page app.

#### A key inside a failed command leaves this computer for the linked server
- Where: src/server/link-client.ts:430
- Cause: only an error that is thrown is redacted; the error in the answer of the runtime goes out as it is.
- In Rust: both are redacted before the answer is sent.

#### The person reads "Error: ..." in front of a failed command in a folder of the server
- Where: src/server/link-client.ts:377
- Cause: `String(error)` puts the name of the class before the message.
- In Rust: the answer has the message alone.

### move

#### A returning chat damages a text file that is not UTF-8, or reports a conflict that does not exist
- Where: src/move/code.ts:184
- Cause: the patch of `git diff` is decoded as UTF-8 before it is applied.
- In Rust: the patch stays bytes from `git diff` to `git apply`.

#### Summaries of a compacted chat keep dead paths after a move between Windows and another system
- Where: src/move/chat.ts:128
- Cause: the folder of the other computer is resolved with local path rules, so nothing matches.
- In Rust: the paths of the other computer are joined as text with its separator, and the separator behind them changes with them.

#### Bringing changes back fails or writes wrong files with some Git settings of the person
- Where: src/move/code.ts:184
- Cause: `git diff` runs with the person's settings, so `color.ui=always` or `diff.noprefix` give a patch that `git apply` cannot use.
- In Rust: the patch is made with `--no-color --no-ext-diff --no-textconv` and fixed prefixes.

#### After a power cut in the middle of a move the chat can never arrive, and the folder can stay half changed
- Where: src/move/folder-state.ts:101
- Cause: the private index of a snapshot has the same name in every attempt, and the `.lock` that a killed git left beside it refuses each later one, also the snapshot that takes the landing back.
- In Rust: the lock goes together with the old private index.

#### A folder without Git stays half changed when a landing fails and taking it back fails too, as on a full disk
- Where: src/move/land.ts:228
- Cause: the scratch folder is removed after every failed landing, and it holds the only copy of the files the folder had before, so the next attempt to take the landing back finds nothing and gives up silently.
- In Rust: the scratch folder stays for as long as the landing is not taken back.

#### A folder without Git changes its line endings on a computer whose Git converts them, as Git for Windows does
- Where: src/move/place.ts:219
- Cause: only the leaving side turns the conversion off. The repository made for the files where they land follows `core.autocrlf` of the person, so `\n` becomes `\r\n` there and an edited file loses its `\r` on the way back.
- In Rust: the repository made for a folder without Git converts no file. A repository of the person keeps its settings.

## Extensions: MCP and modules

### mcp

#### A tool call hangs until its timeout after the local server has crashed
- Where: src/mcp/sdk-connection.ts:188
- Cause: `transport.onclose` and `transport.onerror` replace the handlers of the SDK, which would reject the requests in flight. The call waits for `timeoutMs` and then reports "Request timed out".
- In Rust: The end of the process ends every request at once with "Connection closed", and the next call starts the server again.

#### A server that died while its resources were loading is shown as ready
- Where: src/mcp/sdk-connection.ts:206
- Cause: A loss during a connection attempt only drops the client, and `loadCatalogs` swallows the errors, so the attempt ends well.
- In Rust: `McpHealth` remembers a loss during the attempt, and the attempt fails with it.

#### A finished tool call is reported as failed because of a picture, and the model may repeat its effect
- Where: src/mcp/tools.ts:303
- Cause: `mcpMedia` and `saveMedia` run in the same `try` as the call. Unpadded Base64 or too many pictures turn the result into `ok: false` without its text.
- In Rust: The result stays a success with its text, and a notice says that the media could not be kept.

#### A widget changes things on a server that the person set to read-only
- Where: src/mcp/app-resource.ts:70
- Cause: `callMcpAppTool` checks only who may call the tool. The read-only setting is checked in `createMcpTool`, which widgets do not use.
- In Rust: `call_mcp_app_tool` refuses calls on a read-only server with the same words as a call of the model.

#### A server of the 2026 protocol cannot ask the person to open a page
- Where: src/mcp/elicitation.ts:31
- Cause: `UrlRequestSchema` requires `elicitationId`, which this protocol no longer has. The question is declined without being shown.
- In Rust: The id is optional.

#### The log of a server repeats an error each time a new attempt starts
- Where: src/mcp/connection.ts:141
- Cause: `applyHealth` logs `snapshot.failure` on every change, and the snapshot of the next attempt still holds the failure of the last one. Ten lines of the status are soon the same error.
- In Rust: The error is logged only when the state becomes degraded or failed.

#### Signing in fails every time after the service has forgotten Flecten
- Where: src/mcp/oauth-client.ts:128
- Cause: The saved registration is used whenever its address fits. When the service answers `invalid_client`, nothing deletes it, so only "Sign out" helps.
- In Rust: After `invalid_client` the saved registration is deleted, and the next sign-in registers again. A client id from the settings is never touched.

#### Signing out while a token is being renewed signs the person in again
- Where: src/mcp/oauth-client.ts:223
- Cause: `#refresh` saves the new tokens without looking whether `forget` ran meanwhile.
- In Rust: The renewed tokens are saved only when the old ones are still there.

#### A server that names the place of its sign-in only in its refusal cannot be signed in to
- Where: src/mcp/sdk-transport.ts:80
- Cause: Only the scope of the `WWW-Authenticate` header is kept. Its `resource_metadata` address is dropped, and the usual address may give 404.
- In Rust: The address goes to the sign-in, which tries it first and then the usual ones.

#### A cancelled sign-in is still shown as waiting
- Where: src/mcp/oauth-client.ts:303
- Cause: `cancel()` ends the page and the timer but leaves the status at `pending`, so the window keeps saying that it waits for the browser.
- In Rust: A pending status goes away with the sign-in.

#### An answer that comes after its time limit drops the local server
- Where: src/mcp/sdk-connection.ts:247
- Cause: the SDK reports the late answer to `client.onerror`, which drops the connection of a local server. Calls that run at that moment hang until their own limit.
- In Rust: a late answer is ignored and the server stays.

#### One tool with an unusual schema takes away all tools of its server
- Where: src/mcp/connection.ts:174
- Cause: the SDK validates the whole list, so an `inputSchema` whose root is not an object fails the listing and the server is shown as failed.
- In Rust: that tool is left out with a notice and the others are offered.

#### A revoked sign-in gives calls the error of the token service instead of asking to sign in
- Where: src/mcp/oauth-client.ts:223
- Cause: `#refresh` throws on `invalid_grant`, and `mcpProblem` does not know this error, so no sign-in is offered.
- In Rust: a refused renewal gives no token, the server answers 401 and the person is asked to sign in.

### mcp-host

#### The list of servers found in other programs fails as a whole
- Where: src/app/mcp-service.ts:115
- Cause: `found()` builds the address of an unfilled draft with `new URL`, which throws on a placeholder such as `http://localhost:${PORT}/mcp`.
- In Rust: an address that does not parse is shown as written, without its query.

#### Importing several servers saves none when one of them is invalid
- Where: src/app/mcp-service.ts:131
- Cause: every draft is parsed by the settings schema inside one `map`, so one refused server (a `ws://` address) throws for all.
- In Rust: a refused server is left out and the others are saved.

#### A pasted Windows command loses the backslashes of its paths
- Where: src/mcp/setup/command.ts:16
- Cause: the line goes through a POSIX lexer, so `C:\Users\me` becomes `C:Usersme`.
- In Rust: on Windows a backslash is kept unless it escapes a quote or ends a line.

### modules

#### One unavailable module blocks every other activation and deactivation of the chat
- Where: src/modules/scope.ts:128
- Cause: `change()` resolves all requested modules, also those that are switched off or changed, so any other change of the chat fails with "Module B is unavailable, disabled or needs trust review".
- In Rust: only the available ones and the changed one are resolved. The others stay on the list and come back once they are available again.

#### A module without its daemon file installs, and its process for Lines fails again and again
- Where: src/modules/package.ts (`readModule`), src/modules/manifest.ts (`daemon.entry`)
- Cause: the check for missing files covers every path of the manifest except `daemon.entry`.
- In Rust: the module is refused with "Missing module resource: <path>".

#### A failed installation cannot be repeated
- Where: src/app/modules.ts:93
- Cause: `installModule` copies the folder before the settings are saved. When saving fails the folder stays, the module is not in the list, and the next try says that it is already installed.
- In Rust: the copy is deleted when the settings cannot be saved.

#### A module installed again from the marketplace stays switched off after it is trusted
- Where: src/app/modules.ts:61
- Cause: removing a module puts its folder on the `disabled` list. Installing from a folder takes it off again, installing from the marketplace does not.
- In Rust: both take it off.

#### A large module from the marketplace does not install on a slow connection
- Where: src/modules/marketplace-download.ts:13
- Cause: the limit of 15 seconds for a catalog also applies to a package, which may have 45 MiB.
- In Rust: a package has 10 minutes.

#### A fork loses its modules when a page of a module is used before the first message
- Where: src/modules/scope.ts:63
- Cause: a fork takes its modules from its history. A call of a page or a change prepares the chat with an empty history first, and the later history is not read any more.
- In Rust: the first history that comes still counts and is joined with what was changed before it.

#### A module whose cleanup never ends stops the chat
- Where: src/modules/platform.ts:25
- Cause: unloading waits for each cleanup without a limit, and the next turn waits for the unloading.
- In Rust: the process of the module is ended after 30 seconds, and the module list shows why.

## Browser and web

### browser

#### A link in a downloaded archive can lead out of its folder
- Where: src/browser/zip.ts:212 (0.2.12)
- Cause: the check joins an absolute target below the folder, and cuts the folder off by length, so `/etc/passwd` and a neighbour such as `app2` next to `app` pass. A link through another link is not followed.
- In Rust: absolute targets and targets outside are refused before any link is made, and the real ends are checked after. Fixed in the TypeScript source that is ported. Where Windows refuses links, the file is copied.

#### A crashed browser takes the share of its replacement
- Where: src/browser/engines.ts:75, src/browser/service.ts:312 (0.2.12)
- Cause: shares are given back by the kind of the browser. A chat whose Chrome had crashed gives back a share of the Chrome started after it, so that one counts as unused and is stopped after five minutes while another chat works in it.
- In Rust: `js/browser/engines.ts` hands out a lease of one running browser, and only that lease gives its share back.

#### A browser closed while it starts runs on
- Where: src/browser/service.ts:272 (0.2.12)
- Cause: closing a chat during the start finds no engine to release yet. The start goes on, opens a context that nobody closes and keeps a share, so the browser process never ends.
- In Rust: the start notices the close, closes what it opened and gives its share back; the opening fails with "The browser was closed."

#### An old Camoufox that ends hides changed add-ons
- Where: src/browser/launch.ts:51 (0.2.12)
- Cause: after a change of add-ons the old Camoufox ends when its last chat closes, which may be after the new one has started. Its end marks "none runs", so a later change is no longer shown as waiting for a restart, and none happens.
- In Rust: `engine.closed` is told only when no other Camoufox with add-ons runs.

#### One sign-in makes two offers to save it
- Where: src/browser/offer-save.ts:70 (0.2.12)
- Cause: Enter reports the form as a key and as a submit. Both ask the vault, and the later answer replaces the offer under a new id, so an answer of the person to the first one does nothing and the card stays.
- In Rust: `js/browser/offer-save.ts` asks once for the same sign-in until it is answered.

#### A long call counts as an unused browser
- Where: src/browser/service.ts:123 (0.2.12)
- Cause: the hour without use starts with a call, not with its end. A call that waits for the person near the end of that hour loses its browser.
- In Rust: a chat with a running call is in use.

#### Opening a page right after an extension was turned off sometimes fails
- Where: src/browser, the running Chrome
- Cause: Chrome moves a tab with a page of the removed extension to its new tab page by itself, which interrupts the next address.
- In Rust: such tabs leave the extension before it is removed.

### browser-vault

#### A short used password breaks every later request
- Where: src/browser/private-data/walk.ts:2, src/browser/private-data/secrets.ts:92 (0.2.12)
- Cause: a used password is replaced in every string of a request to a model, also in roles, tool names and ids. After a sign-in with the password `user`, each message has the role `[[password:site]]` and the provider refuses it.
- In Rust: only free text, tool arguments and results are searched (`fl_ports::visit_request_text`).

#### One used secret damages the placeholder of another
- Where: src/browser/private-data/secrets.ts:86 (0.2.12)
- Cause: the forms are replaced one after another in the same text, so a password such as `password` is found again inside `[[password:site]]`, which another one had just put there.
- In Rust: a placeholder is a piece of its own that no later form is looked for in.

#### A vault broken for a moment is moved aside although a good one is there
- Where: src/browser/logins/store.ts:92 (0.2.12)
- Cause: a broken file is renamed without the lock. Between the read and the rename another runtime can have written a good file, and that one is moved away.
- In Rust: the file is read again under the lock and moved only if it is still broken.

#### A cut-off key file puts the whole vault aside
- Where: src/browser/logins/key-store.ts:39 (0.2.12)
- Cause: a stored key of the wrong length is taken as a key, opening fails, and the vault counts as altered: it is moved aside and the person starts with an empty one.
- In Rust: only 32 bytes are a key. Anything else is a key that is not available, which moves nothing.

#### The placeholder of a username changes its owner after ten sign-ins
- Where: src/browser/private-data/index.ts:106 (0.2.12)
- Cause: usernames that are not saved are sorted by their number as text, so the eleventh (`10`) comes before the third (`2`) and `[[username:site:3]]` then means another person.
- In Rust: the numbers have leading zeros, so the order is that of use.

#### Tools could reach the vault of a moved profile
- Where: src/security/critical-paths.ts:62, src/security/sandbox.ts:46 (0.2.12)
- Cause: a profile outside the home folder was closed for reading in the usual sandbox only: file tools could write into its `browser` folder, and the isolated sandbox of Twin could read it.
- In Rust: the folder is closed for reading and writing in every sandbox (`fl_ports::browser_folder`).

### browser-extensions

#### A download may make the runtime hold anything a server sends
- Where: src/browser/zip.ts:47, src/browser/zip.ts:170, src/browser/extensions/manifest.ts:104 (0.2.12)
- Cause: a part of an archive is collected however long the answer is, an entry is unpacked without a limit, and a package's icon or message file is read whole before its size matters. A small archive can unpack to gigabytes before the size check.
- In Rust: a part ends at the asked length, an entry at its named size plus one byte, the central directory at 16 MB, one entry at 1 GB, a file read for name or icon at 4 MB.

#### A failed download can leave its half unpacked folder
- Where: src/browser/zip.ts:208 (0.2.12)
- Cause: the first error rejects at once while the other three downloads go on, so they write into the staging folder after it was removed.
- In Rust: the others are cancelled and waited for before the error is returned.

#### A folder that links to its own parent is copied until the disk or path limit
- Where: src/browser/extensions/unpack.ts:71 (0.2.12)
- Cause: links are followed while copying and nothing stops a cycle.
- In Rust: a folder nested deeper than 32 is refused.

### tools-web

#### A fetched page in another encoding than UTF-8 reaches the model as garbage
- Where: src/tools/web/run.ts:172
- Cause: the body is always decoded as UTF-8.
- In Rust: a byte order mark, the charset of `Content-Type`, then a `meta` tag decide; UTF-8 is the fallback.

#### Text of a page is cut off or scripts leak into it
- Where: src/tools/web/markdown.ts:194, src/tools/web/html-extract.ts:44 and :109
- Cause: positions found in `toLowerCase()` output are used on the original, and lowering can change the length.
- In Rust: only ASCII letters are lowered.

#### Words run together or the space around inline code is lost ("use`x`and", "[Helloworld](url)")
- Where: src/tools/web/markdown.ts pushText
- Cause: link labels and table cells drop all white space between elements, and nothing adds a space next to a backtick.
- In Rust: the writer remembers the white space of the source.

#### Links in table cells come out as "labelhttps://...", and inline code in a link or cell lands outside it
- Where: src/tools/web/markdown.ts pushText and the `code` branch
- Cause: text goes to the cell before the link, and backticks always go to the document.
- In Rust: the open link takes text first, then the cell, for text and backticks alike.

#### A paragraph inside a table cell splits the table
- Where: src/tools/web/markdown.ts block tags
- Cause: block tags write newlines into the document while a cell or link is collected.
- In Rust: inside a link or cell they only separate words.

#### Text disappears after an unclosed link, or from tables without end tags
- Where: src/tools/web/markdown.ts activeLink, activeCell, tableRowCells
- Cause: collected text is written only at the matching end tag, which HTML allows to omit for cells and rows.
- In Rust: a new link, cell or row, the end of a table and the end of the page write what is open.

#### Text after a bare "<" disappears ("1 < 2 and 3 > 2")
- Where: src/tools/web/markdown.ts:214, src/tools/web/html-extract.ts htmlToText
- Cause: everything up to the next ">" is read as a tag.
- In Rust: a "<" that no name, "/", "!" or "?" follows is text.

#### A page with "&constructor;" shows "function Object() { [native code] }"
- Where: src/tools/web/markdown.ts decodeEntity
- Cause: the entity table is a plain object, so names of its prototype resolve.
- In Rust: a fixed list of names.

#### A redirect of a search provider leaks the key and skips the network rules
- Where: src/tools/web/search-http.ts fetchSearch
- Cause: redirects are followed to any host, with headers such as `x-api-key` and without a new sandbox check.
- In Rust: redirects are followed only on the same host.

#### A host name can pass the private address check and then resolve to a private address
- Where: src/tools/web/run.ts checkTargetUrl
- Cause: the request resolves the name a second time (DNS rebinding).
- In Rust: the connection goes to the addresses that were checked.

#### A web fetch that fails on the network is not retried
- Where: src/tools/web/run.ts fetchPage
- Cause: an error with a code gets `data.errorCode` and no `errorKind`, which the retry rule does not read.
- In Rust: network errors are `errorKind: "transient"`.

#### Web search loses the keys of the environment in a chat that sets its own variables
- Where: src/tools/web/search-providers.ts `context.env ?? process.env`
- Cause: the variables of the chat replace the whole environment.
- In Rust: variables of the chat come first, then those of the process.

## Twin

### twin-agent

#### Twin forgets a chat between two looks, and is asked to repair an answer it no longer sees
- Where: src/app/twin-agent.ts:136
- Cause: `run` is sent without a session id, and a session handle then starts a new conversation. Every look reads the whole trajectory again, and "Return only that object now, based on what you have already seen" arrives in an empty one.
- In Rust: every agent has one session id and sends it with each run.

#### An import in which every batch failed ends as "Twin learned these reactions"
- Where: src/twin/inference.ts:166
- Cause: with more than one batch every failure is skipped, also when nothing is left.
- In Rust: when no batch could be learned the import ends as an error with the cost of all requests; the messages are read again next time.

#### Traits come back at the end of a long import, or it fails with "Twin profile is full"
- Where: src/app/twin.ts:317
- Cause: every batch is saved as it comes, and the last step merges all candidates again. That adds what a later batch retired or the user has just forgotten, and what waits for review counts as not fitting.
- In Rust: after several batches the last step only marks the import as ready.

#### A lesson learned live is lost when the library is full
- Where: src/app/twin.ts:488
- Cause: only entries and processed digests are saved. What did not fit is dropped, and its message never teaches again.
- In Rust: it waits in the list of candidates.

#### A lesson that was paid for disappears when an import starts meanwhile
- Where: src/app/twin.ts:482
- Cause: the running import is checked again after the request, and the result with its cost is thrown away.
- In Rust: the lesson is saved in turn with the import and its cost is reported.

#### The Twin panel does not open when the saved state is damaged in many places
- Where: src/app/twin.ts:59
- Cause: the reason is put into the training message without a limit, and the schema of the snapshot refuses more than 2000 characters.
- In Rust: the message is cut to 2000.

#### The Twin panel fails while a model with long tool call ids learns
- Where: src/twin/inference-core.ts:229
- Cause: the id of the call is the id of the shown step, which the schema limits to 100 characters.
- In Rust: ids, names and details of steps are cut to their limits.

#### The budget misses what the failed Twin model cost
- Where: src/app/twin-watch.ts:85
- Cause: the usage in the error of the first model is dropped when the model of the chat answers or fails after it.
- In Rust: both are added up.

#### Twin stays off when its own model has no key
- Where: src/app/twin-watch.ts:78
- Cause: the target is made outside of the `try`, so an error there never reaches the model of the chat.
- In Rust: the fallback also covers that.

#### The price of a learning request looks complete although one request was not reported
- Where: src/twin/inference-core.ts:267
- Cause: the record of a failed request counts only when no request before it had one.
- In Rust: every request that ends without a report counts as missing.

#### A cancelled import shows only the cost of its last batch
- Where: src/twin/inference.ts:154
- Cause: the error of the cancelled request leaves before its usage is added to that of the batches before it.
- In Rust: every error of a lesson has the cost of all its requests.

#### Two looks at a new chat at the same moment leave a session running
- Where: src/app/twin-agent.ts:45
- Cause: the agent is made before the queue of the chat, and closing the old one waits in between. The second look replaces the session of the first, which nobody disposes.
- In Rust: the turn of the chat also covers making its agent.

#### Twin keeps the network and the files it was denied after a look
- Where: src/app/twin-agent.ts:96
- Cause: an agent is kept as long as the model is the same, with the sandbox of its first look.
- In Rust: other limits also mean a new agent.

#### Without an OS sandbox Twin reads the paths the user denied
- Where: src/twin/tools.ts:45
- Cause: the denied paths are taken from the sandbox, which does not exist on Windows.
- In Rust: the workspace keeps them, with a sandbox or without.

#### A search of the learner shows lines of .env
- Where: src/twin/tools.ts:52
- Cause: only the folder where grep or glob starts is checked. A learning request has no permissions in its context, so nothing filters the files below it.
- In Rust: the search gets the policy and leaves protected files out.

#### A long command of Twin stops before the time it asked for
- Where: src/twin/tools.ts:74
- Cause: the tool has no time limit of its own, so the registry ends it 30 seconds after the default limit of bash, also with `timeoutMs` of ten minutes and for `op='wait'`.
- In Rust: the limit is that of `bash`.

### twin-data

#### Areas named in scripts without letter case merge into "other"
- Where: src/twin/library-view.ts:9
- Cause: a character counts as a letter only when its lower and upper case differ, so CJK, Arabic, Hebrew and Hindi are dropped from folder names.
- In Rust: the Unicode alphabetic test.

#### Lessons that do not fit in a full library are lost, not kept for review
- Where: src/twin/state.ts:237
- Cause: the set of known ids already holds every addition, so the filter for overflow candidates rejects all of them, while their message digests are still marked processed.
- In Rust: only accepted entries and listed candidates count as known.

#### Empty memory items that are only a header
- Where: src/twin/taste-sources.ts:243
- Cause: a long section is split on blank lines and an empty chunk (several blank lines) still becomes `[Memory: label]`.
- In Rust: empty chunks are skipped.

#### One locked or damaged session database fails the whole Twin import
- Where: src/twin/sources.ts:450
- Cause: reading memory stores and session files is guarded with a warning, reading session databases is not.
- In Rust: the source gets a warning and the import goes on.

#### One unreadable session file or folder turns the whole source into an error
- Where: src/twin/source-discovery.ts:74
- Cause: opening a header and listing a subfolder throw out of the walk.
- In Rust: the file is listed and reported at import; the folder is skipped with a warning.

#### Twin does not find Flecten memory and chats when FLECTEN_STATE_DIR is set
- Where: src/twin/memory-sources.ts:297, src/twin/sources.ts:77
- Cause: both paths are fixed to `<project>/.flecten`, while the stores write to the state folder.
- In Rust: both use the state folder of the project.

## Pictures, telemetry, the app and the window

### images

#### A paid picture is abandoned when the status address is busy
- Where: src/images/http.ts:233
- Cause: a poll answered with 429 three times in a row is a quota error, not a transient one, so polling stops while the job runs on.
- In Rust: a 429 during polling counts as a passing failure.

#### A connection lost while reading a status answer abandons the job
- Where: src/images/http.ts:164
- Cause: a failure of the body stream is not an ImageError, so poll does not retry it.
- In Rust: a broken body is a transient failure.

#### One picture link that fails drops every finished picture
- Where: src/images/adapters/fal.ts:86, ideogram.ts:87, dashscope.ts:63, replicate.ts:151
- Cause: Promise.all over the downloads.
- In Rust: the pictures that arrived are kept and each failure becomes a note.

#### A custom Authorization header of a service is glued to the built-in one
- Where: src/images/adapters/fal.ts:55 (also black-forest-labs, replicate, ideogram, dashscope, stability, automatic1111)
- Cause: object spread keeps `authorization` and `Authorization` as two keys, which fetch joins with a comma.
- In Rust: header names replace each other regardless of case.

#### The agent is told the resolution was ignored when it was applied
- Where: src/images/adapters/replicate.ts:92
- Cause: a model with width and height but no resolution field gets the size from the resolution, then the note is added anyway.
- In Rust: no note when the resolution went into width and height.

#### The ComfyUI progress socket skips the network policy and the service headers
- Where: src/images/adapters/comfyui.ts:36
- Cause: the WebSocket is opened without asking the policy and without headers, so an address behind header auth shows no progress or preview.
- In Rust: the policy is asked first and the headers go with the handshake; with a proxy set the socket is not opened.

### observability

#### Sending telemetry while offline can end the whole agent process
- Where: src/observability/posthog-client.ts:87
- Cause: a timer or a full batch awaits the flush that `telemetry.send` started; that one rejects, the background call does not catch it, and the unhandled rejection is fatal.
- In Rust: a flush that waited never receives the other caller's error.

#### Events are lost unsent when the queue overflows or is cleared during a request
- Where: src/observability/posthog-client.ts:129
- Cause: after the answer the first `batch.length` items are removed, though the oldest may have been dropped or cleared meanwhile, so newer events go instead.
- In Rust: every queued item is numbered and only the numbers that were sent are removed.

#### A run with its own state folder still writes into the project
- Where: src/observability/telemetry-config.ts:117
- Cause: the file of the anonymous identifier is always `.flecten/diagnostics/telemetry-id.json` in the project, although `FLECTEN_STATE_DIR` moves everything else.
- In Rust: the identifier stands in the state folder.

### app

#### A command sent right after the start to an open project gets no answer
- Where: src/app/server.ts:121-149
- Cause: lines read before the process knows whether it is the first one in the workspace go to its own dispatcher, which waits for a project that a second process never opens. They are answered only when the first process ends.
- In Rust: lines wait in one queue until the role is known, then go to the first process or to the project of this one.

#### A chat moved to a worktree right after its answer stays read-only and does not move
- Where: src/app/sandbox-move.ts:47-76
- Cause: a chat is still busy for a moment after `session.finished`. A move asked for in that moment waits for the next `session.finished`, and until then the chat may change nothing.
- In Rust: the move asks whether the chat is still busy instead of waiting for the event, so it goes on without another message.

#### A damaged `.flecten/permission-policy.json` keeps the project from opening
- Where: src/app/permission-authority.ts:19-22
- Cause: a wrong shape is tolerated, but text that is no JSON makes `file.json()` throw during the start.
- In Rust: a file that cannot be read counts as none. It is written again with a new epoch, so old approvals end.

#### A project whose folder is gone shows a raw system error
- Where: src/app/project-list.ts:52-70
- Cause: the hint "Select the folder again to restore access." is only given when the path is a file. For a missing folder `stat` throws first, and the list shows its ENOENT text.
- In Rust: a missing folder gives the same hint.

#### A request with an unknown command is never answered
- Where: src/app/server.ts:103-106, src/app/server.ts:364-372
- Cause: the error is sent without the `requestId`, so a window that is newer than the core waits until its own time limit.
- In Rust: the request gets a response with `ok: false` and "unknown command: <type>". Without a `requestId` the error is sent as before.

#### One damaged project keeps every project from opening (issue 25)
- Where: src/app/storage-bootstrap.ts
- Cause: all remembered projects are migrated before the first one opens, and one broken `state.json` stops all of them with `JSON Parse error`.
- In Rust: a project waits only for its own folders. The error names the damaged file, and the window offers to open another project.

### ui

#### Ctrl+Shift+T does not bring back Git closed over the full width
- Where: ui/src/lib/workspace.svelte.ts, `closeDockTab` (0.2.12)
- Cause: a tab that has no place in the row of the panel was not remembered as closed. Git and a pull request have none in this layout.
- In Rust: the tab on screen is remembered too.

#### Open tabs always came back after closing the app
- Where: ui/src/lib/workspace.svelte.ts
- Cause: the row of every project was kept in the lasting storage of the window, without a choice.
- In Rust: tabs live until the app closes. Settings, General, "Reopen tabs after a restart" keeps them longer.

### flamewake

#### On Windows an opaque window covers the whole monitor and cannot be closed
- Where: flamewake/src/pen.rs, flamewake/src/fire/gpu.rs, `surface_config`
- Cause: the drawing surface was made from the window itself, which wgpu documents as never transparent on DirectX, and the first mode of the list was taken when no transparent one existed. The window is above all others and lets clicks through, so only the task manager ends it.
- In Rust: the surface is made from a visual that can be transparent. Where no transparent mode exists, nothing is drawn. Type-checked for Windows, not yet seen on a Windows computer.

#### Without a model Flamewake asks for a key over the desktop at every start
- Where: flamewake/src/agent.rs, `complete`
- Cause: the overlay and the hands started before a model was chosen, and the service starts the engine again after a restart or a new installation. The overlay has no field for a key.
- In Rust: the desktop part starts only with a model. The step that asks for one has a "Later" button, which turns Flamewake off and goes back to Flecten.
