# Controls

The control is chosen by the nature of the data. Without its labels, the control still shows which values exist, how they relate and where the current one is.

## How to choose

1. Write the value down as a type: set, order, position, quantity, range, time, place, colour, entity, text, truth, permission.
2. Count the options now and at the realistic maximum.
3. Ask what people compare when they choose. That property is what the control draws.
4. Look at the thing itself. A board has columns, a schedule has days, a track has a waveform, a team has faces. A small working picture of the thing beats a list of its names.
5. Pick the shape. Then add typing, search and keyboard, so precision and speed are not lost.

Three tests before you build it:

- **Cover test.** Cover the labels. The number of options, their order and the current one are still visible.
- **One gesture test.** The common change takes one click or one drag, with no open and close.
- **Swap test.** If the same control would fit any other field on the screen, it does not show this data yet.

## Shapes by data

| Data | Shape | Details that make it right |
| --- | --- | --- |
| 2 to 5 ordered levels | Rail with a thumb and growing marks | Drag and click both work. Marks are 1 to n bars, like signal strength. The top level is warm |
| One point in a sequence | Metro line | Stations on a line, passed part filled, active station larger, current name repeated on the right of the header |
| Place in a workflow | Miniature of the board | Every column in order, a marker such as "This task" in the chosen one. A click moves the marker |
| 2 to 4 modes | Segmented switch | A thumb slides between equal cells. A mode with extra input opens its chips below |
| Many of a small set (up to 12) | Chips that toggle | Selected chips keep their place. A count and Clear appear from two selected |
| Many of a large set | Search field with tokens | Results show what people compare. Recent and suggested come first |
| Quantity | Slider or scrubber | The value is live, can be typed, arrow keys step by one, Shift steps by ten. Ticks at meaningful points |
| Small count (guests, copies) | Stepper | Limits are visible: the button at the limit is disabled |
| Range | Two thumbs over a histogram | The histogram shows where the items are. Both ends can be typed |
| Percentage split | One bar with draggable borders | Parts always add up to the whole |
| Colour | Swatches of the palette | Then a picker, then the exact value. The preview shows the colour in use |
| Date | Preset chips and a grid | Today, Tomorrow, In a week. The chip shows the actual date |
| Time or duration | Timeline strip or preset lengths | Busy periods are drawn, a block is dragged and stretched |
| Repetition | A sentence with editable parts | "Every 2 weeks on Mon and Thu", and the next three dates |
| Order | Drag handle | The gap opens where the item will land. Alt with arrows moves it by keyboard |
| Position, anchor, crop | The object with handles | Nine point pad for anchors, a frame over the real picture for a crop |
| Direction, angle | Dial | Snaps at 45 degrees, the value can be typed |
| Place on earth | Map with a pin and a search field | The address is repeated as text |
| Person, model, repository | Picker with face or logo | Search, the compared facts in columns, recent ones first |
| Icon, layout, theme, template | Previews of the real result | The preview is drawn with the user's content |
| True or false, takes effect now | Switch | The label describes the on state |
| True or false, sent with a form | Checkbox | |
| Permission level | Ladder of what becomes allowed | Each step adds one line to the list above it |
| Rating | The scale itself | Every step has a name on focus or hover |
| Secret | Field with reveal and paste | Shows the last four characters after saving |
| Text with references | The product's composer | `@` opens people, files, tasks. It grows with content |
| File | Drop area on the place where the file will appear | Paste and browse work too |
| Search over commands | Command palette | Shortcut shown, last commands first |

## When a list is right

A plain list of names is correct when the options have no order, no place and no picture, and there are more than about 12: countries, currencies, time zones. Then build a combobox with search, recent values and the detected one first. Five or fewer unordered options are shown at once and never hidden behind a click.

## Ordinary data, unusual shape

When the table has no match, look for the physical or graphic thing that people already use for this quantity: a ruler, a fader, a thermometer, a dial, a calendar strip, a seat map, a stave, a transit map. Take its logic, meaning how it shows range, step and position. Leave its costume, meaning wood, screws and fake gloss, unless the art direction asks for it.

A signature control is worth it in the one or two places that people use most or remember most. The rest of the screen stays quiet around it.

## Build it properly

- Start from the matching semantics: `radiogroup` for one of a visible set, `slider` with `aria-valuenow` and `aria-valuetext`, `listbox` or `combobox` for pickers, `switch`, `checkbox`. A visually hidden native `radio` group or `range` input is often the shortest correct base.
- Arrow keys move, Home and End go to the ends, Escape returns the value from before the drag, typing jumps to a match.
- Pointer capture during a drag, `touch-action` set for the axis, and a click anywhere on the track moves the thumb there.
- The thumb follows the finger with no transition. On release it settles with a spring without bounce, 250 to 350 ms.
- Hit area at least 40 by 40 px on desktop and 44 by 44 px on touch, even when the drawing is smaller.
- The value changes on screen at once. Saving happens after. A failed save returns the old value and says so next to the control.
- Labels never change the size of the control. Reserve the widest value.
- On a narrow container the shape changes and the model of the data does not: a metro line turns vertical, a board miniature scrolls with the marker in view.
- Colour is not the only sign of the selected state. Size, position or a mark says it too.

## Consistency

The same kind of data uses the same control on every screen of the product. Before you create one, search the project for an existing one and extend it.
