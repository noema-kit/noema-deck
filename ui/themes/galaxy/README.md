# Galaxy

A theme that draws the map as a night sky. Dark only. [Theme format](../../../docs/themes.md)

- **Domains** are stars of light: a white core, a bloom and four thin spikes. Size follows the session count, and root domains have the longest spikes.
- **Colour** follows recency through blackbody colours, blue-white for today's work cooling to amber over three months. A star with no sessions is dim blue.
- **Links** taper from the parent to the subdomain. Those touching the focused star take the accent.
- **Backdrop.** A faint band of glowing gas, from the lower left to the upper right, in the colours of a photograph of the Milky Way: blue starlight, warm dust, and a little of the teal of oxygen and the rose of hydrogen. Three layers of far stars drift at different speeds as the map pans.
- **Plates.** The list, the panel, the monitor and the sheets are the same night: near black, with faint stars fixed to the window, so they run on from one plate to the next.
- **Terminals** paint no ground of their own, so the same sky lies behind their text. There it is fainter than on a plate, so the text stays the brightest thing, and it twinkles: two layers of the stars brighten and dim slowly, each at its own pace. Reduced motion holds them still.
- **Words** are cool starlight and names are set in the system's serif italic. A pale amber, the colour of the warm stars, is the one accent. Controls are matte: hairlines and light washes, no gloss or glow.

## Drawing

- **Painted once, drawn many times.** Each kind and colour of star is painted once at a few sizes and then copied. The gas is painted once, a slice at a time between frames so the map never waits for it, and fades in when done. The far stars are three repeating tiles.
- **Light adds up** where two stars overlap.
- **The gas** is summed as fractions on a coarse grid and only then turned into pixels with a little grain, because a glow this dark painted straight in a canvas's 256 levels shows as bands.
