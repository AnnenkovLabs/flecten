Manage project memory. To save a new fact, put these fields at the top level.

```json
{"operation":"save","key":"servers/staging","summary":"Staging host","content":"Deploy staging to stage.example.org.","reason":"The user supplied the host for future deploys.","evidence":[{"role":"user","quote":"Staging runs on stage.example.org"}]}
```

Use a lowercase ASCII key. Copy 1-4 exact quotes of 8-1200 characters from user messages or non-memory tool results. Use `sources` if the original wording is missing. Never save credentials.
New records default to `kind: "context"`, `priority: "normal"`, `expectedRevision: 0`. Updates require all three with the current revision.
Browse with `topics`, `list` (topic, kind, query) or `read` (id or ids). Use `forget` with id and expectedRevision. Only `reconcile` takes save and forget arrays.
