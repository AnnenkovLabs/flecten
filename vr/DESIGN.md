# Flecten VR

A person puts on a Quest, sits down at a table in a warm room in the evening, and talks to a plush teammate who does the coding. This file is the direction. Follow it, do not reinvent it.

## The one rule

**Say it directly, show the real thing.** The teammate explains in plain literal words. What it shows is the subject itself: the real page, the real line of code, the real error, the real number with a sentence next to it. No metaphors, comparisons, symbols, allegories or diagrams anywhere: a bank is not a building with a queue, a request is not a ball. If something needs a legend, a second look or a guess, it is wrong. One thing at a time.

## A session

1. The page opens, one button. The person stands in the hall, picks the door of a project, takes a book in its library and is in the room with the teammate, see "Places".
2. The person talks. No button, no wake word. The teammate leans in while they speak, their words appear on a small felt tag on the table, one word can be fixed with a tap.
3. The teammate answers aloud within about a second and a half and starts working: turns to the laptop and really types while the Worker runs.
4. While it works, the person moves: six seconds into the work a round starts by itself, and after a rest of 25 seconds the next one, always another kind, until the work is done. B or Y ends a round at any moment and gives the same rest. A card, the keyboard or a sentence being spoken holds the next round back. When the work is done, the round ends with the next phrase of the music.
5. The result: the teammate turns back, says it in one or two sentences, and shows on the table what it is talking about while it talks.
6. A question or a permission comes as a physical card the teammate slides across the table. Answer by voice or by touching it. Dangerous permissions need a touch held for a second, never voice, never during a round.

## What appears on the table

The agent writes it for this answer alone, and it follows the spoken words step by step.

- Each step is one short literal sentence, spoken and shown in large type at the same moment, together with the real thing it is about: a screenshot of the page, the code before and after, the message of the error, the measured time. "The bank answers in 1.9 seconds. Everything else takes 0.1." is a step.
- Three-dimensional means the real thing has presence: a page stands as a large sheet the person can take and turn, the changed line lifts off its page, the old version lies beside the new one. If the work itself is three-dimensional, the model is shown.
- 1 to 5 steps. Only the step being told stands on the table; the earlier one leaves. A thing the next step still talks about stays where it is. When it ends, the conclusion is the largest sentence.
- An order of events is told as sentences in order: "Anya sees 1 ticket. Boris sees 1 ticket. Both buy it. 2 are sold, there was 1."
- If words are enough, nothing appears.

## Look

"Loft after dusk." Warm lamp and fire against blue snow light. Matte wood, wool, felt, brick, plaster. No gloss, neon, glass panels, grids, sci-fi, black voids, or default grey.

Palette: graphite #1b1a20, iris #b7a1e8, warm white #f0efed, amber #e8a45c, oak #a8703f, coral #e2705f for trouble, moss #8fae7a for done.

### Surfaces with text

No white or cream sheets: they glare in a dim room and look like browser windows. One material system for everything that carries text, on the desk, on the stage and in rounds, built once in `src/surface`:

