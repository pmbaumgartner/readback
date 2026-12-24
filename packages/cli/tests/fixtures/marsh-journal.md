# A morning on the flats

*September 18  ·  South inlet*

## First light

At **06:14** the water slips below the sill.[^1] A flock of sandpipers lands as one. Even at this distance, you can hear them.

| Species | Count |
| :-- | --: |
| Sandpipers | 42 |
| Blackbirds | 18 |
| Gulls | 15 |
| Egrets | 5 |

> The whole flock turns at once. For a second, every wing catches the light.

### Along the boardwalk

The far railing is still wet. A print on the second plank is scarcely wider than the tip of my pencil. Three toes point toward the channel.

A loose board creaks. Somewhere in the grass a rail answers, twice.

## In the reeds

Sound carries farther than we expect. From the footbridge we can hear the first pair of observers closing the latch at the south gate.[^2]

> [!TIP]
> Before lifting your binoculars, pick a fixed point on the bank. Keep looking at it as you raise the lenses.

### Two kinds of movement

The reeds bend in one direction. A sparrow working its way between the stems makes them spring back one at a time.

> [!IMPORTANT]
> Keep the first observation even if a second observer later supplies a more precise identification.

A new voice on the radio asks for the time. The flock has crossed the inlet again.

## The tide book

Every fifteen minutes we record the depth at the painted staff.[^3] The first line in the book is dry. The rest are flecked with salt.

| Time | Depth (cm) | Shoreline |
| :--- | ---: | :--- |
| 06:00 | 92 | Covered |
| 06:15 | 83 | Sand |
| 06:30 | 74 | Ripple marks |
| 06:45 | 66 | Wet sand |
| 07:00 | 58 | Shells |
| 07:15 | 51 | Small pools |
| 07:30 | 45 | Mudflats |
| 07:45 | 40 | Mudflats |
| 08:00 | 36 | Mudflats |
| 08:15 | 33 | Mudflats |
| 08:30 | 31 | Mudflats |
| 08:45 | 30 | Lowest mark |
| 09:00 | 31 | Mudflats |
| 09:15 | 33 | Mudflats |
| 09:30 | 36 | Mudflats |
| 09:45 | 40 | Mudflats |
| 10:00 | 45 | Mudflats |
| 10:15 | 51 | Small pools |
| 10:30 | 58 | Shells |
| 10:45 | 66 | Wet sand |
| 11:00 | 74 | Ripple marks |
| 11:15 | 83 | Sand |
| 11:30 | 92 | Covered |

> [!NOTE]
> Measurements use the same staff for the entire morning. At high water the lowest mark disappears.

## Checking the count

We take the figures back to the hut. One observer reads the names aloud while the other enters each count.[^4]

~~~python
def tally(observations):
    counts = {}
    for bird in observations:
        name = bird["species"]
        n = bird["count"]
        if n > 0:
            counts[name] = n
    return sum(counts.values())
~~~

### The last line

The notebook says **80 birds**. If the totals disagree we read the page again, starting from the bottom.

> [!WARNING]
> A missing value and a zero mean different things. Leave a blank when the flock is too far away to count.

By the time we finish, our pencils have rolled together in the groove under the window.

## Back at the gate

On the return walk, the tide comes through the narrow channel like a zipper closing. One strip of sand is left.

> Five egrets lift from the far bank. The last one trails its feet in the water.

### Tomorrow

The first shift will reach the sill a little later.[^5] We leave the book open on the table with a clean sheet of paper on top.

Rain starts as the gate swings shut.

[^1]: The sill is a low stone ridge across the inlet. It is the first place dry sand appears.

[^2]: The south gate stands about 300 metres from the bridge, just beyond the willow.

[^3]: The staff is a painted ruler fixed to the same piling year round. Its zero is local to this survey.

[^4]: The sheet records one row per species at each station. The program sums one station at a time.

[^5]: The team follows the tide. The meeting time is pencilled on the inside cover each evening.
