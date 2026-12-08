# wilco

wilco is a small desktop app for X-Plane pilots that pulls your SimBrief flightplan, installs your Navigraph AIRAC data, shows you a readable flight briefing, and puts free ChartFox airport charts on screen, all in one place.

<p align="center">
  <img src="docs/images/charts-taxi.png" alt="wilco Charts tab: the Heathrow Terminal 5 ground chart from ChartFox, with the X-Plane aircraft taxiing east on Taxiway B at 16 knots and a trail showing the turn off Taxiway C" width="820">
  <br>
  <sub>Live taxi on a ChartFox ground chart: your X-Plane aircraft, its heading, ground speed and trail, right on the chart.</sub>
</p>

<table>
  <tr>
    <td><img src="docs/images/flightplans.png" alt="wilco Flightplans tab with the SimBrief plan loaded and two files downloaded" width="400"></td>
    <td><img src="docs/images/ofp-briefing.png" alt="wilco OFP Briefing tab showing flight info, route, weights and fuel" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>Flightplans</sub></td>
    <td align="center"><sub>OFP Briefing</sub></td>
  </tr>
  <tr>
    <td><img src="docs/images/ofp-weather.png" alt="wilco OFP Document tab, weather page with decoded METAR and TAF chips" width="400"></td>
    <td><img src="docs/images/ofp-runway-analysis.png" alt="wilco OFP Document tab, runway analysis page for takeoff and landing" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>OFP Document: weather</sub></td>
    <td align="center"><sub>OFP Document: runway analysis</sub></td>
  </tr>
</table>

Just unzip it and run it, no setup or install wizard involved.

## Why this exists

Getting ready for a flight in SimBrief usually means the same few steps every time: download the flightplan in whatever format your aircraft or addon wants, make sure your nav data is still current, and read through the OFP for route, fuel, and weather before you push back. It's all the same SimBrief data, just downloaded and read in different places depending on what you're doing. wilco does those things from one window instead of switching between SimBrief's website, your file manager, and a PDF reader.

Runs natively on Windows, macOS, and Linux. wilco is built in Rust and ships as a native binary for all three, and it's open source, so you can see exactly what it's doing with your files or build it yourself.

---

## Download

