"""Verrou partagé entre assistants. Paquets, sessions et horloges simulés."""
from contextlib import ExitStack
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from test_native_installers import publication, u


class InstallationQueueTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root))
        self.enterContext(patch.object(u, "run", side_effect=AssertionError("Commande imprévue")))
        self.enterContext(patch.object(u, "request", side_effect=AssertionError("Connexion imprévue")))
        self.cancel = threading.Event()

    def test_another_worker_cannot_enter_while_held(self):
        # Le second interpréteur ne charge que le module du pilote et un verrou de test.
        script = """
import sys, threading
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import updater as u
u.CACHE = Path(sys.argv[2])
event = threading.Event()
def waiting(*args):
    event.set()
try:
    with u.installation_slot(event, waiting, timeout=3):
        print("free")
except RuntimeError:
    if not event.is_set():
        raise
    print("busy")
"""
        def probe():
            return subprocess.run([sys.executable, "-I", "-B", "-c", script,
                                   str(Path(u.__file__).parent), str(self.root)],
                                  creationflags=subprocess.CREATE_NO_WINDOW, stdin=subprocess.DEVNULL,
                                  check=True, capture_output=True, timeout=15).stdout.strip()

        with u.installation_slot(self.cancel, None):
            self.assertEqual(probe(), b"busy")
        self.assertEqual(probe(), b"free")

    def test_library_yields_to_clients_before_replacing_the_assistant(self):
        events = []
        client = self.enterContext(ExitStack())
        client.enter_context(u.locked("luma", "after-exit.lock"))
        def finish_client(step, message):
            events.append(step)
            with u.installation_slot(self.cancel, None, timeout=1):
                client.close()
        with patch.object(self.cancel, "wait"), u.locked("rustapps", "after-exit.lock"), \
                u.installation_slot(self.cancel, finish_client, timeout=1, self_update=True):
            self.assertFalse(u.client_updates_pending())
        self.assertEqual(events, [u.INSTALL_QUEUE])

    def test_wait_is_bounded_and_refreshes_the_receipt(self):
        clock = [1000.0]
        def advance(delay):
            clock[0] += delay
            self.assertLess(clock[0], 1050)
        beats = []
        with u.installation_slot(self.cancel, None), \
                patch.object(u, "time", SimpleNamespace(monotonic=lambda: clock[0])), \
                patch.object(self.cancel, "wait", side_effect=advance), \
                self.assertRaisesRegex(RuntimeError, "trop de temps"), \
                u.installation_slot(self.cancel, lambda *args: beats.append(clock[0]), timeout=42):
            self.fail("Verrou déjà occupé")
        self.assertEqual(beats, [1000, 1020, 1040])
        self.assertEqual(clock[0], 1042)

    def test_client_wait_does_not_consume_the_installation_timeout(self):
        clock = [100.0]
        def advance(delay):
            clock[0] += delay
        with patch.object(u, "client_updates_pending", side_effect=lambda: clock[0] < 105), \
                patch.object(u, "time", SimpleNamespace(monotonic=lambda: clock[0])), \
                patch.object(self.cancel, "wait", side_effect=advance), \
                u.installation_slot(self.cancel, None, timeout=1, self_update=True):
            self.assertEqual(clock[0], 105)

    def test_cancel_during_contention_never_invokes_an_installer(self):
        with u.installation_slot(self.cancel, None), patch.object(u, "_install_native") as install, \
                self.assertRaisesRegex(RuntimeError, "annulée"):
            u.install_native(dict(app="dorion"), self.root / "test.exe", cancel=self.cancel,
                             report=lambda *args: self.cancel.set())
        install.assert_not_called()

    def test_session_wait_is_outside_slot_and_reopening_prevents_launch(self):
        plan = dict(u.release("rustsynapse", publication("rustsynapse")), app="rustsynapse",
                    before=None, running=True)
        path = self.root / plan["asset"]
        path.write_bytes(b"abc")
        owner = self.enterContext(ExitStack())
        def wait(*args):
            # Un autre assistant peut passer même si notre session reste ouverte.
            owner.enter_context(u.installation_slot(threading.Event(), None, timeout=1))
            return True

        events = []
        def report(step, *args):
            events.append(step)
            if step == u.INSTALL_QUEUE:
                owner.close()

        with patch.object(u, "download"), patch.object(u, "validate_installer"), \
                patch.object(u, "wait_for_exit", side_effect=wait), patch.object(self.cancel, "wait"), \
                patch.object(u, "registration", return_value=None), patch.object(u, "program_path", return_value=path), \
                patch.object(u, "verify_suite_publisher", side_effect=lambda *a: events.append("publisher")), \
                patch.object(u, "status", return_value={"running": True}), patch.object(u, "reopen") as reopen, \
                self.assertRaisesRegex(RuntimeError, "rouverte"):
            u.native_update(plan, self.root, report, self.cancel, True)
        self.assertEqual(events[events.index(u.INSTALL_QUEUE):],
                         [u.INSTALL_QUEUE, "Vérification", "publisher", "Installation"])
        reopen.assert_not_called()
        with u.installation_slot(self.cancel, None, timeout=1):
            pass  # Une vérification refusée libère le verrou pour les autres produits.

    def test_batch_marks_only_the_queue_receipt_and_drops_download_bytes(self):
        intent = dict(app="luma", job="a" * 32, commit="b" * 40, sha256="c" * 64,
                      setup_sha256="", before="d" * 64)
        records = []
        def apply(plan, report, cancel, *, batch):
            report("Téléchargement", "ok", False, 5, 5)
            report("Vérification", "contrôle")
            report("Installation à la fermeture", "session")
            report(u.INSTALL_QUEUE, "file")
            report("Vérification", "reprise")
            report("Installation", "installation")
        with patch.object(u, "apply", side_effect=apply), \
                patch.object(u, "save", side_effect=lambda path, value: records.append(value)):
            u.batch_update("luma", json.dumps(intent))
        self.assertEqual([r["state"] for r in records], ["checking", "downloading", "checking",
                                                        "waiting", "waiting", "checking", "installing", "done"])
        self.assertEqual([r["message"] for r in records if "queued" in r], ["file"])
        self.assertIs(records[4]["queued"], True)
        self.assertNotIn("downloaded", records[4])
