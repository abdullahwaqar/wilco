# wilco

wilco is a small desktop app for X-Plane pilots that pulls your SimBrief flightplan, installs your Navigraph AIRAC data, shows you a readable flight briefing, puts free ChartFox airport charts on screen, and follows your flight on a moving map with live VATSIM traffic, all in one place.

<p align="center">
  <img src="docs/images/charts-taxi.png" alt="wilco Charts tab: the Heathrow Terminal 5 ground chart from ChartFox, with the X-Plane aircraft taxiing east on Taxiway B at 16 knots and a trail showing the turn off Taxiway C" width="820">
  <br>
  <sub>Live taxi on a ChartFox ground chart: your X-Plane aircraft, its heading, ground speed and trail, right on the chart.</sub>
</p>

<table>
  <tr>
    <td><img src="docs/images/map-route.png" alt="wilco Map tab: the NZWN to NZAA route up New Zealand's North Island with its fixes labelled and the X-Plane aircraft between ENBUG and OPABI" width="400"></td>
    <td><img src="docs/images/map-pilot.png" alt="wilco Map tab with a VATSIM flight selected: AIC119 from Mumbai to New York, en route at FL380 over the North Sea, with distance flown and to go, ground speed, squawk and filed route in the side panel" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>Map: your route and flown track</sub></td>
    <td align="center"><sub>Map: click a VATSIM flight</sub></td>
  </tr>
  <tr>
    <td><img src="docs/images/new-flight.png" alt="wilco New flight tab: flight number, aircraft, origin and destination, live METAR and suggested runways for both airports" width="400"></td>
    <td><img src="docs/images/flightplans.png" alt="wilco Flightplans tab with the NZWN to NZAA plan loaded and PDF, FMS and Zibo files downloaded" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>New flight</sub></td>
    <td align="center"><sub>Flightplans</sub></td>
  </tr>
  <tr>
    <td><img src="docs/images/ofp-briefing.png" alt="wilco OFP Briefing tab showing flight info, route, weights and fuel" width="400"></td>
    <td><img src="docs/images/ofp-profile.png" alt="wilco OFP Document tab, vertical profile page with the climb, cruise and descent drawn from the navlog" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>OFP Briefing</sub></td>
    <td align="center"><sub>OFP Document: vertical profile</sub></td>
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

### New flight

Start a new SimBrief plan without retyping everything. Fill in what changes between flights:

- **Flight**: enter a flight number and aircraft type. Airline and registration are optional. Leave registration blank to use your SimBrief airframe. The airline and type come over from your last plan.
- **Route**: origin, destination and alternate. Leave the alternate blank and SimBrief picks one. The ⇆ button swaps origin and destination, and **Start at …** fills the origin with where your last plan ended.
- **Weather & runways**: wilco pulls the live METAR for both airports and checks VATSIM for an online ATIS. It then suggests a runway at each end. Runways the ATIS names come first. Otherwise it picks the one with the most headwind, or the longest runway in light or variable wind. Every option shows its length and head/tail and crosswind. Picking a runway is optional; **Auto** leaves it to SimBrief.
- **Remarks**: added to the ATC flight plan's `RMK/`, so they show up on VATSIM and IVAO.

Hit **Open in SimBrief**. SimBrief's dispatch page opens in your browser with all of this filled in; check it and press **Generate** there. wilco checks SimBrief every 10 seconds (for up to 20 minutes) and picks the new plan up by itself. It loads the briefing and downloads your selected file formats.

Once the plan is loaded, **File on VATSIM** (or **File on IVAO**) opens the network's prefile form with your flight plan already in it, using the link SimBrief puts in every OFP. You can also file from the OFP Briefing tab.

