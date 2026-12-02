#!/bin/sh
# Builds an unsigned RingProbe.ipa for SideStore (it re-signs with your free Apple ID on install).
set -e
cd "$(dirname "$0")"
xcodegen -q
xcodebuild -project RingProbe.xcodeproj -scheme RingProbe -sdk iphoneos -configuration Release \
  -derivedDataPath build CODE_SIGNING_ALLOWED=NO -quiet build
rm -rf build/Payload && mkdir build/Payload
cp -R build/Build/Products/Release-iphoneos/RingProbe.app build/Payload/
(cd build && rm -f ../RingProbe.ipa && zip -qr ../RingProbe.ipa Payload)
echo "built $(pwd)/RingProbe.ipa"
