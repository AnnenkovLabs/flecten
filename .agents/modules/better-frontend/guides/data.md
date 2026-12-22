# Data: metrics, charts, tables

## Start from the question

Write the question that each block answers. A block without a question is removed. The first view answers "is it fine, and if not, where". Then come causes, then raw rows.

- One main figure per view. Around it are only the numbers that explain it. A row of four equal metric cards says that nobody chose.
- A number has a unit, a period and something to compare with: a target, a previous period, a norm.
- Round to what a person needs: 1.2 million in the headline, the exact value on demand.
- Totals, percentages and filters agree with each other. After a filter everything on the screen is recalculated or says that it is not.
- The time of the last update is shown when it can be old.

## Choosing the form

| Question | Form |
| --- | --- |
| How did it change | Line. Up to 4 series with labels at the line ends |
| Which is bigger | Horizontal bars, sorted by value |
| What does it consist of | One stacked bar. A pie only for 2 or 3 parts |
| How is it distributed | Histogram, strip or box |
| Are two things related | Scatter |
| Where in the week or day | Heat map |
| Progress to a goal | Bar with a mark for the goal |
| Exact values, many attributes | Table |
| One value now | The number in large type |

## Drawing

- The title states the metric and the unit: "Paid orders per day". A finding may be the title when it is computed from the data shown.
- Bars start from zero. A line may start elsewhere, then the axis says so.
- One encoding for one variable. Colour that repeats the position is removed.
- Up to 4 or 5 horizontal grid lines, barely visible. No chart frame, no legend when labels can stand at the marks.
- Categories have up to 6 colours that differ in lightness as well. The rest is "Other". Compare one accent with neutral ones when one series matters.
- Missing data is a gap and not a zero. An unfinished period is dashed or lighter.
- Dates on the axis are at natural places: Mondays, first days of months.
- Pointer: the nearest point is found over the whole plot area, a line marks it, the values of all series are in one place. Keyboard and touch can read values too.
- Charts redraw for their width: fewer ticks on a phone, not smaller text.
- Marks move from old to new positions on a filter change. They do not grow from zero each time.

## Tables

- Text aligns to the start, numbers to the end with tabular figures and equal decimals. The header aligns with its column.
- The identifying column stays in place while scrolling, and so does the header.
- Default sorting serves the main question. The sorted column shows the direction.
- Column widths come from the content. The most important one gets the free space.
- Row height is 36 to 44 px. A hairline or space separates rows. Zebra stripes only for wide tables without hover.
- Status in a table is a word with a small mark from real data. Ten coloured pills in a column make all rows equal.
- Selecting rows opens a bar with a count and actions. Selection of all says whether it is the page or the whole result.
- Over about 200 rows are virtualised, and search in the page has its own field.
- On a phone a row becomes: name, main value, one secondary. The rest opens.
- Copy and export give the same data that is on the screen.

## Numbers in text

`Intl.NumberFormat`, `Intl.DateTimeFormat` and `Intl.RelativeTimeFormat` with the user's locale. Relative time for the last week with the exact time on hover and focus. The time zone is shown when people are in different ones. Minus is the real minus sign in tables, and a change has a sign and a word or an arrow besides colour.
