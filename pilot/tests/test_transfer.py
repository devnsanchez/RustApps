"""Reprise de téléchargement sur réponses simulées, sans réseau ni installation."""
from email.message import Message
import hashlib
import http.client
import io
from pathlib import Path
import socket
import ssl
import tempfile
import threading
import unittest
from unittest.mock import call, patch
import urllib.error
import urllib.request

from test_native_installers import u


URL = "https://github.com/example/releases/download/test/fixture.msi"
DATA = b"abcdefghij"


class Response(io.BytesIO):
    def __init__(self, data, status=200, content_range=None, failure=None):
        super().__init__(data)
        self.failure = failure
        self.status = status
        self.headers = Message()
        if content_range is not None:
            self.headers["content-range"] = content_range

    def read(self, size):
        chunk = super().read(size)
        if not chunk and self.failure:
            raise self.failure
        return chunk


def http_error(code, retry_after=None):
    headers = Message()
    if retry_after is not None:
        headers["retry-after"] = retry_after
    return urllib.error.HTTPError(URL, code, "test", headers, io.BytesIO())


class TransferTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.plan = dict(url=URL, native=True, size=len(DATA), sha256=hashlib.sha256(DATA).hexdigest())
        self.path = self.root / "fixture.msi"
        self.cancel = threading.Event()
        self.wait = self.enterContext(patch.object(self.cancel, "wait", return_value=False))
        self.events = []
        self.opener = self.enterContext(patch.object(urllib.request, "build_opener"))
        self.open = self.opener.return_value.open
        self.open.side_effect = AssertionError("Requête inattendue")

    def transfer(self, *responses, report=None):
        self.open.side_effect = responses
        u.download(self.plan, self.path, self.cancel, report or (lambda *args: self.events.append(args)))

    def ranges(self):
        return [c.args[0].get_header("Range") for c in self.open.call_args_list]

    def progress(self):
        return [(e[3], e[4]) for e in self.events if len(e) == 5]

    def test_partial_read_then_disconnect_and_two_exact_ranges(self):
        chunks = [Response(DATA[:3], failure=ConnectionResetError()),
                  Response(DATA[3:7], 206, "bytes 3-9/10", http.client.IncompleteRead(b"x")),
                  Response(DATA[7:], 206, "bytes 7-9/10")]
        self.transfer(*chunks)
        self.assertTrue(all(chunk.closed for chunk in chunks))
        self.assertEqual(self.ranges(), [None, "bytes=3-", "bytes=7-"])
        self.assertTrue(all(c.args[0].full_url == URL and c.kwargs["timeout"] == 45
                            for c in self.open.call_args_list))
        self.assertEqual(self.progress(), [(3, 10), (7, 10), (10, 10)])
        self.assertEqual(self.wait.call_args_list, [call(1), call(3)])
        self.assertEqual(self.path.read_bytes(), DATA)

    def test_ignored_range_replaces_partial_bytes_and_hash(self):
        self.transfer(Response(b"wrong"), Response(DATA[:2]), Response(DATA[2:], 206, "bytes 2-9/10"))
        self.assertEqual(self.ranges(), [None, "bytes=5-", "bytes=2-"])
        self.assertEqual(self.progress(), [(5, 10), (2, 10), (10, 10)])
        self.assertEqual(self.path.read_bytes(), DATA)

    def test_temporary_errors_before_any_bytes_never_send_a_range(self):
        failure = http_error(503)
        self.transfer(failure, urllib.error.URLError(TimeoutError()), Response(DATA))
        self.assertTrue(failure.closed)
        self.assertEqual(self.ranges(), [None, None, None])
        self.assertEqual(self.progress(), [(10, 10)])
        self.assertEqual(self.path.read_bytes(), DATA)

    def test_only_transient_errors_can_retry(self):
        for code in (408, 500, 502, 503, 504):
            with self.subTest(code=code):
                self.assertTrue(u.transient_transfer(http_error(code)))
        for error in (TimeoutError(), ConnectionResetError(), socket.gaierror(),
                      http.client.IncompleteRead(b"abc"), urllib.error.URLError(ConnectionRefusedError())):
            with self.subTest(error=type(error)):
                self.assertTrue(u.transient_transfer(error))
        for error in (http_error(403), http_error(404), http_error(416), http_error(429),
                      http_error(503, "60"), http_error(503, "0"), PermissionError(),
                      OSError(28, "disk"), urllib.error.URLError(ssl.SSLCertVerificationError())):
            with self.subTest(error=error):
                self.assertFalse(u.transient_transfer(error))

    def test_duplicate_content_range_is_rejected(self):
        second = Response(DATA[2:], 206, "bytes 2-9/10")
        second.headers["Content-Range"] = "bytes 1-9/10"
        with self.assertRaisesRegex(RuntimeError, "Reprise"):
            self.transfer(Response(DATA[:2]), second)

    def test_range_must_cover_the_exact_remaining_bytes(self):
        for n, value in enumerate((None, "bytes 1-9/10", "bytes 3-9/10", "bytes 2-8/10",
                                   "bytes 2-9/11", "bytes 2-9/*", "bytes 2-9/10, 2-9/10")):
            with self.subTest(content_range=value):
                self.path = self.root / f"{n}.msi"
                self.open.reset_mock()
                with self.assertRaisesRegex(RuntimeError, "Reprise"):
                    self.transfer(Response(DATA[:2]), Response(DATA[2:], 206, value))
                self.assertEqual(self.ranges(), [None, "bytes=2-"])
                self.assertEqual(self.path.read_bytes(), DATA[:2])

    def test_unexpected_status_oversize_or_full_hash_mismatch_never_retried(self):
        for n, (response, reason) in enumerate(((Response(DATA, 206, "bytes 0-9/10"), "Reprise"),
                                                (Response(DATA, 204), "inattendue"),
                                                (Response(DATA + b"x"), "Taille"),
                                                (Response(DATA[::-1]), "SHA-256"))):
            with self.subTest(reason=reason):
                self.path = self.root / f"{n}.msi"
                self.open.reset_mock()
                with self.assertRaisesRegex(RuntimeError, reason):
                    self.transfer(response)
                self.assertEqual(self.ranges(), [None])
                self.assertLessEqual(self.path.stat().st_size, len(DATA))
        self.wait.assert_not_called()

    def test_hash_covers_the_entire_resumed_file(self):
        with self.assertRaisesRegex(RuntimeError, "SHA-256"):
            self.transfer(Response(b"xx"), Response(DATA[2:], 206, "bytes 2-9/10"))
        self.assertEqual(self.ranges(), [None, "bytes=2-"])
        self.wait.assert_called_once_with(1)

    def test_third_incomplete_response_ends_the_transfer(self):
        with self.assertRaisesRegex(RuntimeError, "Téléchargement interrompu"):
            self.transfer(Response(DATA[:2]), Response(b"c", 206, "bytes 2-9/10"), TimeoutError("private"))
        self.assertEqual(self.ranges(), [None, "bytes=2-", "bytes=3-"])
        self.assertEqual(self.wait.call_count, 2)
        self.assertNotIn("private", str(self.events))

    def test_cancel_during_backoff_stops_before_next_request(self):
        def cancel(delay):
            self.cancel.set()
            return True
        self.wait.side_effect = cancel
        self.transfer(Response(DATA[:3]))
        self.assertEqual(self.ranges(), [None])
        self.assertEqual(self.path.read_bytes(), DATA[:3])

    def test_cancel_during_a_chunk_does_not_restart_the_transfer(self):
        self.transfer(Response(DATA[:3]), report=lambda *args: self.cancel.set())
        self.wait.assert_not_called()
        self.assertEqual(self.ranges(), [None])
        self.assertEqual(self.path.read_bytes(), DATA[:3])

    def test_preexisting_file_is_never_used_for_resume(self):
        self.path.write_bytes(DATA)
        with self.assertRaises(FileExistsError):
            self.transfer()
        self.open.assert_not_called()
        self.assertEqual(self.path.read_bytes(), DATA)

    def test_range_survives_trusted_redirect_and_head_stays_head(self):
        self.open.side_effect = None
        target = "https://release-assets.githubusercontent.com/asset"
        for method, offset in (("GET", 3), ("HEAD", 0)):
            u.request(URL, method=method, offset=offset)
            handler = self.opener.call_args.args[0]
            request = self.open.call_args.args[0]
            redirected = handler.redirect_request(request, None, 302, "", {}, target)
            self.assertEqual(redirected.full_url, target)
            self.assertEqual(redirected.get_method(), method)
            self.assertEqual(redirected.get_header("Range"), "bytes=3-" if offset else None)
            self.assertEqual(redirected.get_header("User-agent"), u.USER_AGENT)
            for url in ("http://github.com/asset", "https://github.com.example.invalid/asset",
                        "https://github.com@example.invalid/asset"):
                with self.subTest(url=url), self.assertRaisesRegex(RuntimeError, "Redirection"):
                    handler.redirect_request(request, None, 302, "", {}, url)
