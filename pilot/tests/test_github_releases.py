"""Contrôle du catalogue de la bibliothèque sans exécuter les applications."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater as u


@unittest.skipUnless(os.environ.get("RUSTAPPS_CHECK_GITHUB") == "1", "Contrôle en ligne sur demande")
class GithubReleases(unittest.TestCase):
    """Read public metadata only. Never fetch an installer or contact a local app."""

    def test_latest_client_releases_match_reviewed_installers(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(u, "CACHE", Path(folder)):
            for key, app in u.APPS.items():
                if key == "rustapps":
                    continue  # RustApps has its own MSI policy and withdrawal list.
                with self.subTest(product=app.title):
                    metadata = u.latest(key, record_limit=False)
                    plan = u.release(key, metadata)
                    self.assertIsNotNone(plan, "Aucun installateur stable")
                    self.assertIs(plan.get("native"), True)
                    pin = u.OFFICIAL_CHROMA_BUNDLE if key == "chroma" else u.OFFICIAL_INSTALLERS[key]
                    offer = dict(app=key, repo=app.repo, **plan)
                    path = Path(plan["asset"])
                    if not pin.matches(offer, path):
                        self.assertGreater(tuple(map(int, plan["version"].split("."))),
                                           tuple(map(int, pin.version.split("."))))
                        u.verify_catalogue(offer, path, u.ROOT / "tools")
                    if key == "rustify":
                        u.check_rustify_sums(plan)
