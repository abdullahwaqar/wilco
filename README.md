# WILCO

WILCO is a small desktop app for X-Plane pilots that pulls your SimBrief flightplan, installs your Navigraph AIRAC data, and shows you a readable flight briefing, all in one place.

<table>
  <tr>
    <td><img src="docs/images/s01.png" alt="WILCO Flightplans tab" width="400"></td>
    <td><img src="docs/images/s02.png" alt="WILCO OFP Briefing tab" width="400"></td>
  </tr>
  <tr>
    <td><img src="docs/images/s03.png" alt="WILCO OFP Document tab, general and route page" width="400"></td>
    <td><img src="docs/images/s04.png" alt="WILCO OFP Document tab, vertical profile page" width="400"></td>
  </tr>
</table>

Just unzip it and run it, no setup or install wizard involved.

## Why this exists

Getting ready for a flight in SimBrief usually means the same few steps every time: download the flightplan in whatever format your aircraft or addon wants, make sure your nav data is still current, and read through the OFP for route, fuel, and weather before you push back. It's all the same SimBrief data, just downloaded and read in different places depending on what you're doing. WILCO does those things from one window instead of switching between SimBrief's website, your file manager, and a PDF reader.

Runs natively on Windows, macOS, and Linux. WILCO is built in Rust and ships as a native binary for all three, and it's open source, so you can see exactly what it's doing with your files or build it yourself.

---

## Download

Grab the latest version from the [Releases page](https://github.com/abdullahwaqar/wilco/releases).

- **Windows**: download the `.zip`, unzip it, run `wilco.exe`.
- **macOS**: download the `.tar.gz` (`macos-arm64` for Apple Silicon), extract it, run `wilco`.
- **Linux**: download the `.tar.gz`, extract it, run `wilco`.

That's it. No installation wizard, the app runs straight from the unzipped folder.

---

## First run: finding your SimBrief Pilot ID

WILCO needs your **SimBrief Pilot ID** to know which flightplan is yours.

This trips a lot of people up, so read this carefully: it's the **numeric ID**, not your username or display name.

You can find it two ways:

- On the SimBrief dispatch page, look at the URL. It'll contain something like `...userid=123456`. That number is your ID.
- On your SimBrief profile page, your Pilot ID is listed directly.

Enter that number into WILCO once, and it'll remember it.

---

## The four tabs

### Flightplans

Tick the file formats your aircraft or add-ons need (PDF, FMS, X-Plane native format, etc.), then hit **Fetch and Download**. WILCO drops each file into the correct X-Plane folder automatically, no manual copy-pasting required.

Turn on **Auto-Update** and WILCO will quietly check SimBrief every 30 seconds while you're planning, and hand you the new plan the moment it's ready. Handy if you're still tweaking fuel or route in SimBrief.

### AIRAC

Point WILCO at the folder where your Navigraph AIRAC ZIP downloads land, then enable the add-ons you actually fly with (WILCO supports around a dozen popular ones). Click **Install** once, and it updates every enabled add-on's nav data in one go, instead of unzipping into each add-on's folder by hand, one at a time.

### OFP Briefing

A clean, readable one-page summary of your whole flight (route, fuel, weights, weather, and runway analysis) without needing to open the full SimBrief PDF.

### OFP Document

A native, paginated version of the OFP, laid out like the real SimBrief pages instead of one long scroll. Flip through it with Prev/Next the way you'd flip through a paper flight plan:

1. **General & route** — callsign, aircraft, ETD/ETA, dep/arr/altn, runways, SID/STAR, cruise, cost index, full route string.
2. **Weights & fuel** — ZFW/TOW/LDW, OEW/payload/cargo/pax, the full fuel breakdown, block/ramp total.
3. **Weather** — dep/arr/altn METAR and TAF, decoded into plain-English wind, visibility, ceiling, and category chips.
4. **Vertical profile** — a climb/cruise/descent chart built from SimBrief's navlog, with every waypoint marked and top-of-climb/top-of-descent called out.
5. **Nav log** — every waypoint on the route with the altitude you should be at when you cross it.
6. **Runway analysis** — the planned runway and configuration for both takeoff and landing (flaps, thrust/flex, V-speeds, limiting weight), plus every runway SimBrief's performance engine evaluated, with length, magnetic course, ILS frequency, and max weight for each.

---

## Where do the files actually go?

Most formats go straight into X-Plane's own standard folders once you've set your **X-Plane root path** in WILCO. Just do this once and forget about it.

The one exception: **TDS/GTNXi** doesn't have a standard install location, so that one needs its target folder set manually the first time.

---

## Troubleshooting

**"Nothing downloaded"**
A target folder probably isn't set for that format yet. Check the Flightplans tab and make sure a destination is configured.

**"AIRAC cycle not found"**
This usually means WILCO hasn't detected an installed cycle yet. Make sure your X-Plane root path is set. If it's already set, it may just mean nothing's been installed there yet.

**macOS won't open the app / "unidentified developer"**
The macOS build isn't signed or notarized, so Gatekeeper blocks it on first launch. Right-click (or Control-click) `wilco` and choose Open, then confirm in the dialog that pops up. You only need to do this once. If that doesn't work, run this once from Terminal in the folder you extracted it to: `xattr -d com.apple.quarantine wilco`

If something still isn't working, open an [issue on GitHub](https://github.com/abdullahwaqar/wilco/issues) with what you tried and what happened.
