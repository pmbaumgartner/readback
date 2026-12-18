# A field guide to the salt marsh

This interactive guide follows a morning survey from the first call of a red-winged blackbird to the last note in the field log.

## At first light

Meet at the **south gate** half an hour before sunrise. From the gate, the boardwalk curves around a stand of reeds and ends at a low wooden platform.

Listen for a minute before opening your notebook. A rail can cross the entire inlet under cover of the grass. Its call may be your only clue.

{==Start counting when everyone reaches the platform.==}{>>@sample:reviewer: Give new volunteers a way to recognize the platform.<<}{>>@ai:sample: It has a green roof and a bench on each side.<<}

### Along the water

Watch the boundary between the mud and the open water. In spring, a line of small sandpipers often moves along this edge as the tide falls.

### In the reeds

A bird can move from one count area into another. Compare notes with the next observer before adding it to the total.

## Questions

{==The export runs nightly.==}{>>@sample:reviewer: Question: When will a correction appear on the map?<<}

{==The summary lists every observer.==}{>>@ai:sample: Question: Should we show names or just a count? I recommend a count.<<}

The importer skips rows without a site code. Keep the paper copy until every row appears on the map.

## Recording a sighting

Each survey begins with {++a tide reading and ++}{>>@ai:sample<<}{>>@ai:sample: Water depth changes how much of the mudflat is visible.<<}a count of the observers.

Write the time {--and today's date --}{>>@ai:sample<<}{>>@ai:sample: The date is already printed at the top of the sheet.<<}beside each sighting.

Count for {~~a while~>ten minutes~~}{>>@ai:sample<<}{>>@ai:sample: Give every team the same observation window.<<} at each site.

{==Record a bird heard beyond the inlet on a separate line.==}{>>@sample:reviewer: Add an example of the notation here.<<}

## Packing list

- Field bag
  - Binoculars with a dry lens cloth
  - A notebook and two pencils
  - A map of the survey sites
    - Mark the meeting point.
    - Circle the first stop.
- Shared kit
  1. Tide chart
  2. Clipboard
  3. Spare forms

- [x] Print the site list.
- [ ] Pick up the gate key.
- [ ] Check the batteries in the recorder.

## Survey sites

| Site | Landmark | Best time |
| --- | --- | --- |
| South gate | Boardwalk | First light |
| Inlet | Green roof | Falling tide |
| North pond | Old pump | Midmorning |
| West bank | Willow | Low tide |

> The inlet was quiet until the sun cleared the ridge.
>
> Five egrets rose from the far end of the channel, almost in unison.
>
> By the time we reached the gate, the tide had covered the tracks.

> [!NOTE]
> The north trail closes during nesting season.

> [!TIP]
> Sketch the shape of a bird before looking up its name.

> [!IMPORTANT]
> Keep the original survey sheet until the count is confirmed.

> [!WARNING]
> High water can cover the lower boardwalk.

> [!CAUTION]
> Leave nesting areas undisturbed.

The export keeps a separate total for each site.

```js
function countBirds(rows, site) {
  return rows.filter(row => row.site === site)
             .reduce((total, row) => total + row.count, 0);
}
```

The field `site` holds a short code such as `INLET`. An empty row means the count is missing. Use a zero for a completed survey with no sightings.

## Review process

A second observer checks the report against the original field notes.

```mermaid
flowchart LR
  Draft[Draft report] --> Review{Check count}
  Review -->|Comments| Revise[Revise report]
  Revise --> Review
  Review -->|Approved| Done([Publish])
```

A reviewer sends the marked draft back to the agent for corrections.

```mermaid
sequenceDiagram
  accTitle: Sending a review to a waiting agent
  accDescr: The reviewer sends comments on the report to the agent.
  participant Agent
  participant Readback
  actor Reviewer
  Agent->>Readback: readback review report.md
  Readback-->>Reviewer: Opens the document
  Reviewer->>Readback: Comments, then sends
  Readback-->>Agent: Feedback
```

The first count included four species.

```mermaid
pie title Birds by species
  "Sandpipers" : 42
  "Blackbirds" : 18
  "Gulls" : 15
  "Egrets" : 5
```

Incomplete diagrams stay with the draft.

```mermaid
flowchart TD
  Start[Unclosed label --> End
```

## Writing field notes

Use **bold** for landmarks and *italics* for species names. Leave a correction visible until another observer confirms it, as in ~~seven~~ five egrets.

Link each observation to the [survey sites](#survey-sites). Include the [local tide table](https://example.com/tides) for the day of the count.[^tides]

---

From the west bank the edge of the water looks like a straight line. Step onto the platform and the channels come into view. On the first visit we counted the same flock twice because we could see it through two gaps in the reeds. The next week we sketched the bends in the channel before we started. One of us watched the willow while the other kept an eye on the inlet. When a flock crossed between them, we called out the time and direction. At the end of the morning the two lists agreed within a single bird.

Leave space below each entry for a correction.

## Back at the gate

Check the names on the field sheet and the time of the last observation. The walk back is a good time to compare sightings that nobody could identify.

### Weather log

Record the wind direction, cloud cover and visibility. Note any stretch of the walk where rain made it difficult to hear a call.

### Next visit

The route starts at the same gate next Saturday. Bring a spare copy of the map for anyone joining the survey for the first time.

[^tides]: Use the station closest to the inlet.
