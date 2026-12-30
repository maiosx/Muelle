<div align="center">
  
<img width="50%" height="617" alt="77b5777d-673c-4f5a-86d0-add3f9eb9087" src="https://github.com/user-attachments/assets/f35f4e8a-b0e3-404a-9f08-52dc8670ccde" />

### A lightweight, macOS-inspired dock for Windows 10 and 11 with HyperGlass

</div>

<img width="1280" height="719" alt="Preview" src="https://github.com/user-attachments/assets/8cd9dcc6-b05c-4059-9430-d9d69ca5ab95" />


## Features
Everything in Muelle up to version 0.1.43

Discord Call Island

Game Peripheral Battery Statuses Companion App for Androids

Spotlight Batch Renamning

HyperGlass for the menubar and dock

## Post Install Recommendations
Install Windhawk and enable Windows 11 Notification Center Styler

Under Settings - Theme Change to Translucent Shell
Install Open Glass


Muelle then keeps itself up to date.





## Privacy

Muelle collects no data and has no telemetry. The only thing it can send to
the project is a mascot you choose to publish. Its network features are
optional:

- **Updates:** Settings asks GitHub Releases for a newer version when it
  opens, and once a day, a couple of minutes after you turn on the computer,
  Muelle does the same in the background and installs what it finds. Turn off
  the installing in Settings → System
  → *Install updates automatically*, or everything with *Check for updates
  automatically*.
- **AI provider usage:** while a supported client is running, Muelle reads its
  existing local sign-in and asks that provider for available plan limits
  every five minutes while visible, or when you press Refresh. For Gemini CLI
  and Antigravity, Gemini Pro and Flash quotas are shown separately when
  available; Antigravity is queried through its local service. Credentials stay
  in memory and are never stored by Muelle.
  Claude Desktop's optional fallback reads only local account metadata and
  saved quota observations; it never decrypts Desktop credentials or adds HTTP
  requests. Missing, ambiguous or expired observations are not displayed.
  For Z.ai Coding Plan, Muelle reads
  the key from OpenCode's local `auth.json` or `ZAI_API_KEY` /
  `ZHIPU_API_KEY`, then sends it to Z.ai's quota service. Turn usage queries
  off in Settings → Menu bar → *Show AI provider usage*.

- **Weather:** when enabled, approximate Windows coordinates are sent to
  Open-Meteo for a cached forecast (every 30 minutes while visible, or 60 in
  energy saver). Settings resolves the current device's city through
  BigDataCloud after Windows location consent, caching the name at the same
  approximate coordinates. No IP fallback is used. BigDataCloud may use
  anonymous location/IP pairings to improve its geolocation data. Manual city
  search uses Open-Meteo only when submitted. Turning weather off stops these
  requests.

Weather data: [Open-Meteo](https://open-meteo.com/) · location search:
[GeoNames](https://www.geonames.org/) via Open-Meteo ·
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
Temperatures are rounded and hourly values grouped for display.
Automatic city names: [BigDataCloud](https://www.bigdatacloud.com/docs/free-api/free-reverse-geocode-to-city-api).

Search happens on your PC: what you type is not sent anywhere, and a web search
opens your browser only when you choose that result. What you open from it is
remembered in `%APPDATA%\Muelle\search-history.tsv` to rank it higher; turn that
off, or clear it, in Settings → Search.

Details: [muelle.crafter.run/privacy](https://muelle.crafter.run/privacy).
