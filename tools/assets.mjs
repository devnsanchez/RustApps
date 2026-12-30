// Optional export from the locked @resvg/resvg-js 2.6.2 and lucide-static 1.96.0.
// npm ci --ignore-scripts
// node tools/assets.mjs
import fs from "node:fs";
import { Resvg } from "@resvg/resvg-js";
const file = (name) => new URL("../" + name, import.meta.url);
const icons = JSON.parse(
  fs.readFileSync(file("node_modules/lucide-static/icon-nodes.json")),
);
const selected =
  "library-big panels-top-left layout-grid list package package-plus compass arrow-down-to-line download refresh-cw search plus chevron-down chevron-up chevron-left chevron-right chevrons-up-down ellipsis settings-2 settings history activity chart-no-axes-column chart-column-big circle-check circle-alert circle-help shield-check shield-alert file-check folder folder-open folder-plus file file-box file-json network radio power play square pause rotate-ccw trash-2 x check external-link copy git-branch git-fork link link-2 unplug terminal square-terminal monitor computer cpu hard-drive memory-stick star star-off heart crown clock clock-3 circle-dot filter menu list-filter sliders-horizontal columns-2 arrow-up-right arrow-up-down arrow-right arrow-left arrow-down arrow-up arrow-left-right arrows-up-from-line replace arrow-down-up scan-line circle-play sparkles bolt zap code-xml blocks boxes box loader-circle code info sun moon lock lock-open lock-keyhole cable plug plug-zap triangle-alert gauge eye eye-off book-open circle-plus circle-x chart-line layers user-round timer undo-2 bell calendar save badge-check pointer mouse-pointer-2 archive lightbulb tag command power-circle grip-vertical cloud-download cloud-off route panel-left panel-right panel-right-close workflow laptop pc-case wand-sparkles app-window arrow-big-down circle-dashed".split(
    " ",
  );
const data = {};
for (const name of selected) {
  if (!icons[name]) continue;
  data[name] = icons[name]
    .map(
      ([tag, attr]) =>
        "<" +
        tag +
        " " +
        Object.entries(attr)
          .map(([k, v]) => k + '="' + v + '"')
          .join(" ") +
        "/>",
    )
    .join("");
}
fs.writeFileSync(file("ui/icons.js"), "const svgPaths=" + JSON.stringify(data) + ";");
fs.copyFileSync(
  file("node_modules/lucide-static/LICENSE"),
  file("assets/LUCIDE-LICENSE.txt"),
);

// Keep each PNG intact inside the ICO. The window and tray share the 64 px raster.
const source = fs.readFileSync(file("assets/brand.svg"));
const sizes = [16, 24, 32, 48, 64, 128, 256];
const header = Buffer.alloc(6 + 16 * sizes.length);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(sizes.length, 4);
let offset = header.length;
const frames = sizes.map((size, index) => {
  const img = new Resvg(source, {
    fitTo: { mode: "width", value: size },
    font: { loadSystemFonts: false },
  }).render();
  if (size === 64) fs.writeFileSync(file("assets/icon.rgba"), img.pixels);
  const png = img.asPng();
  const entry = 6 + 16 * index;
  header[entry] = header[entry + 1] = size % 256;
  header.writeUInt16LE(1, entry + 4);
  header.writeUInt16LE(32, entry + 6);
  header.writeUInt32LE(png.length, entry + 8);
  header.writeUInt32LE(offset, entry + 12);
  offset += png.length;
  return png;
});
fs.writeFileSync(file("assets/RustApps.ico"), Buffer.concat([header, ...frames]));