Airport names, airline names and runway suggestions use the code database from [Code lookup](#code-lookup). If you haven't downloaded it yet, the page offers to. Weather is from [aviationweather.gov](https://aviationweather.gov) and ATIS from the public [VATSIM data feed](https://data.vatsim.net/v3/vatsim-data.json). Runway suggestions are a planning aid, not a clearance: on the network, the ATIS and ATC decide.

### Flightplans

Tick the file formats your aircraft or add-ons need (PDF, FMS, X-Plane native format, etc.), then hit **Fetch and Download**. wilco drops each file into the correct X-Plane folder automatically, no manual copy-pasting required.

Turn on **Auto-Update** and wilco will quietly check SimBrief every 30 seconds while you're planning, and hand you the new plan the moment it's ready. Handy if you're still tweaking fuel or route in SimBrief.

### AIRAC

Point wilco at the folder where your Navigraph AIRAC ZIP downloads land, then enable the add-ons you actually fly with (wilco supports around a dozen popular ones). Click **Install** once, and it updates every enabled add-on's nav data in one go, instead of unzipping into each add-on's folder by hand, one at a time.

### OFP Briefing

A clean, readable one-page summary of your whole flight (route, fuel, weights, weather, and runway analysis) without needing to open the full SimBrief PDF. **File on VATSIM** / **File on IVAO** open the network's prefile form for the loaded plan.

### OFP Document

A native, paginated version of the OFP, laid out like the real SimBrief pages instead of one long scroll. Flip through it with Prev/Next the way you'd flip through a paper flight plan:

1. **General & route** — callsign, aircraft, ETD/ETA, dep/arr/altn, runways, SID/STAR, cruise, cost index, full route string. **SID chart** / **STAR chart** open the matching ChartFox chart.
2. **Weights & fuel** — ZFW/TOW/LDW, OEW/payload/cargo/pax, the full fuel breakdown, block/ramp total.
3. **Weather** — dep/arr/altn METAR and TAF, decoded into plain-English wind, visibility, ceiling, and category chips.
4. **Vertical profile** — a climb/cruise/descent chart built from SimBrief's navlog, with every waypoint marked and top-of-climb/top-of-descent called out.
5. **Nav log** — every waypoint on the route with the altitude you should be at when you cross it.
6. **Runway analysis** — the planned runway and configuration for both takeoff and landing (flaps, thrust/flex, V-speeds, limiting weight), plus every runway SimBrief's performance engine evaluated, with length, magnetic course, ILS frequency, and max weight for each.

<table>
  <tr>
    <td><img src="docs/images/ofp-weather.png" alt="wilco OFP Document tab, weather page with decoded METAR and TAF chips" width="400"></td>
    <td><img src="docs/images/ofp-runway-analysis.png" alt="wilco OFP Document tab, runway analysis page for takeoff and landing" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>Weather</sub></td>
    <td align="center"><sub>Runway analysis</sub></td>
  </tr>
</table>

### Charts

Airport charts from [ChartFox](https://chartfox.org), the free community chart index, with your X-Plane aircraft drawn live on any chart ChartFox has georeferenced. Good for taxi: zoom into the ground chart, turn on **Follow**, and the chart keeps you centred as you roll, leaving a trail behind you.

<p align="center">
  <img src="docs/images/charts-aerodrome.png" alt="wilco Charts tab: the full Heathrow aerodrome chart with GEO badges in the chart list and the aircraft marker placed on the airfield" width="820">
</p>

1. Click **Sign in to ChartFox**. Your browser opens, you approve wilco with your ChartFox account, and you are signed in.
2. Type an airport (or tap DEP / ARR / ALTN from your loaded plan) and pick a chart. Charts marked **GEO** can show your aircraft.
   - Narrow the list with the **GND / SID / STAR / APP / REF** tabs or **GEO only**, or search by name, runway or type (`27L ils`). Enter opens the first match.
   - Approaches are tagged with their runway and sorted by it.
   - From the OFP Briefing, **SID chart** and **STAR chart** jump straight here and open the chart for your filed procedure, preferring the one for your runway. If no chart name matches, the list is narrowed to SIDs or STARs to pick from.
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

### Map

A moving map of your flight: your X-Plane aircraft on a world map, the track you've flown behind it, and your SimBrief route.

- Tick **Show my aircraft**. It uses the same X-Plane connection as Charts, so there's nothing extra to set up. **Follow** keeps you on screen at whatever zoom you pick: the map holds still and only moves on once you near an edge, with the room ahead of you. Dragging the map turns Follow off; tick it again to come back.
- Load an OFP and the route appears with its fixes labelled. **Route** fits the whole route on screen; **Aircraft** zooms in on you.
- **Navaids** shows VOR, DME and NDB stations within about 40 NM of your route and 80 NM of your aircraft. Hover one for its frequency and name. The first time, wilco downloads the list (about 1.5 MB) and refreshes it every 30 days.
- **VATSIM** shows the live network, the way VATSpy does. Every pilot is a small aircraft coloured by what they're doing: grey on the ground, green departing or climbing, blue en route, orange descending or arriving. Airports with ATC online get an amber badge with letters for who is on (**D**elivery, **G**round, **T**ower, A**P**proach, **A**TIS), plus a ring when approach is open.
  - **Click an aircraft** for its flight: phase, where from and to, distance flown and to go with time left, altitude against the filed cruise, vertical speed, squawk and route. The flown and remaining legs are drawn on the map.
  - **Click an airport badge** for each controller's frequency, name and rating, the controller info or ATIS text, and the departures and arrivals there. Click a flight in those lists to jump to it.
  - **Centre** next to the counts lists the area controllers online.
  - Traffic refreshes every 15 seconds (as often as VATSIM updates it), and aircraft keep moving along their heading in between. It only runs while the Map tab is open. Airports and flight phases need the [Code lookup](#code-lookup) database, so download that once. Data is from the public [VATSIM data feed](https://data.vatsim.net/v3/vatsim-data.json).
- **Airport layouts** draws the ground layout of every airport in view once you zoom in: pavement, runways, taxiway centrelines, hold-short lines and gates, with taxiway, runway and gate names appearing as you get closer. It's read straight from your X-Plane install, so it matches the sim, including add-on airports in Custom Scenery. Set your X-Plane folder in Settings. On the ground, **Aircraft** zooms right in so the taxiways are readable. Taxiway names come from X-Plane's ground routing data, which smaller airports often don't have.
- **Style** switches the map between Dark, Light, Voyager, Topographic and Standard OpenStreetMap.
- **Chart overlays**: open a georeferenced chart in Charts (an airport, taxi or approach chart) and press **On map**. The chart is laid over the map in place, with its paper made see-through and its ink lightened on dark styles. Up to four charts can be shown at once. Click a chart's name on the Map tab to zoom to it, × to remove it, and use the slider to set how see-through they are.

<table>
  <tr>
    <td><img src="docs/images/map-airport.png" alt="wilco Map tab over Dubai with the approach ring around OMDB; the Dubai panel lists the approach controller and the arrival and departure ATIS text" width="400"></td>
    <td><img src="docs/images/map-vatsim.png" alt="wilco Map tab zoomed out over Europe, Africa and Asia showing the whole VATSIM network: hundreds of aircraft coloured by phase and amber badges at staffed airports" width="400"></td>
  </tr>
  <tr>
    <td align="center"><sub>Click an airport: ATC, ATIS, departures and arrivals</sub></td>
    <td align="center"><sub>The whole network at a glance</sub></td>
  </tr>
</table>

Drag with the left or middle mouse button to pan. Scroll or use the touchpad to zoom. Map tiles are saved on your computer as you browse.

Maps © [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors, with styles by [CARTO](https://carto.com/attributions) and [OpenTopoMap](https://opentopomap.org). Navaids from [OurAirports](https://ourairports.com) (public domain), which isn't updated every AIRAC cycle. Not for real-world navigation.

## Utilities

### ATIS & weather

The weather in your OFP is frozen at dispatch, hours old by the time you start your descent. Open **Utilities → ATIS & weather** for the latest before you land. It opens on your arrival; click **DEP**, **ARR** or **ALTN** to switch airports, or type any ICAO code and press Enter.

- **ATIS**: the live VATSIM ATIS, with its information letter, frequency and the runways it names. Split airports show the arrival and departure ATIS separately. When the letter changes, the tile turns amber (**NEW · was K**) and you get a desktop notification.
- **Conditions at a glance**: flight category, wind, gusts, visibility, ceiling, weather in plain words ("Heavy thunderstorm with rain", "Freezing fog"), temperature and dewpoint, and QNH. Hazards show in amber or red.
- **METAR and TAF**, each with its age. If the airport is in your OFP, the page tells you whether the weather has changed since the OFP was made.
- **Windsock**: a compass rose, true north up, with the airport's runways, an arrow showing where the wind comes from, and a windsock streaming downwind. Like a real one, it fills one band per 3 kt and is fully out from 15 kt. A dashed outline shows the gusts and an amber arc shows variable wind. Below it, every runway's head- or tailwind and crosswind, gusts included, with the ATIS and OFP runways marked.

**Refresh** fetches it all again, and **Auto-refresh** does that every minute while the page is open. Runways and airport names need the [Code lookup](#code-lookup) database. Weather is from [aviationweather.gov](https://aviationweather.gov) and ATIS from the public [VATSIM data feed](https://data.vatsim.net/v3/vatsim-data.json). Wind and runway headings are true; a spoken ATIS gives magnetic wind. Not for real-world navigation.

<p align="center">
  <img src="docs/images/atis-weather.png" alt="wilco ATIS & weather for Denver: arrival ATIS D and departure ATIS Q with their frequencies and runways, the METAR and TAF, and a windsock on a compass rose over Denver's runways with a 050° 6 kt wind and each runway's head and crosswind" width="820">
</p>

### Code lookup

Find any airline's, airport's or aircraft type's codes without leaving the sim. Open **Utilities → Code lookup**, pick **Airlines**, **Airports** or **Aircraft**, and type anything you know:

- **Airlines**: ICAO, IATA, ATC callsign or name. `UAE` finds Emirates, `speedbird` finds British Airways (BAW/BA).
- **Airports**: ICAO, IATA, GPS or local code, city or name. `lhr` finds EGLL, `lahore` finds OPLA/LHE.
- **Aircraft**: ICAO type designator, IATA type code or model name. `32n` finds A20N (A320neo), `777-300er` finds B77W. The card shows the wake category, engines and every model ICAO files under that designator.

Use **Set as airline**, **Set as aircraft type**, **Set as departure**, **Set as arrival**, or **Set as alternate** to fill that field in your New flight draft while staying in Code lookup. Open **New flight** when you're ready to continue. Use **Find codes** on New flight to return to Code lookup with your search intact. Results also offer copy buttons, and airport results link to Charts, Wikipedia and the airport website when available.

The first time, click **Download codes** (about 19 MB, including runway data for runway suggestions). If you downloaded the codes before runway data or aircraft types were added, click **Update codes** once to get them. The lists are saved on your computer and work offline after that. **Update codes** fetches fresh copies, and **Delete codes** removes them. They live in your cache folder: `~/.cache/wilco/codes` on Linux, `%LOCALAPPDATA%\wilco\codes` on Windows, `~/Library/Caches/wilco/codes` on macOS.

<p align="center">
  <img src="docs/images/code-lookup.png" alt="wilco Code lookup in Aircraft mode: searching 737 lists every Boeing 737 type with its ICAO and IATA codes, and the B37M card shows the wake category, engines, RECAT group, its models and a button to set it as the aircraft type" width="820">
</p>

Airport and runway data comes from [OurAirports](https://ourairports.com) (public domain) airline data from [OpenFlights](https://openflights.org/data) (ODbL), and aircraft types from [ICAO Doc 8643](https://www.icao.int/publications/DOC8643/Pages/Search.aspx), with IATA type codes from OpenFlights. OpenFlights is no longer actively updated, so very new or renamed airlines may be missing.

---

## Where do the files actually go?

Most formats go straight into X-Plane's own standard folders once you've set your **X-Plane root path** in **Settings** (bottom left), where each format's target directory lives too. **Target directories** on the Flightplans tab opens the same page. Changes save as you make them. Just do this once and forget about it.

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

---

## Typeface

wilco is set in [B612](https://github.com/polarsys/b612), the typeface Airbus, ENAC and Intactile Design drew for cockpit displays: B612 for the interface and B612 Mono for codes, frequencies and values that change while you watch. Both are bundled in the app under the [SIL Open Font License](assets/fonts/OFL.txt), so wilco looks the same on every OS.
