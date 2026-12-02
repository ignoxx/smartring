# Installing SideStore and Ring Probe

SideStore installs apps with your free Apple ID and re-signs them on the phone. You only need the Mac once.
Source: [docs.sidestore.io](https://docs.sidestore.io/docs/installation/install) (checked 2026-10-31).

## 1. SideStore (once, about 10 min)

1. **iPhone:** install **LocalDevVPN** from the App Store.
2. **Mac:** download and open [iloader](https://github.com/nab138/iloader/releases/latest/download/iloader-darwin-universal.dmg).
3. Connect the iPhone by USB. Tap **Trust** and enter your passcode.
4. In iloader, sign in with your Apple ID (case-sensitive), pick the iPhone, then click **Install SideStore (Stable)**.
5. **iPhone:** Settings → General → VPN & Device Management → your Apple ID → **Trust**.
6. **iPhone:** Settings → Privacy & Security → **Developer Mode** on. The phone restarts.
7. Open **LocalDevVPN** and tap **Connect**.
8. Open **SideStore**, sign in with the same Apple ID, go to **My Apps** and tap the **7 DAYS** counter next to SideStore. If it asks about the certificate, tap **Yes** or **Refresh Now**.

## 2. Ring Probe

1. **Mac:** run `./build.sh` in `research/bg-ble/`, then AirDrop `RingProbe.ipa` to the iPhone and choose **Save to Files**.
2. **iPhone:** turn on LocalDevVPN, open SideStore → My Apps → **+** → pick `RingProbe.ipa`.
3. Make sure no other app holds the ring: quit SmartHealth, or delete it.
4. Open **Ring Probe** next to the ring, tap **Allow** for Bluetooth, and wait until the title says *connected*.
5. Settings → General → **Background App Refresh** → Ring Probe on.
6. Lock the phone and go about your day. **Don't swipe the app away in the app switcher.** After you force-quit an app, iOS stops relaunching it for Bluetooth.

**Reading the result:** Files → On My iPhone → Ring Probe → `events.log`. Lines marked `[bg]` happened while the app was in the background, so many of them over hours means background syncing works.

## Good to know

- Apps expire after **7 days**. SideStore refreshes them in the background, but only when **LocalDevVPN is connected**. If an app stops opening, connect the VPN and tap the counter in My Apps.
- **Tailscale:** iOS runs one VPN at a time, so connecting LocalDevVPN disconnects Tailscale. Switch to LocalDevVPN to install or refresh, then back to Tailscale. Background refresh won't happen while Tailscale is on, so refresh by hand once a week, or set up a weekly Shortcuts automation: Set VPN → LocalDevVPN, refresh SideStore apps (if SideStore offers that action), Set VPN → Tailscale.
- Free Apple ID limits: **3 active apps** (SideStore counts as one), **10 new app IDs per week**.
- If you update or reset the iPhone, the SideStore pairing file can break. Run iloader again to fix it.
