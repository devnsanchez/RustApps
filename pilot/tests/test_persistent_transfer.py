"""Reprise entre travaux, sans accès réseau ou installation réelle."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from test_transfer import DATA, Response, URL, u


class PersistentTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root))
        self.request = self.enterContext(patch.object(u, "request", side_effect=AssertionError("réseau inattendu")))
        self.enterContext(patch.object(u, "run", side_effect=AssertionError("exécution inattendue")))
        self.key = "rustsynapse"
        self.directory = self.root / self.key
        self.directory.mkdir()
        self.identity = dict(app=self.key, job="1" * 32, commit="2" * 40, sha256=hashlib.sha256(DATA).hexdigest())
        self.plan = dict(self.identity, size=len(DATA), native=True, url=URL, close_pid=32)
        self.path = self.root / "fixture.msi"
        self.part = u.transfer_path(self.plan)
        self.events = []
        self.control = u.BatchControl(self.identity, self.record)
        self.batch = self.directory / "batch.json"
        u.save(self.batch, dict(self.identity, state="downloading"))

    def record(self, *args):
        self.events.append(args)

    def command(self, action, **args):
        request = dict(self.identity, action=action, **args)
        self.assertEqual(u.submit_control(self.key, json.dumps(request)), request)

    def transfer(self):
        u.cached_size(self.plan)
        u.download(self.plan, self.path, self.control, self.record)

    def test_from_an_interrupted_job_then_from_a_verified_complete_file(self):
        self.request.side_effect = [Response(DATA[:3]), TimeoutError(), TimeoutError()]
        with patch.object(self.control, "wait", return_value=False), self.assertRaises(u.TransferInterrupted):
            self.transfer()
        self.assertEqual(self.part.read_bytes(), DATA[:3])
        self.control = u.BatchControl(dict(self.identity, job="4" * 32), self.record)
        self.request.side_effect = [Response(DATA[3:], 206, "bytes 3-9/10")]
        self.transfer()
        self.assertEqual(self.request.call_args.kwargs["offset"], 3)
        self.assertEqual(self.path.read_bytes(), DATA)
        self.assertEqual(self.plan["close_pid"], 0)
        self.path.unlink()
        self.request.reset_mock()
        self.transfer()
        self.assertEqual(self.path.read_bytes(), DATA)
        self.request.assert_not_called()

    def test_bad_cache_digest_rejected_and_discarded(self):
        self.part.write_bytes(b"XX")
        self.request.side_effect = [Response(DATA[2:], 206, "bytes 2-9/10")]
        with self.assertRaisesRegex(RuntimeError, "SHA-256"):
            self.transfer()
        self.assertFalse(self.part.exists() or self.path.exists())

    def test_reject_hardlinks_and_avoid_cleaning_arbitrary_files(self):
        outside = self.root / "other"
        outside.write_bytes(DATA)
        os.link(outside, self.part)
        with self.assertRaisesRegex(RuntimeError, "Lien"):
            self.transfer()
        self.assertEqual(outside.read_bytes(), DATA)
        self.part.unlink()
        other = self.directory / "other.part"
        other.write_bytes(b"important")
        self.part.write_bytes(DATA)
        os.utime(self.part, (1, 1))
        self.assertEqual(u.cached_size(self.plan), 0)
        self.assertFalse(self.part.exists())
        self.assertEqual(other.read_bytes(), b"important")

    def test_interactive_commands_require_the_exact_live_job_and_cannot_revoke_cancel(self):
        with self.assertRaises(RuntimeError):
            self.command("pause")
        with u.locked(self.key, "batch.lock"):
            for args in (dict(job="0" * 32), dict(sha256="0" * 64), dict(limit_kib=True), dict(limit_kib=-1)):
                with self.assertRaises(RuntimeError):
                    self.command("limit", **args)
            self.command("limit", limit_kib=128)
            self.command("pause")
            self.control.transferring = True
            with patch.object(u.time, "sleep", side_effect=lambda delay: self.command("resume")):
                self.control.checkpoint(force=True)
            self.assertEqual(self.control.limit, 128)
            self.assertEqual([e[0] for e in self.events], ["paused", "downloading"])
            self.command("cancel")
            with self.assertRaises(u.Cancelled):
                self.control.checkpoint(force=True)
            with self.assertRaises(RuntimeError):
                self.command("resume")
            u.save(self.batch, dict(self.identity, state="installing"))
            with self.assertRaises(RuntimeError):
                self.command("cancel")

    def test_transfer_limit_and_real_speed(self):
        self.control.limit = 4
        self.assertEqual(self.control.chunk_size(), 1024)
        t = [100.0]
        with patch.object(u.time, "monotonic", side_effect=lambda: t[0]), \
                patch.object(u.time, "sleep", side_effect=lambda n: t.__setitem__(0, t[0] + n)):
            self.control.reset_meter()
            self.control.account(1024, 8192)
        self.assertEqual(self.control.metrics, dict(speed_bps=4096, eta_seconds=2))

    def test_only_natural_exit_remains_cancellable_while_waiting(self):
        with u.locked(self.key, "batch.lock"):
            for extra in ({}, {"queued": True}, {"cancellable": False}):
                u.save(self.batch, dict(self.identity, state="waiting", **extra))
                with self.assertRaises(RuntimeError):
                    self.command("cancel")
            u.save(self.batch, dict(self.identity, state="waiting", cancellable=True))
            self.command("cancel")
            with self.assertRaises(u.Cancelled):
                self.control.checkpoint(force=True)

    def test_failed_network_only_is_retryable(self):
        for error, retry in ((u.TransferInterrupted("network"), True), (RuntimeError("signature"), False)):
            intent = dict(self.identity, setup_sha256="", before="d" * 64, limit_kib="1000")
            with patch.object(u, "apply", side_effect=error):
                u.batch_update(self.key, json.dumps(intent))
            receipt = json.loads(self.batch.read_bytes())
            self.assertEqual(receipt["state"], "error")
            self.assertEqual(receipt["retryable"], retry)
            self.assertEqual(receipt["limit_kib"], 1000)

    def test_reboot_before_file_replacement_or_lost_result_never_allows_automatic_retry(self):
        intent = dict(self.identity, setup_sha256="", before="d" * 64)
        for expected in ("unknown", "reboot"):
            def after_launch(plan, report, cancel, *, batch):
                report("Installation", "msi")
                if expected == "reboot":
                    report("Redémarrage requis", "3010")
                    raise RuntimeError("Ancien fichier encore présent")
                raise u.InstallationUncertain("Délai dépassé")
            with patch.object(u, "apply", side_effect=after_launch):
                u.batch_update(self.key, json.dumps(intent))
            receipt = json.loads(self.batch.read_bytes())
            self.assertEqual(receipt["state"], expected)
            self.assertFalse(receipt.get("verified") or receipt.get("retryable"))

    def test_successful_installation_clears_the_cache(self):
        self.part.write_bytes(DATA)
        plan = dict(self.plan, before=None)
        with patch.object(u, "confirmed_batch", return_value=plan), \
                patch.object(u, "program_path", return_value=self.root / "missing.exe"), \
                patch.object(u, "native_update", return_value=None):
            u.apply(self.identity, self.record, self.control, batch=True)
        self.assertFalse(self.part.exists())
