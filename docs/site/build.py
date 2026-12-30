"""Build the two static pages without dependencies or a network connection."""
from html.parser import HTMLParser
from pathlib import Path
from shutil import copyfile
import sys

from catalog import APPS, GUIDE_ONLY

SOURCE = Path(__file__).resolve().parent
SITE = 'https://devnsanchez.github.io/RustApps/'
GITHUB = 'https://github.com/devnsanchez/'
HUB = GITHUB + 'RustApps'
ICONS = SOURCE.parents[1] / 'assets' / 'suite'
PATHS = {
    'download': 'M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4',
    'play': 'M9 7 17 12 9 17Z M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0',
    'arrow': 'M5 12h14m-6-6 6 6-6 6',
    'out': 'M6 18 18 6M6 6h12v12',
    'add': 'M5 12h14M12 5v14',
    'shield': 'M12 2 4 5v6q0 7 8 11 8-4 8-11V5ZM8.5 11.5l2.5 2.5 4.5-5',
    'bubble': 'M20 14a4 4 0 0 1-4 4H9l-6 4V7a4 4 0 0 1 4-4h9a4 4 0 0 1 4 4Z M8 9h7M8 13h4',
    'win': 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
}


def icon(key):
    return (f'<svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" '
            f'stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">'
            f'<path d="{PATHS[key]}"/></svg>')


def slug(name):
    return name.replace(' ', '-')


def logo(name):
    return name.replace(' ', '').lower() + '.png'


