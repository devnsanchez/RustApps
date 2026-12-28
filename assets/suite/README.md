# Icônes de la bibliothèque

Chaque fichier PNG porte le nom de son produit. Dans `src/main.rs`, la fonction
`suite_icons` relie les identifiants RustPilot aux fichiers intégrés. Le [catalogue public](../../docs/suite-identities-v2.json) contient les neuf identités. Le fichier de première génération reste lisible par les versions précédentes.

| Fichier | Application | Source dans son projet | Taille |
| --- | --- | --- | --- |
| `ruststeam.png` | RustSteam | Catalogue public, fiche `aurora` | 128 × 128 |
| `rustcorechroma.png` | RustCore Chroma | Catalogue public, fiche `chroma` | 128 × 128 |
| `rustflix.png` | RustFlix | Catalogue public, fiche `luma` | 128 × 128 |
| `rustapps.png` | RustApps | `RustApps/assets/RustApps.ico` | 128 × 128 |
| `rustify.png` | RustIfy | `RustIfy/packaging/windows/RustIfy.ico`, trame PNG d’origine | 128 × 128 |
| `rustcord.png` | RustCord | `Dorion Client/src-tauri/icons/128x128.png`, produit par `scripts/rustcord-icons.mjs` depuis `icon.svg` | 128 × 128 |
| `rustmeeter.png` | RustMeeter | `RustMeeter/assets/RustMeeter.ico` | 128 × 128 |
| `rustsynapse.png` | RustSynapse | `RustSynapse/assets/RustSynapse.ico`, produit par `tools/icons.cjs` depuis `RustSynapse.svg` | 128 × 128 |
| `rustchrome.png` | RustChrome | Catalogue public, fiche `sillage` | 128 × 128 |

## Remplacer une icône

Pour les quatre lignes issues du catalogue, décoder directement le PNG du champ
`icon` de la fiche indiquée. Pour une ressource Windows, lire `RT_ICON` sans
lancer le programme et comparer la trame choisie avec le fichier ICO du projet.
Copier les trames PNG à l’identique. Pour les bitmaps 32 bits de RustApps,
inverser l’ordre des lignes et convertir BGRA en RGBA avant l’encodage PNG.

Pour RustCord, utiliser le fichier `src-tauri/icons/128x128.png` du client
personnalisé. Garder l’icône d’origine dans `dorion.png`.

## Provenance et licences

Les icônes identifient les applications concernées et conservent leurs licences
d’origine. Les dépôts de [Dorion](https://github.com/SpikeHD/Dorion/blob/e97914fe7867d194a66bf977576180bb5d687707/LICENSE)
et de [RustSynapse](https://github.com/devnsanchez/RustSynapse/blob/a3ecbba9916a484bcd62dbf19076b164d8c5f167/LICENSE)
fournissent respectivement les textes GPL v3 et AGPL v3. Les sources du dessin
de Dorion se trouvent dans [icon.svg](https://github.com/SpikeHD/Dorion/blob/e97914fe7867d194a66bf977576180bb5d687707/src-tauri/icons/icon.svg).

### RustIfy

L’icône provient de [RustIfy](https://github.com/devnsanchez/RustIfy).
Le projet utilise la licence MIT, copyright (c) 2026 Carmine Paolino.
Le texte des conditions MIT figure ci-dessous.

### RustSteam

MIT License

Copyright (c) 2026 SteamInRust contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

Steam and the Steam logo are trademarks of Valve Corporation. Aurora is
not affiliated with, endorsed or sponsored by Valve Corporation.
