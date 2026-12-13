import io
import unittest
from unittest.mock import patch
from urllib.error import HTTPError

from scripts.release_check import published


class ReleaseTest(unittest.TestCase):
    @patch("scripts.release_check.urlopen")
    def test_queries_exact_versions(self, fetch):
        for registry, url, body in [
            ("npm", "https://registry.npmjs.org/agenthint/0.1.0", b'{"version":"0.1.0"}'),
            ("pypi", "https://pypi.org/pypi/agenthint/0.1.0/json", b'{"info":{"version":"0.1.0"}}'),
            ("crate", "https://crates.io/api/v1/crates/agenthint/0.1.0", b'{"version":{"num":"0.1.0"}}'),
        ]:
            with self.subTest(registry):
                fetch.return_value = io.BytesIO(body)
                self.assertTrue(published(registry, "agenthint", "0.1.0"))
                self.assertEqual(fetch.call_args.args[0].full_url, url)

    @patch("scripts.release_check.urlopen")
    def test_only_404_means_unpublished(self, fetch):
        fetch.side_effect = HTTPError("", 404, "missing", {}, None)
        self.assertFalse(published("npm", "agenthint", "0.1.0"))
        fetch.side_effect = HTTPError("", 503, "unavailable", {}, None)
        with self.assertRaises(HTTPError):
            published("npm", "agenthint", "0.1.0")

    @patch("scripts.release_check.urlopen")
    def test_wrong_version_stops_release(self, fetch):
        fetch.return_value = io.BytesIO(b'{"version":"0.2.0"}')
        with self.assertRaises(ValueError):
            published("npm", "agenthint", "0.1.0")
