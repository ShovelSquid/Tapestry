# Tapestry for iPhone and iPad

A notes app over the same world package the Mac app uses: notes made or
edited on any device merge into the others through a shared folder
(iCloud Drive, or any folder the Files app can reach).

SwiftUI for the screens; the Rust world engine (`crates/world-ffi`, C
interface in `crates/world-ffi/include/tapestry_world.h`) for the files,
the merging and the syncing. Xcode builds the engine itself before each build
(`scripts/build-rust.sh`).

## Running it on your own iPhone (no paid account)

1. Install Xcode from the App Store, open it once, and let it add the iOS
   platform. Then point the command-line tools at it:
   `sudo xcode-select -s /Applications/Xcode.app`
2. Xcode › Settings › Accounts: add your Apple ID. It gives you a free
   "Personal Team".
3. `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` (once).
4. `brew install xcodegen`, then in this folder: `xcodegen`
5. Open `TapestryNotes.xcodeproj`. Target TapestryNotes › Signing &
   Capabilities: Team = your Personal Team.
6. Plug in the iPhone, trust the Mac, pick it as the run destination, Run.
   The first time, the iPhone asks for Developer Mode (Settings › Privacy &
   Security › Developer Mode) and to trust the developer (Settings ›
   General › VPN & Device Management).

A free account's install lasts 7 days: run it from Xcode again to renew.

## Using it

Open a world: pick the world's `.tp` folder in iCloud Drive (the one the Mac
app opens, made with `tapestry-canvas --make-world …`). The app remembers
it. Notes save as you type and merge with what the Macs change; changes
from them come in every two seconds while the app is open, and when it
comes back to the front.

## Not yet

Markdown shows as typed (asterisks and all), drawings show only as a
scribble mark in the list, notes can't be renamed or moved into folders.
