# Icônes de la bibliothèque

Les dix fichiers actifs portent le nom de leur produit. Les fichiers historiques `aurora-legacy.png` et `dorion.png` restent hors de la bibliothèque et des deux catalogues. Dans `src/main.rs`, la fonction
`suite_icons` relie les identifiants RustPilot aux fichiers intégrés. Le [catalogue public](../../docs/suite-identities-v2.json) contient les neuf identités. Le fichier de première génération reste lisible par les versions précédentes.

| Fichier | Application | Source dans son projet | Taille |
| --- | --- | --- | --- |
| `ruststeam.png` | <img src="ruststeam.png" width="24" height="24" alt="" align="absmiddle"> RustSteam | Catalogue public, fiche `aurora` | 128 × 128 |
| `rustcorechroma.png` | <img src="rustcorechroma.png" width="24" height="24" alt="" align="absmiddle"> RustCore Chroma | Catalogue public, fiche `chroma` | 128 × 128 |
| `rustflix.png` | <img src="rustflix.png" width="24" height="24" alt="" align="absmiddle"> RustFlix | Miniature issue de `assets/rustflix.png`, fiche `luma` | 128 × 128 |
| `rustapps.png` | <img src="rustapps.png" width="24" height="24" alt="" align="absmiddle"> RustApps | `RustApps/assets/RustApps.ico` | 128 × 128 |
| `rustify.png` | <img src="rustify.png" width="24" height="24" alt="" align="absmiddle"> RustIfy | `packaging/windows/RustIfy.ico` des sources publiques, trame réencodée | 128 × 128 |
| `rustcord.png` | <img src="rustcord.png" width="24" height="24" alt="" align="absmiddle"> RustCord | `Dorion Client/src-tauri/icons/icon.ico`, trame Windows de 64 px | 64 × 64 |
| `rustmeeter.png` | <img src="rustmeeter.png" width="24" height="24" alt="" align="absmiddle"> RustMeeter | `RustMeeter/assets/RustMeeter.ico` | 128 × 128 |
| `rustrecord.png` | <img src="rustrecord.png" width="24" height="24" alt="" align="absmiddle"> RustRecord | [RustRecord/assets/record.ico](https://github.com/devnsanchez/RustRecord/blob/main/assets/record.ico), trame Windows réencodée | 128 × 128 |
| `rustsynapse.png` | <img src="rustsynapse.png" width="24" height="24" alt="" align="absmiddle"> RustSynapse | `RustSynapse/assets/RustSynapse.ico`, produit par `tools/icons.cjs` depuis `RustSynapse.svg` | 128 × 128 |
| `rustchrome.png` | <img src="rustchrome.png" width="24" height="24" alt="" align="absmiddle"> RustChrome | Catalogue public, fiche `sillage` | 128 × 128 |

## Remplacer une icône

RustRecord utilise son PNG intégré dans la bibliothèque et le guide hors ligne. Conserver les huit entrées du catalogue v1 et les neuf du catalogue v2 pour les versions antérieures.

Pour les neuf produits du catalogue v2, synchroniser chaque PNG intégré avec le champ `icon`
de sa fiche. Lorsque la source est un ICO, le générateur du catalogue utilise
la trame carrée la plus proche de 128 px et réencode les pixels. Pour RustCord,
l’ICO passe de 64 à 256 px. La trame retenue mesure donc 64 px. Le fichier
`128x128.png` est une ressource distincte de Tauri. Conserver l’icône
d’origine dans `dorion.png`.

## Provenance et licences

Les icônes de la suite sont distinctes des anciennes illustrations de Dorion et d’Aurora. Les ressources historiques conservent leurs licences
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
