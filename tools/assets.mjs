import fs from "node:fs";
import { Resvg } from "@resvg/resvg-js";
import pngToIco from "png-to-ico";
const icons = JSON.parse(
  fs.readFileSync("node_modules/lucide-static/icon-nodes.json"),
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
fs.writeFileSync("ui/icons.js", "const svgPaths=" + JSON.stringify(data) + ";");
fs.copyFileSync(
  "node_modules/lucide-static/LICENSE",
  "assets/LUCIDE-LICENSE.txt",
);
const source = fs.readFileSync("assets/brand.svg", "utf8");
const pngs = [16, 24, 32, 48, 64, 128, 256].map((n) => {
  const img = new Resvg(source, {
    fitTo: { mode: "width", value: n },
  }).render();
  if (n === 64) fs.writeFileSync("assets/icon.rgba", img.pixels);
  return img.asPng();
});
fs.writeFileSync("assets/RustApps.ico", await pngToIco(pngs));
