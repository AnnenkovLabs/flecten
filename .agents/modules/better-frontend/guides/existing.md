# Working with something that exists

## Before any change

Find and write down in a few lines: the token files, the component folder, the icon set, the motion library, the translation function, the theme mechanism, two screens that the project does best. New work looks like the best of the project, in its notation.

## Redesign

1. List what must survive: actions, routes, forms, analytics, texts with facts, alternative text, search position, saved states.
2. Name the three main problems with evidence. Agree on the depth when it is unclear: polish, new structure, new character.
3. Keep what people recognise: the mark, the brand colour, the places of main actions. Change the rest boldly enough to be noticed.
4. Replace in slices that can be released. In a slice the old and the new do not mix on one screen.
5. Delete the old styles and components together with their last use.

## From Figma or a picture

- Read the frame, its variables, components and constraints. Map every value to a project token. An unmatched value within 1 or 2 px or a barely different colour takes the token. A larger gap is a question.
- Build what is drawn. States that are not drawn are built from the project's rules and listed.
- Export pictures and marks, never redraw them. Real text stays text.
- Compare by overlay at the size of the frame. Then check the widths between frames.

## Variants

When the direction is open, make three that differ along one axis: structure, or tone, or density. Not three colours of one page. They live in the same place behind `?variant=a`, with the same real content. After the choice delete the others and the switch.

## Taking an interface apart

For "how is this made": open it live, read the computed styles, the animation panel, the network and the canvas. Sort each statement: measured, derived from what was measured, or guessed. Give the recipe with values, then the way to make an own version. Protected pictures, fonts and texts are not copied.

## Rename and move safely

Search for each class, string and component in the whole project before you remove it: tests, translations, documentation and e2e selectors count as uses.