def render(lang):
    en = lang == 'en'
    path = '../' if en else ''
    peer = '../index.html' if en else 'en/index.html'
    url = SITE + ('en/' if en else '')

    def tr(fr, english):
        return english if en else fr

    def img(name):
        return f'<img width="56" height="56" src="{path}assets/{logo(name)}" alt="">'

    title = tr('RustApps — Neuf applications pour Windows', 'RustApps — Nine apps for Windows')
    intro = tr('Installez, lancez et mettez à jour vos applications Windows depuis RustApps. Choisissez celles qui vous sont utiles.',
               'Install, launch and update your Windows apps from RustApps. Choose just the ones you need.')
    cats = {
        'all': tr('Toutes', 'All'),
        'desktop': tr('Bureau', 'Desktop'),
        'media': tr('Audio et vidéo', 'Audio & video'),
        'hardware': tr('Matériel', 'Hardware'),
    }
    filters = ''.join(f'<button type="button" data-filter="{key}" aria-pressed="{str(key == "all").lower()}">{val}</button>' for key, val in cats.items())
    links, cards = [], []
    for name, cat, fr, eng, note_fr, note_en in APPS:
        repo = slug(name)
        base = GITHUB + repo
        guide = base + ('/blob/main/README.en.md' if en else '#readme')
        hold = name in GUIDE_ONLY
        state = tr('Conditions du service', 'Service restrictions') if hold else tr('Stable', 'Stable')
        if hold:
            action = f'<a href="{GUIDE_ONLY[name]}">{tr("Conditions", "Service terms")}{icon("out")}</a>'
        else:
            action = f'<a href="{base}/releases/latest">{tr("Version Windows", "Windows release")}{icon("out")}</a>'
        links.append(f'<a href="#{repo}" aria-label="{name}" title="{name}">{img(name) if name != "RustApps" else ""}</a>')
        cards.append(f"""<article id="{repo}" data-category="{cat}">
        <div class="identity">{img(name)}<div><h3>{name}</h3>
        <span class="state{' hold' if hold else ''}">{state}</span></div></div>
        <p>{tr(fr, eng)}</p>
        <details><summary>{tr('En savoir plus', 'Learn more')}<span class="sr"> · {name}</span>{icon('add')}</summary>
          <p>{tr(note_fr, note_en)}</p>
          <div class="links"><a href="{guide}">{tr("Guide GitHub", "GitHub guide")}{icon("out")}</a>{action}</div>
        </details></article>""")
    # Clockwise order around the library.
    orbit = ''.join(links[i] for i in [0, 1, 2, 4, 5, 6, 8, 7, 3])
    films = [
        ('library', tr('Retrouver une application', 'Find an app'),
         tr('Dans Mes applications, filtrez les sessions ouvertes. Revenez aux applications installées, puis lancez RustChrome.',
            'In My apps, filter the list to see running apps. Switch to installed apps, then launch RustChrome.')),
        ('updates', tr('Suivre une mise à jour', 'Track an update'),
         tr('Vérifiez les versions et suivez le téléchargement de RustFlix. RustSteam attend la fin du transfert avant de se mettre à jour.',
            'Check for updates and follow the RustFlix download. RustSteam waits for the transfer to finish before updating.')),
    ]
    demos = []
    for key, heading, transcript in films:
        file = f'{path}assets/{key}-{lang}'
        demos.append(f"""<figure><video controls playsinline preload="none" aria-labelledby="{key}" aria-describedby="{key}-description" width="1600" height="900" poster="{file}.jpg" src="{file}.mp4"></video>
        <figcaption><h3 id="{key}">{heading}</h3><p id="{key}-description">{transcript}</p>
        <a href="{file}.mp4" download>{icon("download")}{tr("Télécharger la vidéo", "Download video")} <span class="sr">{heading}</span> · MP4</a></figcaption></figure>""")
    brand = f'<a href="#top" class="brand">{img("RustApps")}RustApps</a>'
    return f"""<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{intro}">
<meta name="theme-color" content="#0b1017">
<meta name="referrer" content="no-referrer">
<link rel="canonical" href="{url}">
<link rel="alternate" hreflang="fr" href="{SITE}">
<link rel="alternate" hreflang="en" href="{SITE}en/">
<link rel="alternate" hreflang="x-default" href="{SITE}">
<meta property="og:type" content="website">
<meta property="og:locale" content="{tr('fr_FR', 'en_US')}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{intro}">
<meta property="og:url" content="{url}">
<meta property="og:image" content="{SITE}assets/library-{lang}.jpg">
<link rel="icon" type="image/png" href="{path}assets/rustapps.png">
<link rel="stylesheet" href="{path}assets/site.css">
<script src="{path}assets/site.js" defer></script>
</head>
<body id="top">
<a class="skip" href="#apps">{tr('Aller aux applications', 'Skip to apps')}</a>
<header><div class="wrap bar">
{brand}
<nav><a href="#apps">{tr('Applications', 'Apps')}</a><a href="#demos">{tr('Démonstrations', 'Demos')}</a><a href="#community">{tr('Communauté', 'Community')}</a></nav>
<div class="tools"><div class="language" aria-label="{tr('Langue', 'Language')}" role="group">
<a lang="fr" hreflang="fr" href="{peer if en else 'index.html'}" {'aria-current="page"' if not en else ''} aria-label="Français">FR</a>
<a lang="en" hreflang="en" href="{'index.html' if en else peer}" {'aria-current="page"' if en else ''} aria-label="English">EN</a>
</div><a class="source" href="{HUB}">GitHub {icon('out')}</a></div>
</div></header>
<main>
<section class="hero"><div class="wrap stage">
<div class="pitch">
<div class="platform">{icon('win')} Windows x64</div>
<h1>{tr('Neuf applis.', 'Nine apps.')}<br><em>{tr('Une bibliothèque.', 'One library.')}</em></h1>
<p>{intro}</p>
<div class="actions"><a class="button primary" href="{HUB}/releases/latest">{icon('download')}{tr('Télécharger RustApps', 'Download RustApps')}</a>
<a class="button" href="#demos">{icon('play')}{tr('Voir les démos', 'Watch demos')}</a></div>
<div class="warning">{icon('shield')}<span>{tr('MSI non signé.', 'Unsigned MSI.')} <a href="#install">{tr('Vérifier le fichier', 'Verify the file')}</a></span></div>
</div>
<div class="orbit" role="group" aria-label="{tr('Accès direct aux applications', 'Jump to an app')}">{orbit}</div>
</div></section>
<section class="wrap band" id="apps">
<div class="section-head"><h2>{tr('Les applications', 'Explore the apps')}</h2>
<div class="filters" role="group" aria-label="{tr('Filtrer par usage', 'Filter by use')}" hidden>{filters}</div></div>
<p id="count" class="sr" role="status"></p>
<div class="catalog">{''.join(cards)}</div>
</section>
<section class="screen" id="demos"><div class="wrap band">
<h2>{tr('RustApps en action', 'RustApps in action')}</h2>
<p>{tr('Deux simulations de 20 secondes, sans son, avec des données fictives.', 'Two silent 20-second walkthroughs with simulated screens and sample data.')}</p>
<div class="films">{''.join(demos)}</div>
</div></section>
<section class="wrap band notes" id="install">
<h2>{tr('Avant d’installer', 'Before installing')}</h2>
<div><p>{tr('Mettez d’abord RustApps à jour si vous utilisez déjà la bibliothèque. Vérifiez ensuite les versions disponibles pour les autres applications.',
'If you already use the library, update RustApps first. Then check for updates to the other apps.')}</p>
<p>{tr('Les installateurs Windows de la suite ne sont pas signés. Sur la page de publication GitHub, vérifiez le dépôt, le nom du fichier et sa version. Comparez son empreinte SHA-256 avec celle publiée avant de l’ouvrir.',
'The suite’s Windows installers are unsigned. On the GitHub release page, check the repository, file name and version. Compare the file’s SHA-256 checksum with the published value before opening it.')}</p>
<p>{tr('En cas d’alerte de sécurité ou de différence, arrêtez l’installation. Gardez les protections Windows actives.',
'If you see a security alert or the checksums differ, stop the installation. Keep Windows protections enabled.')}</p>
<a href="{HUB}/blob/main/{tr('docs/INSTALLATION.md','README.en.md#install-rustapps')}">{tr('Guide d’installation', 'Installation guide')}{icon('out')}</a></div>
</section>
<section class="wrap" id="community"><div class="community">
<div><h2>{tr('Quelle appli utilisez-vous ?', 'Which app do you use?')}</h2>
<p>{tr('Partagez votre configuration, proposez une idée ou posez votre question à la communauté des neuf applications.',
'Share your setup, suggest an improvement or ask the community about any of the nine apps.')}</p></div>
<a class="button primary" href="{HUB}/discussions">{icon('bubble')}GitHub Discussions</a>
</div></section>
</main>
<footer class="wrap">{brand}<div class="links">
<a href="{HUB}/blob/main/CONTRIBUTING.md">{tr('Contribuer', 'Contribute')}</a>
<a href="{HUB}/security/policy">{tr('Sécurité', 'Security')}</a>
<a href="{HUB}/blob/main/PRIVACY.md">{tr('Confidentialité', 'Privacy')}</a>
<a href="{HUB}">GitHub {icon('out')}</a></div>
<p>{tr('Projets indépendants. Les marques citées appartiennent à leurs propriétaires respectifs.', 'Independent projects. Trademarks belong to their respective owners.')}</p></footer>
</body></html>
"""


