# Lens: accessibility

Find changes to the user interface that lock someone out: people using a keyboard, a screen reader, zoom, or reduced motion. Review only files that produce interface.

Trace:

- Every interactive element the change adds: can it be reached and operated with the keyboard alone, and is focus visible?
- Names and roles: controls without an accessible name, icon-only buttons, images that carry meaning without text, clickable elements that are not buttons or links.
- Focus management: dialogs, menus, and panels that do not take focus, trap it, or return it on close.
- Forms: inputs without labels, errors shown only by color or never announced.
- Dynamic content: status and results that change without being announced.
- Structure: heading order and landmarks broken by the change.
- Motion and contrast: animation that ignores the reduced-motion preference, text contrast that the project's own tokens show to be too low.

Each finding names who is blocked and at which step.

Leave alone: general audits of untouched screens, contrast guesses you cannot compute from the code, and preferences that do not block anyone.