Grab the latest version from the [Releases page](https://github.com/abdullahwaqar/wilco/releases).

- **Windows**: download the `.zip`, unzip it, run `wilco.exe`.
- **macOS**: download the `.tar.gz` (`macos-arm64` for Apple Silicon), extract it, run `wilco`.
- **Linux**: download the `.tar.gz`, extract it, run `wilco`.

That's it. No installation wizard, the app runs straight from the unzipped folder.

---

## First run: finding your SimBrief Pilot ID

wilco needs your **SimBrief Pilot ID** to know which flightplan is yours.

This trips a lot of people up, so read this carefully: it's the **numeric ID**, not your username or display name.

You can find it two ways:

- On the SimBrief dispatch page, look at the URL. It'll contain something like `...userid=123456`. That number is your ID.
- On your SimBrief profile page, your Pilot ID is listed directly.

Enter that number into wilco once, and it'll remember it.

---

## The tabs

### Flightplans

Tick the file formats your aircraft or add-ons need (PDF, FMS, X-Plane native format, etc.), then hit **Fetch and Download**. wilco drops each file into the correct X-Plane folder automatically, no manual copy-pasting required.

Turn on **Auto-Update** and wilco will quietly check SimBrief every 30 seconds while you're planning, and hand you the new plan the moment it's ready. Handy if you're still tweaking fuel or route in SimBrief.

### AIRAC

Point wilco at the folder where your Navigraph AIRAC ZIP downloads land, then enable the add-ons you actually fly with (wilco supports around a dozen popular ones). Click **Install** once, and it updates every enabled add-on's nav data in one go, instead of unzipping into each add-on's folder by hand, one at a time.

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

### Charts

Airport charts from [ChartFox](https://chartfox.org), the free community chart index, with your X-Plane aircraft drawn live on any chart ChartFox has georeferenced. Good for taxi: zoom into the ground chart, turn on **Follow**, and the chart keeps you centred as you roll, leaving a trail behind you.

<p align="center">
  <img src="docs/images/charts-aerodrome.png" alt="wilco Charts tab: the full Heathrow aerodrome chart with GEO badges in the chart list and the aircraft marker placed on the airfield" width="820">
</p>

1. Click **Sign in to ChartFox**. Your browser opens, you approve wilco with your ChartFox account, and you are signed in.
2. Type an airport (or tap DEP / ARR / ALTN from your loaded plan) and pick a chart. Charts marked **GEO** can show your aircraft.
   - Narrow the list with the **GND / SID / STAR / APP / REF** tabs or **GEO only**, or search by name, runway or type (`27L ils`). Enter opens the first match.
   - Approaches are tagged with their runway and sorted by it.
3. Tick **Show my aircraft on charts**. wilco listens to X-Plane over UDP (port 49000, on by default in X-Plane 11 and 12). Nothing to install in the sim.

Running X-Plane on another PC? Put that PC's IP in **sim address** and allow UDP 49000 through its firewall.

**Drawing on charts.** Click **Draw** above any chart, georeferenced or not:

- **Route**: click along the taxiways to lay down your taxi clearance. Double-click or press Esc to end it.
- **Pen** and **Highlight**: drag to write or to mark a taxiway.
- **Erase**: click or drag over a drawing to remove it.

Undo is Ctrl+Z and redo is Ctrl+Shift+Z (Cmd on macOS) with the pointer on the chart. While drawing, pan with the right or middle mouse button. Drawings are saved per chart on your computer and come back when you reopen that chart.

Hover over a georeferenced chart to read the latitude/longitude under your pointer. Scroll to zoom, drag to pan.

Georeferencing on ChartFox is crowd-sourced, so not every chart has it yet. You can add it yourself on chartfox.org in a couple of minutes.

**Building from source?** ChartFox's API needs a client ID. Request one at [chartfox.org/developers](https://chartfox.org/developers), register `http://127.0.0.1:47219/callback` as the redirect URI, and either build with `WILCO_CHARTFOX_CLIENT_ID=<id> cargo build --release` or paste the ID into the Charts tab. Release builds read it from the `CHARTFOX_CLIENT_ID` repository secret.

Chart data powered by ChartFox. Not for real-world navigation.

## Utilities

### Code lookup

Find any airline's or airport's codes without leaving the sim. Open **Utilities → Code lookup**, pick **Airlines** or **Airports**, and type anything you know:

- **Airlines**: ICAO, IATA, ATC callsign or name. `UAE` finds Emirates, `speedbird` finds British Airways (BAW/BA).
- **Airports**: ICAO, IATA, GPS or local code, city or name. `lhr` finds EGLL, `lahore` finds OPLA/LHE.

Each result shows every code with a copy button. Airports also link to their charts in the Charts tab, Wikipedia and website.

The first time, click **Download codes** (about 13 MB). The lists are saved on your computer and work offline after that. **Update codes** fetches fresh copies, and **Delete codes** removes them. They live in your cache folder: `~/.cache/wilco/codes` on Linux, `%LOCALAPPDATA%\wilco\codes` on Windows, `~/Library/Caches/wilco/codes` on macOS.

Airport data comes from [OurAirports](https://ourairports.com) (public domain) and airline data from [OpenFlights](https://openflights.org/data) (ODbL). OpenFlights is no longer actively updated, so very new or renamed airlines may be missing.

---

## Where do the files actually go?

Most formats go straight into X-Plane's own standard folders once you've set your **X-Plane root path** in wilco. Just do this once and forget about it.

The one exception: **TDS/GTNXi** doesn't have a standard install location, so that one needs its target folder set manually the first time.

---

## Troubleshooting

**"Nothing downloaded"**
A target folder probably isn't set for that format yet. Check the Flightplans tab and make sure a destination is configured.

**"AIRAC cycle not found"**
This usually means wilco hasn't detected an installed cycle yet. Make sure your X-Plane root path is set. If it's already set, it may just mean nothing's been installed there yet.

**macOS won't open the app / "unidentified developer"**
The macOS build isn't signed or notarized, so Gatekeeper blocks it on first launch. Right-click (or Control-click) `wilco` and choose Open, then confirm in the dialog that pops up. You only need to do this once. If that doesn't work, run this once from Terminal in the folder you extracted it to: `xattr -d com.apple.quarantine wilco`

**Charts: "Port 47219 is busy"**
Something else is using the sign-in port. Close it, or change the redirect port in the Charts tab (and in your ChartFox app registration if you built wilco yourself).

**Charts: aircraft never appears**
Check the lamp next to X-PLANE POSITION. Amber means wilco is asking but X-Plane isn't answering: make sure a flight is loaded and nothing blocks UDP 49000. If the lamp is green but there's no aircraft, the open chart isn't georeferenced (no GEO badge).

If something still isn't working, open an [issue on GitHub](https://github.com/abdullahwaqar/wilco/issues) with what you tried and what happened.