class Check(HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids = set()
        self.urls = []

    def handle_starttag(self, tag, attrs):
        for key, value in attrs:
            if key == 'id':
                assert value not in self.ids, value
                self.ids.add(value)
            if key in ('href', 'src', 'poster'):
                self.urls.append(value)


def build(out):
    assets = out / 'assets'
    assets.mkdir(parents=True, exist_ok=True)
    (out / 'en').mkdir(exist_ok=True)
    for name, *_ in APPS:
        copyfile(ICONS / logo(name), assets / logo(name))
    for file in ('site.css', 'site.js', 'stack.svg'):
        copyfile(SOURCE / file, assets / file)
    pages = []
    for lang in ('fr', 'en'):
        for kind in ('library', 'updates'):
            for ext in ('jpg', 'mp4'):
                file = f'{kind}-{lang}.{ext}'
                copyfile(SOURCE / 'media' / file, assets / file)
        page = out / ('en/index.html' if lang == 'en' else 'index.html')
        page.write_text(render(lang), encoding='utf8')
        pages.append(page)
    for page in pages:
        check = Check()
        check.feed(page.read_text(encoding='utf8'))
        assert {slug(row[0]) for row in APPS} <= check.ids
        for link in check.urls:
            if link.startswith('#'):
                assert link[1:] in check.ids, link
            elif not link.startswith('https://'):
                file = (page.parent / link).resolve()
                assert file.is_relative_to(out.resolve()) and file.is_file(), link
    (out / 'sitemap.xml').write_text(
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
        f'<url><loc>{SITE}</loc></url><url><loc>{SITE}en/</loc></url></urlset>', encoding='utf8')
    print('FR + EN · 9 apps · 4 videos · links and anchors checked')


if __name__ == '__main__':
    build(Path(sys.argv[1]))
