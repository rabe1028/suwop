# App icon

Two offset photo cards represent a picture with two storage destinations. The
mint arrow connects them; it is not a storage-provider logo.

Edit `render-app-icon.swift`, then run `xcrun swift Design/render-app-icon.swift`
from the repo root on macOS. Commit the regenerated PNGs in `Resources`
alongside the drawing source. The iOS icon is opaque and unmasked, while macOS
has a transparent surround and explicitly rendered 1x/2x sizes.
