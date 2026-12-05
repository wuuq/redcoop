## RedCoop

This mod allows people to play RDR2 Story Mode together through a direct UDP connection.

<table>
  <tr>
    <td align="center" valign="middle">
      <img src="packaging/appimage/redcoop.svg" width="150" alt="RedCoop logo" />
    </td>
    <td valign="middle">
      <ul>
        <li>It uses a single host who runs the missions and world state.</li>
        <li>Guests get nearby mission NPCs, enemies, horses, wagons, etc. from the host.</li>
        <li>Player movement, aiming, mounts, firing, time, weather and such are synced to a shared session clock.</li>
      </ul>
    </td>
  </tr>
</table>

## Installation

Download the installer for your opertating system from the [Releases](https://github.com/wuuq/redcoop/releases) page.

### Linux (Steam, Heroic, Lutris)

```bash
chmod +x RedCoop-Installer-x86_64.AppImage
./RedCoop-Installer-x86_64.AppImage
```
Or, on KDE, right click the AppImage, go to Properties, click `"Allow running as executable"` and double click it.

### Windows (Steam, Rockstar Launcher, Epic Games)

Run `RedCoop-Installer-x86_64.exe`.

## Usage

Launch RDR2 Story mode, then press (`F7`) to open the menu.

### Hosting a session

1. Press `F7` to open the menu
2. Set your player name and optionally a password.
3. Press **Host Local Session*. This starts the server on port `27777` and connects you as host.
4. Give your IP address (copy it from https://www.ident.me/) and port to the other players. If you are not on the same LAN, forward UDP port `27777` or if you're behind CGNAT use something like Tailscale or Playit.

### Joining a session

1. Press `F7` to open the menu.
2. Set **Server Address** to `(host-ip):27777`.
3. Press **Connect**.


