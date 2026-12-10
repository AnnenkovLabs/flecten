# Lens: maintainability

Find the places where this change makes the codebase harder to change, and name the restructuring that makes the complexity disappear instead of managing it.

Look for a simpler shape first: a state model under which the special cases vanish, a layer that can be deleted, a canonical helper that already exists, a typed table instead of scattered conditionals. A finding says what gets deleted.

Raise:

- Feature logic leaking into a shared path, or a conditional for one caller added to code that serves many.
- Logic in the wrong layer: persistence in the UI, policy in a transport handler, orchestration mixed with business rules.
- A new helper that duplicates one the project already has, or the same switch repeated in several places.
- A wrapper, abstraction, or option that adds a name but no behavior, or generality nobody uses.
- Casts, `any`, `unknown`, and optional fields used to silence a type the code should model.
- A file or function pushed past the size the project keeps, when the change is what pushed it.
- Violations of the project's own written standards. The project's rules override general taste.

Each finding names the cost: which future change gets harder or which bug becomes likely. Prefer a few high-conviction findings to a list of cosmetic notes.

Leave alone: anything a formatter or linter enforces, naming preferences, code the change did not touch, and rewrites whose only benefit is that you would have written it differently.