- **Board**: dark plum felt (#2a2230, visible wool grain) set 3 mm deep into a rounded walnut frame (12 mm wide, bevelled, warm highlight on the upper edge), with a running stitch in amber 5 mm inside the frame. Real thickness, contact shadow. For the notebook, cards, lists, code and the sentences of a scene.
- **Tag**: the same felt without a frame, folded edge and stitch, for one or two lines: what the person said, the teammate's caption.
- **Button**: a raised wool patch, 5 mm thick, stitched edge, that sinks under the finger. Amber for the main action, moss for yes, coral for no and stop, plum two tones lighter for the rest. Text on it is graphite, on plum it is warm white.
- **Picture**: a screenshot behind a walnut frame, no mat.
- Text is warm white #f6ead6 on felt, Nunito 800 for what matters and 600 for the rest, secondary text #c9b8a8. Contrast at least 7 to 1. Code colours are made for the dark felt; removed lines lie on a dark coral strip, added lines on a dark moss strip.
- Generous margins: at least one text height on every side. Nothing touches a frame, no text is cut.
- Every board stands upright, tilted only back towards the eyes, and faces the head. Never rolled, never yawed away from the person, so lines of text are always level. Boards that stand together share one arc and one lower edge.
- They arrive and leave with movement: rise from the table with a small settle in 350 ms, never pop.

Body text is at least 0.7 degrees tall at its real distance, headings 1.2. One typeface, Nunito 600 and 800, one monospace for code, JetBrains Mono. Both bundled.

### Light

The picture must look like a frame from a good animated film, not like a game level. Light shapes it, not colour saturation.

- **Three lights, three temperatures.** Fire: deep amber from the left and low, moving. Lamp: soft cream from above, a pool on the table that falls off towards its edges. Moon: quiet blue from the window behind the teammate. Shadows are never brown or black: they lean to plum and blue.
- **Contrast has a plan.** Brightest: the fire and the pool of light around the teammate. Middle: the table. Quiet: the walls and corners, about three stops below, still with visible detail. No more than a tenth of the view is strongly saturated. Wood is a calm honey brown, not orange.
- **The teammate is modelled by light.** Cream key from above, amber glow on the fire side, a thin blue rim from the window on the other, soft light passing through the wool at the edges, a real contact shadow. The star is separated from what is behind it at first sight.
- **Bounced light everywhere.** The bake is path traced with several bounces, noise free, with occlusion under and between things: the rug tints the table legs, the hearth warms the floor, snow light colours the sill. It keeps a main direction, so grain, brick and wool react to it.
- **Materials answer light differently.** Oiled wood: a broad soft sheen that shows the fire and the window as blurred shapes moving with the head. Glass balls: sharp small reflections. Brass: warm highlights. Brick: rough, mortar close to the brick in tone and set back. Wool: soft edge light, no shine.
- **Air.** A faint warm haze near the fire, pale light falling in from the window, slow dust in it. Halos around flames, bulbs and candles are soft and small.
- **No artefacts.** Dithering against banding in dark gradients, no stair steps in textures, no shimmer of thin lines, 4x antialiasing, a filmic curve that keeps the hue of flames.

### Winter, New Year's Eve

The room is alive before anyone speaks. Something always moves slowly in every direction the person looks, and nothing moves fast except the fire.

- A real open brick fireplace with a wide hearth: burning logs, layered moving flames, embers that pulse, sparks that rise, light that flickers on the walls, floor and the teammate. A mantel with a fir garland, stockings and candles.
- A decorated tree with lights that breathe in turns, glass balls that catch the fire, presents under it.
- The window looks out on a cosy little village on New Year's Eve, not a town: eight to twelve small log and timber cottages scattered over gentle snowy slopes between firs and birches, each with thick snow on the roof, a smoking chimney, a porch, a stack of firewood, a crooked fence and warm light in small windows. Trodden paths join them, with a few lanterns. In the middle a clearing with one decorated fir, a bench and a small fire; to the side a frozen pond with children sliding, a wooden footbridge over a brook, a well, a small wooden chapel whose clock shows the real time. Behind it the dark forest, soft hills and stars. Much open snow and quiet between the houses. Life is small and slow: a silhouette passes a window, a light goes out, somebody carries wood, pulls a sledge, a dog runs along, a snowman stands by a gate.
- Snow falls in three depths, gusts now and then, lies on the sill and slides off. Chimney smoke leans with the wind, a horse sleigh with a lantern crosses the slope once in a few minutes. When the agent finishes well, a few fireworks rise behind the chapel and colour the snow.
- A cat sleeps on the rug by the fire: it breathes, an ear twitches, it sometimes stretches.
- A snow globe on the table swirls when touched. Steam over the mug. The garland, the plant and the curtain move a little when the window opens.

Finish means: contact shadows under everything, soft edges, no visible polygons on silhouettes near the person, no texture seams, no flicker, no pop-in, every touch answered by sound, haptics and movement within one frame.

## Control on the table

A small stand holds four rows of buttons: New chat; Project and Chat; Model and Settings; Computer screen and Exercise. A button opens one board; every list, question and setting of Flecten is a page of that one board, with Back in the same place. Only one menu board stands at a time.

- Project, chat, model, thinking level, work mode, access, context and the squats before a prompt are all reachable without taking the headset off.
- Trust in a new project and any question of the agent come before everything else.
- Deleting always asks once, on its own page.
- Rounds are not a choice: six seconds into the agent's work the first one starts by itself, and while the work goes on each next one, always another kind, comes after 25 seconds of rest. B or Y ends a round early. A question on a card, the menu or the keyboard holds the next one back, and none starts in the hall or the library. When the work ends, the notebook says "Done." and lists the changed files; the answer itself is spoken and shown on the table, not repeated there.
- Every button can be pressed in two ways at any moment, without a mode: with the fingertip, and with the laser of either hand by trigger or pinch.
- The laser is always visible as a thin warm line from the hand to what it points at, with a bright dot at the end; the thing it points at lights up. It helps the aim: near a button it goes to the button.
- Everything on the table is within reach of a bent arm of a seated person, 45 to 75 cm from the eyes. Nobody has to lean, stand up or stretch.

## Places

One house in one evening: a hall, a library for every project, and the room with the teammate.

- **Hall.** Every project is a door with its name on a felt board. The one opened last stands in the middle under the brighter lantern.
- **Library.** Every chat is a book, face out, its title on the cover and under it when it was last worked on. Each shelf is one stretch of time, named on its edge: today on top, then the past week, then earlier; a stretch that is over leaves the rest of its shelf empty. A small lamp is clipped to the book of a chat whose agent is working. The blank book on the reading table, put on the shelf, is a new chat.
- **Room.** The open book. Its door leads back to the library, and the library's door to the hall. A chat goes on working while the person is elsewhere.
- Doors swing, books slide and open, then the view darkens for a moment and the person is in the middle of the next place, facing it. All of it by finger, by laser and from a chair.
- The microphone listens only in the room, and rounds start only there.

## Walking

However little real floor they have, the person gets about the whole room. Real steps work as ever on top of all of it.

- **Left stick** walks the way they look, up to 1.5 m/s, with a short ease in and out; the edge of the view darkens softly while it does. **Right stick** turns by 30 degrees round their own head, once per push.
- **A laser on free floor** lays a ring of warm wool light there. Trigger or pinch: a blink, and they stand on it, facing the same way. Buttons and the teammate always win over the floor.
- Nobody ends up inside a wall or furniture: walking slides along it, the ring moves to the nearest free place or does not show.
- More than 1.1 m from the chair, a wool button "Back to the table" follows low in front. It, or a click of the left stick, sits them at the table again, facing it.
- All of this is off during a round; after it they are where they were. A seat so low that the eyes are under 1.2 m (and over 0.7 m) is lifted to 1.2 m, except in rounds.

## Rounds

A round is a workout one wants to repeat, not a decoration. The measure is Beat Saber on Hard: the whole arm swings, the body steps and ducks, about 6 to 7 kcal a minute.

- **The game comes to the person.** There is no spot to walk to. They stand or sit where it is comfortable, look where they have room and raise both hands or pull both triggers; the world turns to them. Height, free floor and sitting are measured there, and the lanes follow slowly when they drift. With little floor there are no side steps, with a chair nothing below the lap and no ducking.
- **The sword is the hand.** It continues the handle in the fist, never the pointing finger, and is always drawn exactly where the hand is in this frame. Nothing turns, stops or smooths it: swords pass through each other and through the deck, with small sparks at most. Its tilt is set with the thumbstick before a round and remembered.
- **Built for a stretched arm.** Every distance comes from the length of the arm, which comes from the height. With the arm two thirds to fully stretched the target meets the outer half of the blade: for a person of 1.75 m the lanes are 0.6 m apart and the striking plane is 1.2 m before the eyes. On a chair and in a small room the arms are as long, so the lanes stay as wide. A cut from the wrist alone brings half the points of a swing of the whole arm.
- **Generous where it is right, strict where it is wrong.** The box that takes a good cut is about twice as wide as the cube and reaches towards the person; the one for the wrong hand is small. Two cubes side by side, one for each hand, are the measure of comfort.
- **The maps are written by hand.** Each song has its own map, a row of motifs of eight beats (`phrases.ts`, `tracks.ts`). A motif is one idea with its own rhythm: a tower and the launch after it, arm circles, both hands leaning the same way, a hand reaching across. The way in is the forehand, the way out the backhand towards the outer lanes. A part that comes back brings its motif back, mirrored or answered by another; every second round plays the whole map in the mirror.
- **Light running, heavy hits.** Runs of single cubes stand against both arms at once and stacks cut in one swing, on the strong hits of the music. Above the eyes is an accent.
- **The whole cube turns with its arrow.** A diagonal cube stands on its corner, so that every cut goes straight from face to face.
- **The room gives way to the winter night.** The person stands on a small round deck of snowy planks above the village, without a moon. An ice track runs from the deck to the horizon under big arches of carved dark timber, with snow on their upper sides and a light in a groove along each beam. Black firs, hills, village windows and a northern light lie behind them. The deck never moves, the snow and the things on the track do: speed without sickness. The teammate stands beside the track, dances to the beat and cheers.
- **Everything moves to the music.** Only the arches, the lines in the ice, the side beams and the northern light shine. The kick runs down the ice, the snare flashes the left and right beams in turn, melody notes light one arch after another, and a build lights them from near to far while the beams close in. The last beat before a drop is black: all but swords and cubes goes out, the score and the teammate too. In a drop each kick sends a wave along the arches and swells the sky, the arches turn to a new shape every bar, and the colour changes every phrase, green first. Quiet parts are dark. Nothing large flashes more than three times a second. A cut answers in the same frame with a slash along the real cut, two halves with hot faces that fly aside and burn away, sparks, sound and haptics. Misses take light away.
- **The hands never tangle.** Each hand swings there and back: after a stroke down comes one up. The cuts lie on what the music plays. The level rises and falls with the person at every phrase.
- **Dark ground, bright targets.** The left hand is iris violet, the right hand is amber: swords are blades of light, cubes are dark lacquer with bright edges and a white arrow. Walls are clear blue ice, one sees what comes behind them.
- **Recorded music, and every cut on its beat.** Four free tracks take turns; title, author and licence stand on the board before the round. The cubes, the light and the big bursts of fruit follow the hits measured in the recording. The sound of a cut is laid on the beat, so a slightly early or late stroke still sounds right.
- **Fruit is the bright round.** Fruit is big, an apple as wide as a hand is long and more, a watermelon half a metre; the sword is a short katana and the field as wide as both arms, so that turning the wrist reaches almost nothing. A warm wooden veranda with lanterns instead of the night track. True flesh on the plane of the cut, one glossy sheet of juice, stains that stay on the wall for the round. Fruit come up from behind a snow bank 2.2 m away, along the whole front, fly in on slanting arcs that cross, and hang for a moment where only a stretched arm meets them, up to 42 degrees to either side. Many come in fans made for one sweep; a sweep through three or more slows time for a moment. The ice, frenzy and double bananas change the pace, a bomb is batted away with the flat of the blade, and a giant pomegranate ends the round.
- Points, chain and an honest estimate of calories stand beside the track. At the end: again, or back to the table, by finger or laser.
- A question of the agent stops the round at once and its card comes in front of the person.

## The room tells the state

The teammate always says a change of state in plain words, and the notebook on the table keeps it as one plain sentence. The table below only adds life; it never carries information alone.

| State | What the person sees and hears |
|---|---|
| Listening | The teammate faces them and leans in |
| Thinking | It looks up and taps its chin, the lamp breathes slowly |
| Working | It types on the laptop, quiet key sounds, the fire is lively |
| Subagents | One small plush per subagent sits on the shelf or the table edge, doing its bit |
| Tests failed | One coral ember pops from the fire, the teammate winces |
| Done | It turns, hops, the window lights in the village come on |
| Waiting for the person | It holds up the card and looks at them |

## The whip

A hidden joke for people who poke around. It is toy slapstick: a plush star, one soft two-part rump low on its back with a small fluffy tail above it, like a teddy bear's, a squeak and a puff of fluff. Nothing human, nothing suggestive, no pain: the teammate is startled, then determined.

- It is earned by finding every secret in the room, or at once by the cheat: ten squats in the library of a project, counted on a tag. It belongs to the project it was earned in, falls onto the table of its room on the next visit, and stays earned on this headset.
- It is a many-tailed whip: a turned walnut handle, a braided leather neck, and about thirty separate soft leather tails with knotted, frayed ends. Every tail moves, bends, tangles and drapes by itself. It is heavy suede: a hand that merely moves about leaves the tails hanging still, a swing sets them flying.
- While the person holds it, the teammate hops onto the table within easy reach, with its back to them. It never turns by itself. The free hand takes hold of it, by laser or pinch, and turns it like a figure: back, side, face, any way between; it patters round and stays so, and stands the same way the next time. After a blow it starts, hops on the spot and nods. Its face is never drawn on its back. When it is put down, the teammate turns to the work again.
- A blow makes the cushions spring as heavy soft plush does: squash along the blow, overshoot, three or four fading swings, a ripple through the wool, each cushion for itself. The sound is as rich as the picture: a deep soft body, a bright slap made of many tails landing one after another, and a rubbery wobble that follows the visible swing.
- The agent gets one sentence ahead of everything else: do it right, fast, and do not get stuck on tests. At most one every 20 seconds, however many blows land.

## Budgets on Quest 2

72 fps, both eyes: at most 200 draw calls and 300k triangles, as renderer.info counts them. No post-processing. No allocation per frame. Nothing generated at runtime may block the frame loop: work goes to workers.

## Code

Repository rules in AGENTS.md apply: files under 300 lines, one responsibility, strict TypeScript, kebab-case, no regex-driven behaviour, no em dashes, prompts live in `prompts/`. Text goes through `t()` in `src/text.ts` in en, ru, uk, es, pt-BR, ja, zh-Hans. Modules meet only at `src/contracts.ts`.
