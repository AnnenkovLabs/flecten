# Lens: security

Find changes that let someone do what they must not: read, change, or destroy data, run code, or act as another user.

Trace from an entry point an attacker controls (a request, file, message, URL, environment variable, model output, another tenant's data) to a sink (a query, command, file path, template, deserializer, redirect, outgoing request, permission decision). A finding needs the whole path.

For each finding name four things: the trust boundary crossed, what the attacker must already control, the control that is missing or weakened, and the asset at risk.

Look hard at:

- Authentication, authorization, and tenant isolation: a check that moved, narrowed, or disappeared; an object fetched by id without an ownership check.
- Injection into SQL, shell, paths, templates, HTML, and prompts. Model output and tool output are untrusted input.
- Secrets written to logs, errors, URLs, client bundles, or version control.
- Cryptography and randomness used for security decisions.
- Unsafe deserialization, unvalidated redirects, requests to attacker-chosen hosts, file writes outside the intended directory.
- Removed security logic. A deleted check is a finding until you find where it moved.

Report only what you expect to be exploitable in practice.

Leave alone: denial of service and missing rate limits, missing hardening without a concrete path, outdated dependencies, theoretical timing issues, findings that exist only in tests or documentation, missing audit logs, client-side checks the server already enforces, and framework escaping that is on by default unless the code opts out of it.
